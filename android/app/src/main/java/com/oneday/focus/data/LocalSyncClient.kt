package com.oneday.focus.data

import android.content.Context
import android.provider.Settings
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import org.json.JSONArray
import org.json.JSONObject
import java.io.BufferedReader
import java.io.InputStreamReader
import java.io.OutputStreamWriter
import java.net.DatagramPacket
import java.net.DatagramSocket
import java.net.HttpURLConnection
import java.net.InetAddress
import java.net.URL

data class SyncResult(
    val ok: Boolean,
    val message: String,
    val desktopReport: UsageReportSummary? = null
)

data class DiscoveredDesktop(
    val endpoint: String,
    val deviceName: String,
    val method: String
)

object LocalSyncClient {
    private const val PREFS_NAME = "oneday_local_sync"
    private const val KEY_ENDPOINT = "sync_endpoint"
    private const val KEY_CACHED_DESKTOP = "cached_desktop_report"
    private const val KEY_LAST_SYNC = "last_sync_label"
    const val DEFAULT_LOCALHOST_ENDPOINT = "http://127.0.0.1:47322"
    const val EMULATOR_HOST_ENDPOINT = "http://10.0.2.2:47322"
    private const val DISCOVERY_PORT = 47323

    fun getEndpoint(context: Context): String {
        return context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getString(KEY_ENDPOINT, DEFAULT_LOCALHOST_ENDPOINT)
            ?: DEFAULT_LOCALHOST_ENDPOINT
    }

    fun setEndpoint(context: Context, endpoint: String) {
        val cleaned = endpoint.trim().trimEnd('/')
        context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .edit()
            .putString(KEY_ENDPOINT, cleaned.ifEmpty { DEFAULT_LOCALHOST_ENDPOINT })
            .apply()
    }

    fun getLastSyncLabel(context: Context): String? {
        return context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getString(KEY_LAST_SYNC, null)
    }

