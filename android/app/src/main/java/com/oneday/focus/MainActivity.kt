package com.oneday.focus

import android.content.Intent
import android.os.Bundle
import android.provider.Settings
import androidx.activity.ComponentActivity
import androidx.activity.compose.setContent
import androidx.activity.enableEdgeToEdge
import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material.icons.Icons
import androidx.compose.material.icons.outlined.Devices
import androidx.compose.material.icons.outlined.PhoneAndroid
import androidx.compose.material.icons.outlined.Refresh
import androidx.compose.material.icons.outlined.Schedule
import androidx.compose.material.icons.outlined.Sync
import androidx.compose.material3.Button
import androidx.compose.material3.ButtonDefaults
import androidx.compose.material3.Card
import androidx.compose.material3.CardDefaults
import androidx.compose.material3.Icon
import androidx.compose.material3.IconButton
import androidx.compose.material3.NavigationBar
import androidx.compose.material3.NavigationBarItem
import androidx.compose.material3.NavigationBarItemDefaults
import androidx.compose.material3.OutlinedButton
import androidx.compose.material3.OutlinedTextField
import androidx.compose.material3.OutlinedTextFieldDefaults
import androidx.compose.material3.Scaffold
import androidx.compose.material3.Surface
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.LifecycleEventObserver
import androidx.lifecycle.compose.LocalLifecycleOwner
import com.oneday.focus.data.AppUsageEntry
import com.oneday.focus.data.LocalSyncClient
import com.oneday.focus.data.UsageReportSummary
import com.oneday.focus.data.UsageTracker
import com.oneday.focus.ui.theme.OneDayColors
import com.oneday.focus.ui.theme.OneDayTheme
import kotlinx.coroutines.launch

enum class DeviceViewFilter { PHONE, DESKTOP, ALL }
enum class MainTab { SCREEN_TIME, SYNC }

class MainActivity : ComponentActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        enableEdgeToEdge()
        setContent {
            OneDayTheme {
                OneDayApp()
            }
        }
    }
}

