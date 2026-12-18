package com.oneday.focus.data

import android.app.AppOpsManager
import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.Context
import android.content.pm.PackageManager
import android.graphics.Bitmap
import android.graphics.Canvas
import android.graphics.drawable.BitmapDrawable
import android.os.Process
import android.util.Base64
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.asImageBitmap
import java.io.ByteArrayOutputStream
import java.text.SimpleDateFormat
import java.util.Calendar
import java.util.Date
import java.util.Locale
import java.util.concurrent.ConcurrentHashMap

private data class CachedAppIcon(
    val imageBitmap: ImageBitmap,
    val dataUrl: String
)

data class AppUsageEntry(
    val packageName: String,
    val appName: String,
    val totalSecs: Long,
    val classification: String, // "productive" | "neutral" | "distracting"
    val sourceDevice: String = "phone", // "phone" | "desktop" | "both"
    val phoneSecs: Long = if (sourceDevice == "phone") totalSecs else 0L,
    val desktopSecs: Long = if (sourceDevice == "desktop") totalSecs else 0L,
    val iconBitmap: ImageBitmap? = null,
    val iconDataUrl: String? = null
)

data class UsageReportSummary(
    val date: String,
    val deviceName: String,
    val totalSecs: Long,
    val productiveSecs: Long,
    val neutralSecs: Long,
    val distractingSecs: Long,
    val apps: List<AppUsageEntry>
)

object UsageTracker {
    private const val PREFS_NAME = "oneday_app_classifications"
    private val iconCache = ConcurrentHashMap<String, CachedAppIcon>()

    private val DEFAULT_DISTRACTING = setOf(
        "com.instagram.android",
        "com.zhiliaoapp.musically",
        "com.ss.android.ugc.trill",
        "com.twitter.android",
        "com.reddit.frontpage",
        "com.google.android.youtube",
        "com.netflix.mediaclient",
        "tv.twitch.android.app",
        "com.snapchat.android",
        "com.facebook.katana"
    )

    private val DEFAULT_PRODUCTIVE = setOf(
        "com.google.android.apps.docs",
        "com.microsoft.office.word",
        "com.Slack",
        "md.obsidian",
        "notion.id",
        "com.duolingo",
        "com.ichi2.anki",
        "com.amazon.kindle",
        "com.github.android"
    )

    fun hasUsagePermission(context: Context): Boolean {
        val appOps = context.getSystemService(Context.APP_OPS_SERVICE) as AppOpsManager
        val mode = appOps.checkOpNoThrow(
            AppOpsManager.OPSTR_GET_USAGE_STATS,
            Process.myUid(),
            context.packageName
        )
        return mode == AppOpsManager.MODE_ALLOWED
    }

    fun getClassification(context: Context, packageName: String): String {
        val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
        val saved = prefs.getString(packageName, null)
        if (saved != null) return saved
        return when {
            packageName in DEFAULT_DISTRACTING -> "distracting"
            packageName in DEFAULT_PRODUCTIVE -> "productive"
            else -> "neutral"
        }
    }

    fun cycleClassification(context: Context, packageName: String): String {
        val current = getClassification(context, packageName)
        val next = when (current) {
            "neutral" -> "productive"
            "productive" -> "distracting"
            else -> "neutral"
        }
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putString(packageName, next)
            .apply()
        return next
    }

    fun todayDateString(): String {
        return SimpleDateFormat("yyyy-MM-dd", Locale.US).format(Date())
    }