    fun getCachedDesktopReport(context: Context): UsageReportSummary? {
        val raw = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE)
            .getString(KEY_CACHED_DESKTOP, null) ?: return null
        return runCatching { parseDesktopUsageJson(JSONObject(raw)) }.getOrNull()
    }

    suspend fun ping(endpoint: String): Boolean = withContext(Dispatchers.IO) {
        runCatching {
            val url = URL("${endpoint.trimEnd('/')}/api/mobile/ping")
            val conn = (url.openConnection() as HttpURLConnection).apply {
                requestMethod = "GET"
                connectTimeout = 1500
                readTimeout = 1500
            }
            val code = conn.responseCode
            conn.disconnect()
            code == 200
        }.getOrDefault(false)
    }

    /**
     * Auto-detects the One Day desktop app via:
     * 1. USB ADB reverse (127.0.0.1:47322)
     * 2. Android Studio Emulator host loopback (10.0.2.2:47322)
     * 3. Local Wi-Fi UDP broadcast (255.255.255.255:47323)
     */
    suspend fun discoverDesktop(): DiscoveredDesktop? = withContext(Dispatchers.IO) {
        if (ping(DEFAULT_LOCALHOST_ENDPOINT)) {
            return@withContext DiscoveredDesktop(
                endpoint = DEFAULT_LOCALHOST_ENDPOINT,
                deviceName = "Desktop (USB)",
                method = "USB localhost"
            )
        }
        if (ping(EMULATOR_HOST_ENDPOINT)) {
            return@withContext DiscoveredDesktop(
                endpoint = EMULATOR_HOST_ENDPOINT,
                deviceName = "Laptop (Emulator)",
                method = "Emulator host (10.0.2.2)"
            )
        }

        runCatching {
            DatagramSocket().use { socket ->
                socket.broadcast = true
                socket.soTimeout = 1500
                val probe = "ONEDAY_DISCOVER".toByteArray(Charsets.UTF_8)
                val packet = DatagramPacket(
                    probe,
                    probe.size,
                    InetAddress.getByName("255.255.255.255"),
                    DISCOVERY_PORT
                )
                socket.send(packet)

                val buf = ByteArray(512)
                val reply = DatagramPacket(buf, buf.size)
                socket.receive(reply)
                val text = String(reply.data, 0, reply.length, Charsets.UTF_8)
                val obj = JSONObject(text)
                if (obj.optString("app") == "One Day") {
                    val port = obj.optInt("port", 47322)
                    val hostIp = reply.address.hostAddress ?: obj.optString("lan_ip")
                    val name = obj.optString("device_name", "Desktop")
                    if (!hostIp.isNullOrBlank()) {
                        return@withContext DiscoveredDesktop(
                            endpoint = "http://$hostIp:$port",
                            deviceName = name,
                            method = "LAN auto-discovery"
                        )
                    }
                }
                null
            }
        }.getOrNull()
    }

    suspend fun syncWithDesktop(
        context: Context,
        endpoint: String,
        phoneReport: UsageReportSummary
    ): SyncResult = withContext(Dispatchers.IO) {
        val base = endpoint.trim().trimEnd('/')
        val deviceId = Settings.Secure.getString(
            context.contentResolver,
            Settings.Secure.ANDROID_ID
        ) ?: "android-phone"

        val appsArr = JSONArray()
        for (app in phoneReport.apps) {
            appsArr.put(
                JSONObject().apply {
                    put("package_name", app.packageName)
                    put("app_name", app.appName)
                    put("total_secs", app.totalSecs)
                    put("classification", app.classification)
                    if (!app.iconDataUrl.isNullOrBlank()) {
                        put("icon_url", app.iconDataUrl)
                    }
                }
            )
        }

        val payload = JSONObject().apply {
            put("device_id", deviceId)
            put("device_name", phoneReport.deviceName)
            put("date", phoneReport.date)
            put("apps", appsArr)
        }

        return@withContext try {
            val url = URL("$base/api/mobile/sync")
            val conn = (url.openConnection() as HttpURLConnection).apply {
                requestMethod = "POST"
                doOutput = true
                connectTimeout = 3500
                readTimeout = 3500
                setRequestProperty("Content-Type", "application/json")
            }
            OutputStreamWriter(conn.outputStream, Charsets.UTF_8).use { writer ->
                writer.write(payload.toString())
                writer.flush()
            }

            val code = conn.responseCode
            val stream = if (code in 200..299) conn.inputStream else conn.errorStream
            val body = BufferedReader(InputStreamReader(stream, Charsets.UTF_8)).use { it.readText() }
            conn.disconnect()

            if (code !in 200..299) {
                return@withContext SyncResult(false, "Desktop returned HTTP $code")
            }

            val resp = JSONObject(body)
            val desktopObj = resp.optJSONObject("desktop_usage")
            val desktopReport = desktopObj?.let { parseDesktopUsageJson(it) }

            val nowLabel = java.text.SimpleDateFormat("HH:mm", java.util.Locale.getDefault())
                .format(java.util.Date())
            val prefs = context.getSharedPreferences(PREFS_NAME, Context.MODE_PRIVATE).edit()
            if (desktopObj != null) {
                prefs.putString(KEY_CACHED_DESKTOP, desktopObj.toString())
            }
            prefs.putString(KEY_LAST_SYNC, nowLabel)
            prefs.apply()

            SyncResult(
                ok = true,
                message = "Synced locally at $nowLabel",
                desktopReport = desktopReport
            )
        } catch (e: Exception) {
            SyncResult(
                ok = false,
                message = e.localizedMessage ?: "Could not reach desktop at $base"
            )
        }
    }

    private fun parseDesktopUsageJson(obj: JSONObject): UsageReportSummary {
        val appsJson = obj.optJSONArray("apps") ?: JSONArray()
        val apps = mutableListOf<AppUsageEntry>()
        for (i in 0 until appsJson.length()) {
            val item = appsJson.getJSONObject(i)
            val exe = item.optString("exe_name", "")
            val display = item.optString("display_name", "").ifBlank { exe }
            val secs = item.optLong("total_secs", 0L)
            val cls = item.optString("classification", "neutral")
            if (secs > 0 && exe.isNotBlank()) {
                apps.add(
                    AppUsageEntry(
                        packageName = exe,
                        appName = display,
                        totalSecs = secs,
                        classification = cls,
                        sourceDevice = "desktop"
                    )
                )
            }
        }
        return UsageReportSummary(
            date = obj.optString("date", UsageTracker.todayDateString()),
            deviceName = "Desktop",
            totalSecs = obj.optLong("total_tracked_secs", 0L),
            productiveSecs = obj.optLong("productive_secs", 0L),
            neutralSecs = obj.optLong("neutral_secs", 0L),
            distractingSecs = obj.optLong("distracting_secs", 0L),
            apps = apps.sortedByDescending { it.totalSecs }
        )
    }
}