@Composable
fun OneDayApp() {
    val context = LocalContext.current
    val lifecycleOwner = LocalLifecycleOwner.current
    val scope = rememberCoroutineScope()

    var activeTab by remember { mutableStateOf(MainTab.SCREEN_TIME) }
    var deviceFilter by remember { mutableStateOf(DeviceViewFilter.PHONE) }
    var hasPermission by remember { mutableStateOf(UsageTracker.hasUsagePermission(context)) }
    var phoneReport by remember { mutableStateOf(UsageTracker.queryTodayUsage(context)) }
    var desktopReport by remember { mutableStateOf(LocalSyncClient.getCachedDesktopReport(context)) }
    var endpoint by remember { mutableStateOf(LocalSyncClient.getEndpoint(context)) }
    var lastSyncLabel by remember { mutableStateOf(LocalSyncClient.getLastSyncLabel(context)) }
    var syncStatusMsg by remember { mutableStateOf<String?>(null) }
    var isSyncing by remember { mutableStateOf(false) }
    var isDiscovering by remember { mutableStateOf(false) }

    fun refreshPhoneUsage() {
        hasPermission = UsageTracker.hasUsagePermission(context)
        phoneReport = UsageTracker.queryTodayUsage(context)
    }

    fun triggerSync() {
        if (isSyncing) return
        scope.launch {
            isSyncing = true
            syncStatusMsg = "Syncing with desktop..."
            LocalSyncClient.setEndpoint(context, endpoint)
            val freshPhone = UsageTracker.queryTodayUsage(context)
            phoneReport = freshPhone
            val res = LocalSyncClient.syncWithDesktop(context, endpoint, freshPhone)
            if (res.ok) {
                res.desktopReport?.let { desktopReport = it }
                lastSyncLabel = LocalSyncClient.getLastSyncLabel(context)
            }
            syncStatusMsg = res.message
            isSyncing = false
        }
    }

    fun triggerAutoDetect() {
        if (isDiscovering) return
        scope.launch {
            isDiscovering = true
            syncStatusMsg = "Searching local network & emulator..."
            val found = LocalSyncClient.discoverDesktop()
            if (found != null) {
                endpoint = found.endpoint
                LocalSyncClient.setEndpoint(context, found.endpoint)
                syncStatusMsg = "Found ${found.deviceName} via ${found.method}"
            } else {
                syncStatusMsg = "No desktop found. Make sure One Day is running on your PC."
            }
            isDiscovering = false
        }
    }

    DisposableEffect(lifecycleOwner) {
        val observer = LifecycleEventObserver { _, event ->
            if (event == Lifecycle.Event.ON_RESUME) {
                refreshPhoneUsage()
            }
        }
        lifecycleOwner.lifecycle.addObserver(observer)
        onDispose { lifecycleOwner.lifecycle.removeObserver(observer) }
    }

    Scaffold(
        containerColor = OneDayColors.Wheat100,
        topBar = {
            Surface(
                color = OneDayColors.Wheat50,
                shadowElevation = 1.dp,
                border = BorderStroke(1.dp, OneDayColors.BorderSubtle)
            ) {
                Row(
                    modifier = Modifier
                        .fillMaxWidth()
                        .padding(start = 16.dp, end = 8.dp, top = 42.dp, bottom = 12.dp),
                    verticalAlignment = Alignment.CenterVertically
                ) {
                    Column(modifier = Modifier.weight(1f)) {
                        Text(
                            text = "One Day",
                            fontSize = 20.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = OneDayColors.TextPrimary
                        )
                        Text(
                            text = "Local-only screen time",
                            fontSize = 12.sp,
                            color = OneDayColors.TextMuted
                        )
                    }
                    Surface(
                        shape = RoundedCornerShape(999.dp),
                        color = if (lastSyncLabel != null) OneDayColors.CatBuildingBg else OneDayColors.Wheat200,
                        border = BorderStroke(
                            1.dp,
                            if (lastSyncLabel != null) OneDayColors.CatBuildingBorder else OneDayColors.BorderSubtle
                        ),
                        modifier = Modifier.clickable { triggerSync() }
                    ) {
                        Row(
                            modifier = Modifier.padding(horizontal = 10.dp, vertical = 5.dp),
                            verticalAlignment = Alignment.CenterVertically,
                            horizontalArrangement = Arrangement.spacedBy(5.dp)
                        ) {
                            Box(
                                modifier = Modifier
                                    .size(7.dp)
                                    .clip(CircleShape)
                                    .background(
                                        if (lastSyncLabel != null) OneDayColors.CatBuilding
                                        else OneDayColors.TextMuted
                                    )
                            )
                            Text(
                                text = if (isSyncing) "Syncing..." else lastSyncLabel?.let { "Synced $it" } ?: "Tap to sync",
                                fontSize = 11.sp,
                                fontWeight = FontWeight.Medium,
                                color = if (lastSyncLabel != null) OneDayColors.CatBuilding else OneDayColors.TextSecondary
                            )
                        }
                    }
                    IconButton(onClick = { refreshPhoneUsage() }) {
                        Icon(
                            imageVector = Icons.Outlined.Refresh,
                            contentDescription = "Refresh",
                            tint = OneDayColors.TextSecondary
                        )
                    }
                }
            }
        },
        bottomBar = {
            NavigationBar(
                containerColor = OneDayColors.Wheat50,
                tonalElevation = 0.dp
            ) {
                NavigationBarItem(
                    selected = activeTab == MainTab.SCREEN_TIME,
                    onClick = { activeTab = MainTab.SCREEN_TIME },
                    icon = { Icon(Icons.Outlined.Schedule, contentDescription = null) },
                    label = { Text("Screen Time") },
                    colors = NavigationBarItemDefaults.colors(
                        selectedIconColor = OneDayColors.CatBuilding,
                        selectedTextColor = OneDayColors.CatBuilding,
                        indicatorColor = OneDayColors.CatBuildingBg,
                        unselectedIconColor = OneDayColors.TextMuted,
                        unselectedTextColor = OneDayColors.TextMuted
                    )
                )
                NavigationBarItem(
                    selected = activeTab == MainTab.SYNC,
                    onClick = { activeTab = MainTab.SYNC },
                    icon = { Icon(Icons.Outlined.Sync, contentDescription = null) },
                    label = { Text("Local Sync") },
                    colors = NavigationBarItemDefaults.colors(
                        selectedIconColor = OneDayColors.CatBuilding,
                        selectedTextColor = OneDayColors.CatBuilding,
                        indicatorColor = OneDayColors.CatBuildingBg,
                        unselectedIconColor = OneDayColors.TextMuted,
                        unselectedTextColor = OneDayColors.TextMuted
                    )
                )
            }
        }
    ) { innerPadding ->
        when (activeTab) {
            MainTab.SCREEN_TIME -> ScreenTimeScreen(
                modifier = Modifier.padding(innerPadding),
                deviceFilter = deviceFilter,
                onSelectFilter = { deviceFilter = it },
                hasPermission = hasPermission,
                onGrantPermission = {
                    context.startActivity(Intent(Settings.ACTION_USAGE_ACCESS_SETTINGS))
                },
                phoneReport = phoneReport,
                desktopReport = desktopReport,
                onCycleAppClass = { pkg ->
                    UsageTracker.cycleClassification(context, pkg)
                    refreshPhoneUsage()
                },
                onOpenSyncTab = { activeTab = MainTab.SYNC }
            )

            MainTab.SYNC -> LocalSyncScreen(
                modifier = Modifier.padding(innerPadding),
                endpoint = endpoint,
                onEndpointChange = { endpoint = it },
                isSyncing = isSyncing,
                isDiscovering = isDiscovering,
                syncStatusMsg = syncStatusMsg,
                lastSyncLabel = lastSyncLabel,
                onAutoDetect = { triggerAutoDetect() },
                onTestPing = {
                    scope.launch {
                        LocalSyncClient.setEndpoint(context, endpoint)
                        val ok = LocalSyncClient.ping(endpoint)
                        syncStatusMsg = if (ok) {
                            "Desktop reachable at $endpoint"
                        } else {
                            "Could not reach $endpoint"
                        }
                    }
                },
                onSyncNow = { triggerSync() }
            )
        }
    }
}