    fun queryTodayUsage(context: Context): UsageReportSummary {
        val cal = Calendar.getInstance().apply {
            set(Calendar.HOUR_OF_DAY, 0)
            set(Calendar.MINUTE, 0)
            set(Calendar.SECOND, 0)
            set(Calendar.MILLISECOND, 0)
        }
        val startMs = cal.timeInMillis
        val nowMs = System.currentTimeMillis()
        val dateStr = todayDateString()
        val deviceName = android.os.Build.MODEL ?: "Android Phone"

        if (!hasUsagePermission(context)) {
            return UsageReportSummary(dateStr, deviceName, 0, 0, 0, 0, emptyList())
        }

        val usm = context.getSystemService(Context.USAGE_STATS_SERVICE) as UsageStatsManager
        val events = usm.queryEvents(startMs, nowMs)
        val event = UsageEvents.Event()

        val activeStart = mutableMapOf<String, Long>()
        val totalsMs = mutableMapOf<String, Long>()

        while (events.hasNextEvent()) {
            events.getNextEvent(event)
            val pkg = event.packageName ?: continue
            when (event.eventType) {
                UsageEvents.Event.ACTIVITY_RESUMED -> {
                    activeStart[pkg] = event.timeStamp
                }
                UsageEvents.Event.ACTIVITY_PAUSED,
                UsageEvents.Event.ACTIVITY_STOPPED -> {
                    val started = activeStart.remove(pkg)
                    if (started != null && event.timeStamp > started) {
                        totalsMs[pkg] = (totalsMs[pkg] ?: 0L) + (event.timeStamp - started)
                    }
                }
            }
        }

        // Attribute currently foregrounded app up to now
        for ((pkg, started) in activeStart) {
            if (nowMs > started) {
                totalsMs[pkg] = (totalsMs[pkg] ?: 0L) + (nowMs - started)
            }
        }

        val pm = context.packageManager
        val entries = totalsMs.entries
            .filter { (pkg, ms) -> ms >= 5_000 && pkg != context.packageName }
            .map { (pkg, ms) ->
                val secs = ms / 1000L
                val label = resolveAppLabel(pm, pkg)
                val cls = getClassification(context, pkg)
                val cachedIcon = resolveAppIcon(pm, pkg)
                AppUsageEntry(
                    packageName = pkg,
                    appName = label,
                    totalSecs = secs,
                    classification = cls,
                    sourceDevice = "phone",
                    iconBitmap = cachedIcon?.imageBitmap,
                    iconDataUrl = cachedIcon?.dataUrl
                )
            }
            .sortedByDescending { it.totalSecs }

        var total = 0L
        var prod = 0L
        var neut = 0L
        var dist = 0L
        for (e in entries) {
            total += e.totalSecs
            when (e.classification) {
                "productive" -> prod += e.totalSecs
                "distracting" -> dist += e.totalSecs
                else -> neut += e.totalSecs
            }
        }

        return UsageReportSummary(
            date = dateStr,
            deviceName = deviceName,
            totalSecs = total,
            productiveSecs = prod,
            neutralSecs = neut,
            distractingSecs = dist,
            apps = entries
        )
    }

    private fun resolveAppLabel(pm: PackageManager, packageName: String): String {
        return try {
            val info = pm.getApplicationInfo(packageName, 0)
            pm.getApplicationLabel(info).toString().ifBlank { packageName }
        } catch (_: Exception) {
            packageName.substringAfterLast('.')
                .replaceFirstChar { it.uppercase() }
        }
    }

    private fun resolveAppIcon(pm: PackageManager, packageName: String): CachedAppIcon? {
        iconCache[packageName]?.let { return it }
        return try {
            val drawable = pm.getApplicationIcon(packageName)
            val size = 64
            val rawBitmap = if (drawable is BitmapDrawable && drawable.bitmap != null) {
                Bitmap.createScaledBitmap(drawable.bitmap, size, size, true)
            } else {
                Bitmap.createBitmap(size, size, Bitmap.Config.ARGB_8888).also { bmp ->
                    val canvas = Canvas(bmp)
                    drawable.setBounds(0, 0, size, size)
                    drawable.draw(canvas)
                }
            }
            val stream = ByteArrayOutputStream()
            rawBitmap.compress(Bitmap.CompressFormat.PNG, 90, stream)
            val b64 = Base64.encodeToString(stream.toByteArray(), Base64.NO_WRAP)
            val cached = CachedAppIcon(
                imageBitmap = rawBitmap.asImageBitmap(),
                dataUrl = "data:image/png;base64,$b64"
            )
            iconCache[packageName] = cached
            cached
        } catch (_: Exception) {
            null
        }
    }
}