@Composable
fun ScreenTimeScreen(
    modifier: Modifier = Modifier,
    deviceFilter: DeviceViewFilter,
    onSelectFilter: (DeviceViewFilter) -> Unit,
    hasPermission: Boolean,
    onGrantPermission: () -> Unit,
    phoneReport: UsageReportSummary,
    desktopReport: UsageReportSummary?,
    onCycleAppClass: (String) -> Unit,
    onOpenSyncTab: () -> Unit
) {
    val activeSummary = when (deviceFilter) {
        DeviceViewFilter.PHONE -> phoneReport
        DeviceViewFilter.DESKTOP -> desktopReport ?: UsageReportSummary(
            date = phoneReport.date,
            deviceName = "Desktop",
            totalSecs = 0,
            productiveSecs = 0,
            neutralSecs = 0,
            distractingSecs = 0,
            apps = emptyList()
        )
        DeviceViewFilter.ALL -> {
            val d = desktopReport
            UsageReportSummary(
                date = phoneReport.date,
                deviceName = "Phone + Desktop",
                totalSecs = phoneReport.totalSecs + (d?.totalSecs ?: 0L),
                productiveSecs = phoneReport.productiveSecs + (d?.productiveSecs ?: 0L),
                neutralSecs = phoneReport.neutralSecs + (d?.neutralSecs ?: 0L),
                distractingSecs = phoneReport.distractingSecs + (d?.distractingSecs ?: 0L),
                apps = mergeAppsForAllView(phoneReport.apps, d?.apps ?: emptyList())
            )
        }
    }

    LazyColumn(
        modifier = modifier.fillMaxSize(),
        contentPadding = PaddingValues(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        item {
            DeviceFilterToggle(
                selected = deviceFilter,
                onSelect = onSelectFilter
            )
        }

        if (!hasPermission && deviceFilter != DeviceViewFilter.DESKTOP) {
            item {
                Card(
                    colors = CardDefaults.cardColors(containerColor = OneDayColors.Wheat50),
                    border = BorderStroke(1.dp, OneDayColors.BorderSubtle),
                    shape = RoundedCornerShape(12.dp)
                ) {
                    Column(
                        modifier = Modifier.padding(14.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        Text(
                            text = "Enable Usage Access",
                            fontSize = 15.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = OneDayColors.TextPrimary
                        )
                        Text(
                            text = "One Day reads your phone's local Digital Wellbeing stats to show how much time you spend in each app. Nothing leaves your device unless you sync to your desktop.",
                            fontSize = 12.5.sp,
                            color = OneDayColors.TextSecondary,
                            lineHeight = 18.sp
                        )
                        Button(
                            onClick = onGrantPermission,
                            colors = ButtonDefaults.buttonColors(
                                containerColor = OneDayColors.CatBuilding
                            ),
                            shape = RoundedCornerShape(8.dp)
                        ) {
                            Text("Grant Usage Access")
                        }
                    }
                }
            }
        }

        if (deviceFilter == DeviceViewFilter.DESKTOP && desktopReport == null) {
            item {
                Card(
                    colors = CardDefaults.cardColors(containerColor = OneDayColors.Wheat50),
                    border = BorderStroke(1.dp, OneDayColors.BorderSubtle),
                    shape = RoundedCornerShape(12.dp)
                ) {
                    Column(
                        modifier = Modifier.padding(16.dp),
                        verticalArrangement = Arrangement.spacedBy(8.dp)
                    ) {
                        Text(
                            text = "No Desktop Data Synced Yet",
                            fontSize = 15.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = OneDayColors.TextPrimary
                        )
                        Text(
                            text = "Sync with your desktop over localhost or your local Wi-Fi to view desktop screen time here.",
                            fontSize = 12.5.sp,
                            color = OneDayColors.TextSecondary
                        )
                        OutlinedButton(
                            onClick = onOpenSyncTab,
                            border = BorderStroke(1.dp, OneDayColors.BorderStrong),
                            shape = RoundedCornerShape(8.dp)
                        ) {
                            Text("Open Local Sync", color = OneDayColors.TextPrimary)
                        }
                    }
                }
            }
        } else {
            item {
                SummaryCard(summary = activeSummary)
            }

            if (activeSummary.apps.isNotEmpty()) {
                item {
                    Row(
                        modifier = Modifier.fillMaxWidth(),
                        horizontalArrangement = Arrangement.SpaceBetween,
                        verticalAlignment = Alignment.CenterVertically
                    ) {
                        Text(
                            text = "Apps (${activeSummary.apps.size})",
                            fontSize = 13.sp,
                            fontWeight = FontWeight.SemiBold,
                            color = OneDayColors.TextSecondary
                        )
                        if (deviceFilter != DeviceViewFilter.DESKTOP) {
                            Text(
                                text = "Tap phone app to classify",
                                fontSize = 11.sp,
                                color = OneDayColors.TextMuted
                            )
                        }
                    }
                }

                items(
                    items = activeSummary.apps,
                    key = { "${it.sourceDevice}:${it.packageName}" }
                ) { app ->
                    AppUsageRow(
                        app = app,
                        totalSecs = activeSummary.totalSecs,
                        showDeviceTag = deviceFilter == DeviceViewFilter.ALL,
                        onClick = {
                            if (app.sourceDevice == "phone") {
                                onCycleAppClass(app.packageName)
                            }
                        }
                    )
                }
            } else if (hasPermission) {
                item {
                    Text(
                        text = "No app usage recorded today yet.",
                        fontSize = 13.sp,
                        color = OneDayColors.TextMuted,
                        modifier = Modifier.padding(vertical = 12.dp)
                    )
                }
            }
        }
    }
}

@Composable
fun DeviceFilterToggle(
    selected: DeviceViewFilter,
    onSelect: (DeviceViewFilter) -> Unit
) {
    Row(
        modifier = Modifier
            .fillMaxWidth()
            .clip(RoundedCornerShape(10.dp))
            .background(OneDayColors.Wheat200)
            .border(1.dp, OneDayColors.BorderSubtle, RoundedCornerShape(10.dp))
            .padding(3.dp),
        horizontalArrangement = Arrangement.spacedBy(4.dp)
    ) {
        val options = listOf(
            DeviceViewFilter.PHONE to "Phone",
            DeviceViewFilter.DESKTOP to "Desktop",
            DeviceViewFilter.ALL to "All"
        )
        for ((mode, label) in options) {
            val isSelected = selected == mode
            Box(
                modifier = Modifier
                    .weight(1f)
                    .clip(RoundedCornerShape(7.dp))
                    .background(if (isSelected) Color.White else Color.Transparent)
                    .clickable { onSelect(mode) }
                    .padding(vertical = 7.dp),
                contentAlignment = Alignment.Center
            ) {
                Text(
                    text = label,
                    fontSize = 12.5.sp,
                    fontWeight = if (isSelected) FontWeight.SemiBold else FontWeight.Medium,
                    color = if (isSelected) OneDayColors.TextPrimary else OneDayColors.TextSecondary
                )
            }
        }
    }
}

@Composable
fun SummaryCard(summary: UsageReportSummary) {
    Card(
        colors = CardDefaults.cardColors(containerColor = OneDayColors.Wheat50),
        border = BorderStroke(1.dp, OneDayColors.BorderSubtle),
        shape = RoundedCornerShape(12.dp),
        modifier = Modifier.fillMaxWidth()
    ) {
        Column(
            modifier = Modifier.padding(14.dp),
            verticalArrangement = Arrangement.spacedBy(10.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.SpaceBetween,
                verticalAlignment = Alignment.Bottom
            ) {
                Column {
                    Text(
                        text = summary.deviceName,
                        fontSize = 11.5.sp,
                        fontWeight = FontWeight.Medium,
                        color = OneDayColors.TextMuted
                    )
                    Text(
                        text = formatDuration(summary.totalSecs),
                        fontSize = 26.sp,
                        fontWeight = FontWeight.Bold,
                        color = OneDayColors.TextPrimary
                    )
                }
                Text(
                    text = "Today",
                    fontSize = 11.5.sp,
                    color = OneDayColors.TextSecondary
                )
            }

            // Stacked breakdown bar
            val total = summary.totalSecs.coerceAtLeast(1L).toFloat()
            Row(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(8.dp)
                    .clip(RoundedCornerShape(999.dp))
                    .background(OneDayColors.Wheat300)
            ) {
                if (summary.productiveSecs > 0) {
                    Box(
                        modifier = Modifier
                            .weight((summary.productiveSecs / total).coerceAtLeast(0.02f))
                            .height(8.dp)
                            .background(OneDayColors.CatBuilding)
                    )
                }
                if (summary.neutralSecs > 0) {
                    Box(
                        modifier = Modifier
                            .weight((summary.neutralSecs / total).coerceAtLeast(0.02f))
                            .height(8.dp)
                            .background(OneDayColors.CatNeutral)
                    )
                }
                if (summary.distractingSecs > 0) {
                    Box(
                        modifier = Modifier
                            .weight((summary.distractingSecs / total).coerceAtLeast(0.02f))
                            .height(8.dp)
                            .background(OneDayColors.CatChilling)
                    )
                }
            }

            Row(
                modifier = Modifier.fillMaxWidth(),
                horizontalArrangement = Arrangement.spacedBy(12.dp)
            ) {
                StatChip("Productive", formatDuration(summary.productiveSecs), OneDayColors.CatBuilding)
                StatChip("Neutral", formatDuration(summary.neutralSecs), OneDayColors.CatNeutral)
                StatChip("Distracting", formatDuration(summary.distractingSecs), OneDayColors.CatChilling)
            }
        }
    }
}

@Composable
fun StatChip(label: String, value: String, color: Color) {
    Row(
        verticalAlignment = Alignment.CenterVertically,
        horizontalArrangement = Arrangement.spacedBy(4.dp)
    ) {
        Box(
            modifier = Modifier
                .size(7.dp)
                .clip(CircleShape)
                .background(color)
        )
        Text(
            text = "$label $value",
            fontSize = 11.sp,
            color = OneDayColors.TextSecondary,
            fontWeight = FontWeight.Medium
        )
    }
}

@Composable
fun AppUsageRow(
    app: AppUsageEntry,
    totalSecs: Long,
    showDeviceTag: Boolean,
    onClick: () -> Unit
) {
    val pct = if (totalSecs > 0) ((app.totalSecs * 100) / totalSecs).toInt() else 0
    val barColor = when (app.classification) {
        "productive" -> OneDayColors.CatBuilding
        "distracting" -> OneDayColors.CatChilling
        else -> OneDayColors.CatNeutral
    }
    val badgeBg = when (app.classification) {
        "productive" -> OneDayColors.CatBuildingBg
        "distracting" -> OneDayColors.CatChillingBg
        else -> OneDayColors.Wheat200
    }

    Card(
        colors = CardDefaults.cardColors(containerColor = OneDayColors.Wheat50),
        border = BorderStroke(1.dp, OneDayColors.BorderSubtle),
        shape = RoundedCornerShape(10.dp),
        modifier = Modifier
            .fillMaxWidth()
            .clickable(onClick = onClick)
    ) {
        Column(
            modifier = Modifier.padding(horizontal = 12.dp, vertical = 10.dp),
            verticalArrangement = Arrangement.spacedBy(6.dp)
        ) {
            Row(
                modifier = Modifier.fillMaxWidth(),
                verticalAlignment = Alignment.CenterVertically,
                horizontalArrangement = Arrangement.spacedBy(8.dp)
            ) {
                if (app.iconBitmap != null) {
                    Image(
                        bitmap = app.iconBitmap,
                        contentDescription = app.appName,
                        modifier = Modifier
                            .size(28.dp)
                            .clip(RoundedCornerShape(7.dp))
                    )
                } else {
                    Box(
                        modifier = Modifier
                            .size(28.dp)
                            .clip(RoundedCornerShape(7.dp))
                            .background(OneDayColors.Wheat200),
                        contentAlignment = Alignment.Center
                    ) {
                        Icon(
                            imageVector = if (app.sourceDevice == "phone") Icons.Outlined.PhoneAndroid else Icons.Outlined.Devices,
                            contentDescription = null,
                            tint = OneDayColors.TextSecondary,
                            modifier = Modifier.size(15.dp)
                        )
                    }
                }
                Text(
                    text = app.appName,
                    fontSize = 13.5.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = OneDayColors.TextPrimary,
                    maxLines = 1,
                    overflow = TextOverflow.Ellipsis,
                    modifier = Modifier.weight(1f)
                )
                if (showDeviceTag) {
                    if (app.phoneSecs > 0L) {
                        DeviceTagPill(
                            isPhone = true,
                            label = if (app.desktopSecs > 0L) "Phone ${formatDuration(app.phoneSecs)}" else "Phone"
                        )
                    }
                    if (app.desktopSecs > 0L) {
                        DeviceTagPill(
                            isPhone = false,
                            label = if (app.phoneSecs > 0L) "Desktop ${formatDuration(app.desktopSecs)}" else "Desktop"
                        )
                    }
                }
                Surface(
                    shape = RoundedCornerShape(999.dp),
                    color = badgeBg
                ) {
                    Text(
                        text = app.classification.replaceFirstChar { it.uppercase() },
                        fontSize = 10.sp,
                        fontWeight = FontWeight.Medium,
                        color = barColor,
                        modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp)
                    )
                }
                Text(
                    text = "${formatDuration(app.totalSecs)} ($pct%)",
                    fontSize = 12.sp,
                    fontWeight = FontWeight.Medium,
                    color = OneDayColors.TextSecondary
                )
            }

            Box(
                modifier = Modifier
                    .fillMaxWidth()
                    .height(5.dp)
                    .clip(RoundedCornerShape(999.dp))
                    .background(OneDayColors.Wheat300)
            ) {
                Box(
                    modifier = Modifier
                        .fillMaxWidth((pct / 100f).coerceIn(0.02f, 1f))
                        .height(5.dp)
                        .clip(RoundedCornerShape(999.dp))
                        .background(barColor)
                )
            }
        }
    }
}

@Composable
fun LocalSyncScreen(
    modifier: Modifier = Modifier,
    endpoint: String,
    onEndpointChange: (String) -> Unit,
    isSyncing: Boolean,
    isDiscovering: Boolean,
    syncStatusMsg: String?,
    lastSyncLabel: String?,
    onAutoDetect: () -> Unit,
    onTestPing: () -> Unit,
    onSyncNow: () -> Unit
) {
    Column(
        modifier = modifier
            .fillMaxSize()
            .padding(16.dp),
        verticalArrangement = Arrangement.spacedBy(12.dp)
    ) {
        Card(
            colors = CardDefaults.cardColors(containerColor = OneDayColors.Wheat50),
            border = BorderStroke(1.dp, OneDayColors.BorderSubtle),
            shape = RoundedCornerShape(12.dp),
            modifier = Modifier.fillMaxWidth()
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(10.dp)
            ) {
                Text(
                    text = "Localhost & LAN Sync",
                    fontSize = 16.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = OneDayColors.TextPrimary
                )
                Text(
                    text = "Share screen time directly between your phone and desktop over localhost (USB ADB) or your local Wi-Fi. No data is ever sent to external servers.",
                    fontSize = 12.5.sp,
                    color = OneDayColors.TextSecondary,
                    lineHeight = 18.sp
                )

                OutlinedTextField(
                    value = endpoint,
                    onValueChange = onEndpointChange,
                    label = { Text("Desktop Local Address") },
                    singleLine = true,
                    modifier = Modifier.fillMaxWidth(),
                    colors = OutlinedTextFieldDefaults.colors(
                        focusedBorderColor = OneDayColors.BorderFocus,
                        unfocusedBorderColor = OneDayColors.BorderStrong,
                        focusedLabelColor = OneDayColors.TextSecondary
                    )
                )

                Row(horizontalArrangement = Arrangement.spacedBy(8.dp)) {
                    OutlinedButton(
                        onClick = { onEndpointChange(LocalSyncClient.EMULATOR_HOST_ENDPOINT) },
                        border = BorderStroke(1.dp, OneDayColors.BorderSubtle),
                        shape = RoundedCornerShape(8.dp)
                    ) {
                        Text("10.0.2.2 (Emulator)", fontSize = 11.sp, color = OneDayColors.TextSecondary)
                    }
                    OutlinedButton(
                        onClick = { onEndpointChange(LocalSyncClient.DEFAULT_LOCALHOST_ENDPOINT) },
                        border = BorderStroke(1.dp, OneDayColors.BorderSubtle),
                        shape = RoundedCornerShape(8.dp)
                    ) {
                        Text("127.0.0.1 (USB)", fontSize = 11.sp, color = OneDayColors.TextSecondary)
                    }
                }

                OutlinedButton(
                    onClick = onAutoDetect,
                    enabled = !isDiscovering,
                    modifier = Modifier.fillMaxWidth(),
                    border = BorderStroke(1.dp, OneDayColors.CatLearningBorder),
                    shape = RoundedCornerShape(8.dp)
                ) {
                    Text(
                        text = if (isDiscovering) "Detecting Desktop..." else "Auto-Detect Desktop IP",
                        color = OneDayColors.CatLearning,
                        fontWeight = FontWeight.Medium
                    )
                }

                Row(
                    modifier = Modifier.fillMaxWidth(),
                    horizontalArrangement = Arrangement.spacedBy(8.dp)
                ) {
                    OutlinedButton(
                        onClick = onTestPing,
                        modifier = Modifier.weight(1f),
                        border = BorderStroke(1.dp, OneDayColors.BorderStrong),
                        shape = RoundedCornerShape(8.dp)
                    ) {
                        Text("Test Ping", color = OneDayColors.TextPrimary)
                    }
                    Button(
                        onClick = onSyncNow,
                        enabled = !isSyncing,
                        modifier = Modifier.weight(1f),
                        colors = ButtonDefaults.buttonColors(containerColor = OneDayColors.CatBuilding),
                        shape = RoundedCornerShape(8.dp)
                    ) {
                        Text(if (isSyncing) "Syncing..." else "Sync Now")
                    }
                }

                if (syncStatusMsg != null) {
                    Text(
                        text = syncStatusMsg,
                        fontSize = 12.sp,
                        color = OneDayColors.TextSecondary
                    )
                } else if (lastSyncLabel != null) {
                    Text(
                        text = "Last synced at $lastSyncLabel",
                        fontSize = 12.sp,
                        color = OneDayColors.CatBuilding
                    )
                }
            }
        }

        Card(
            colors = CardDefaults.cardColors(containerColor = OneDayColors.Wheat200),
            border = BorderStroke(1.dp, OneDayColors.BorderSubtle),
            shape = RoundedCornerShape(12.dp),
            modifier = Modifier.fillMaxWidth()
        ) {
            Column(
                modifier = Modifier.padding(14.dp),
                verticalArrangement = Arrangement.spacedBy(6.dp)
            ) {
                Text(
                    text = "Connecting via USB (localhost)",
                    fontSize = 13.sp,
                    fontWeight = FontWeight.SemiBold,
                    color = OneDayColors.TextPrimary
                )
                Text(
                    text = "Run once on your PC while your phone is plugged in:\nadb reverse tcp:47322 tcp:47322",
                    fontSize = 12.sp,
                    color = OneDayColors.TextSecondary,
                    lineHeight = 17.sp
                )
                Spacer(modifier = Modifier.height(2.dp))
                Text(
                    text = "Or enter your desktop's LAN IP shown in the Desktop app under Screen Time → Phone.",
                    fontSize = 11.5.sp,
                    color = OneDayColors.TextMuted
                )
            }
        }
    }
}

@Composable
fun DeviceTagPill(isPhone: Boolean, label: String) {
    Surface(
        shape = RoundedCornerShape(999.dp),
        color = if (isPhone) OneDayColors.CatLearningBg else OneDayColors.Wheat200
    ) {
        Row(
            modifier = Modifier.padding(horizontal = 6.dp, vertical = 2.dp),
            verticalAlignment = Alignment.CenterVertically,
            horizontalArrangement = Arrangement.spacedBy(3.dp)
        ) {
            Icon(
                imageVector = if (isPhone) Icons.Outlined.PhoneAndroid else Icons.Outlined.Devices,
                contentDescription = null,
                tint = if (isPhone) OneDayColors.CatLearning else OneDayColors.TextSecondary,
                modifier = Modifier.size(10.dp)
            )
            Text(
                text = label,
                fontSize = 10.sp,
                fontWeight = FontWeight.Medium,
                color = if (isPhone) OneDayColors.CatLearning else OneDayColors.TextSecondary
            )
        }
    }
}

private fun normalizeAppGroupKey(name: String, rawId: String): String {
    val cleanName = name.trim().lowercase().removeSuffix(".exe").replace(Regex("\\s+"), " ")
    val cleanRaw = rawId.trim().lowercase().removePrefix("www.").removeSuffix(".exe")
    val hay = "$cleanName $cleanRaw"
    return when {
        "instagram" in hay -> "instagram"
        "youtube" in hay -> "youtube"
        "reddit" in hay -> "reddit"
        "tiktok" in hay || "musically" in hay -> "tiktok"
        "netflix" in hay -> "netflix"
        "twitch" in hay -> "twitch"
        "spotify" in hay -> "spotify"
        "discord" in hay -> "discord"
        "slack" in hay -> "slack"
        "notion" in hay -> "notion"
        "obsidian" in hay -> "obsidian"
        "whatsapp" in hay -> "whatsapp"
        "telegram" in hay -> "telegram"
        cleanRaw in setOf("x.com", "twitter.com", "com.twitter.android") ||
            cleanName in setOf("x", "twitter") -> "x"
        else -> cleanName.ifBlank { cleanRaw.replace(Regex("\\.(com|org|net|io|tv|app)$"), "") }
    }
}

private fun mergeAppsForAllView(
    phoneApps: List<AppUsageEntry>,
    desktopApps: List<AppUsageEntry>
): List<AppUsageEntry> {
    val grouped = LinkedHashMap<String, AppUsageEntry>()
    fun add(entry: AppUsageEntry, isPhone: Boolean) {
        val key = normalizeAppGroupKey(entry.appName, entry.packageName)
        val existing = grouped[key]
        if (existing == null) {
            grouped[key] = entry.copy(
                packageName = key,
                phoneSecs = if (isPhone) entry.totalSecs else 0L,
                desktopSecs = if (!isPhone) entry.totalSecs else 0L
            )
        } else {
            val nextPhone = existing.phoneSecs + if (isPhone) entry.totalSecs else 0L
            val nextDesktop = existing.desktopSecs + if (!isPhone) entry.totalSecs else 0L
            val nextCls = when {
                existing.classification == "distracting" || entry.classification == "distracting" -> "distracting"
                existing.classification == "productive" || entry.classification == "productive" -> "productive"
                else -> "neutral"
            }
            val nextName = if ('.' in existing.appName && '.' !in entry.appName) entry.appName else existing.appName
            grouped[key] = existing.copy(
                appName = nextName,
                totalSecs = existing.totalSecs + entry.totalSecs,
                classification = nextCls,
                sourceDevice = if (nextPhone > 0 && nextDesktop > 0) "both" else existing.sourceDevice,
                phoneSecs = nextPhone,
                desktopSecs = nextDesktop,
                iconBitmap = existing.iconBitmap ?: entry.iconBitmap,
                iconDataUrl = existing.iconDataUrl ?: entry.iconDataUrl
            )
        }
    }
    phoneApps.forEach { add(it, isPhone = true) }
    desktopApps.forEach { add(it, isPhone = false) }
    return grouped.values.sortedByDescending { it.totalSecs }
}

private fun formatDuration(secs: Long): String {
    if (secs < 60) return "${secs}s"
    val mins = secs / 60
    if (mins < 60) return "${mins}m"
    val hours = mins / 60
    val remMins = mins % 60
    return if (remMins > 0) "${hours}h ${remMins}m" else "${hours}h"
}
