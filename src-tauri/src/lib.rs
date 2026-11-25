// lib.rs — Tauri application setup, Tauri commands, and window management

mod autostart;
mod browser_listener;
mod db;
mod google;
mod state_machine;
mod win32_watcher;

use db::{
    close_session, delete_goal, get_or_init_device_id, get_setting, get_today_usage_report,
    ignore_screentime_app as db_ignore_screentime_app, ignore_upcoming_item, insert_goal,
    insert_session, list_goals, list_ignored_screentime_apps, list_ignored_upcoming_ids,
    list_ignored_upcoming_items, list_recent_sessions, open_db, set_app_classification,
    set_goal_active, set_setting, spawn_event_writer, spawn_usage_writer, unignore_screentime_app,
    unignore_upcoming_item, AppUsageDelta, DbHandle, IgnoredScreentimeApp, IgnoredUpcomingItem,
    LongTermGoal, SessionSummary, TodayUsageReport,
};
use google::{GoogleStatus, UpcomingItem};
use state_machine::{spawn_engine, EngineCommand, SessionState, SharedState};
use std::sync::{Arc, Mutex};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize,
};
use tokio::sync::mpsc;

// ── App state accessible from Tauri commands ─────────────────────────────────

pub struct AppState {
    pub engine_state: SharedState,
    pub cmd_tx: mpsc::Sender<EngineCommand>,
    pub db: DbHandle,
    pub device_id: String,
    /// Track current session_id so we can close it
    pub current_session_id: Arc<Mutex<Option<i64>>>,
}

// ── Tauri commands ────────────────────────────────────────────────────────────

#[tauri::command]
async fn get_session_state(state: tauri::State<'_, AppState>) -> Result<SessionState, String> {
    Ok(state.engine_state.lock().unwrap().state.clone())
}

#[tauri::command]
async fn start_session(
    category: String,
    label: String,
    target_minutes: u32,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let target_secs = (target_minutes as i64) * 60;

    // Insert into DB
    let session_id = insert_session(&state.db, &category, &label, target_secs)
        .map_err(|e| e.to_string())?;

    *state.current_session_id.lock().unwrap() = Some(session_id);

    state
        .cmd_tx
        .send(EngineCommand::StartSession {
            category,
            label,
            target_minutes,
            session_id,
        })
        .await
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
async fn stop_session(state: tauri::State<'_, AppState>) -> Result<(), String> {
    // Determine elapsed for DB
    let (session_id, elapsed) = {
        let engine = state.engine_state.lock().unwrap();
        let sid = engine.session_id;
        let elapsed = engine.elapsed_seconds as i64;
        (sid, elapsed)
    };

    if let Some(sid) = session_id {
        close_session(&state.db, sid, elapsed).map_err(|e| e.to_string())?;
    }

    state
        .cmd_tx
        .send(EngineCommand::StopSession)
        .await
        .map_err(|e| e.to_string())?;

    Ok(())
}

#[tauri::command]
async fn dismiss_nudge(state: tauri::State<'_, AppState>) -> Result<(), String> {
    state
        .cmd_tx
        .send(EngineCommand::DismissNudge)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn switch_to_chilling(state: tauri::State<'_, AppState>) -> Result<(), String> {
    state
        .cmd_tx
        .send(EngineCommand::SwitchToChilling)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn switch_category(category: String, state: tauri::State<'_, AppState>) -> Result<(), String> {
    state
        .cmd_tx
        .send(EngineCommand::SwitchCategory(category))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn snooze_minutes(minutes: u32, state: tauri::State<'_, AppState>) -> Result<(), String> {
    state
        .cmd_tx
        .send(EngineCommand::SnoozeMinutes(minutes))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn toggle_pause(state: tauri::State<'_, AppState>) -> Result<bool, String> {
    state
        .cmd_tx
        .send(EngineCommand::TogglePause)
        .await
        .map_err(|e| e.to_string())?;
    let paused = state.engine_state.lock().unwrap().is_paused;
    Ok(paused)
}

#[tauri::command]
async fn extend_target(minutes: u32, state: tauri::State<'_, AppState>) -> Result<u32, String> {
    state
        .cmd_tx
        .send(EngineCommand::ExtendTarget(minutes))
        .await
        .map_err(|e| e.to_string())?;
    let target = match &state.engine_state.lock().unwrap().state {
        SessionState::Active { target_minutes, .. } => *target_minutes,
        _ => 0,
    };
    Ok(target)
}

// ── Long-Term Goals & History commands ───────────────────────────────────────

#[tauri::command]
async fn get_goals(state: tauri::State<'_, AppState>) -> Result<Vec<LongTermGoal>, String> {
    list_goals(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_goal(
    title: String,
    description: String,
    target_category: String,
    deter_categories: Vec<String>,
    default_minutes: u32,
    state: tauri::State<'_, AppState>,
) -> Result<LongTermGoal, String> {
    insert_goal(
        &state.db,
        title.trim(),
        description.trim(),
        &target_category,
        &deter_categories,
        default_minutes,
    )
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn toggle_goal(
    id: i64,
    is_active: bool,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    set_goal_active(&state.db, id, is_active).map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_goal(id: i64, state: tauri::State<'_, AppState>) -> Result<(), String> {
    delete_goal(&state.db, id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_recent_sessions(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<SessionSummary>, String> {
    list_recent_sessions(&state.db, 15).map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_today_usage(
    state: tauri::State<'_, AppState>,
) -> Result<TodayUsageReport, String> {
    let _ = state.cmd_tx.send(EngineCommand::FlushUsage).await;
    tokio::time::sleep(std::time::Duration::from_millis(30)).await;
    get_today_usage_report(&state.db, &state.device_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_app_productive(
    exe_name: String,
    is_productive: Option<bool>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    set_app_classification(&state.db, &exe_name, is_productive).map_err(|e| e.to_string())
}

#[tauri::command]
async fn dismiss_upcoming_item(
    item_id: String,
    title: String,
    source: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    ignore_upcoming_item(&state.db, &item_id, &title, &source).map_err(|e| e.to_string())
}

#[tauri::command]
async fn restore_upcoming_item(
    item_id: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    unignore_upcoming_item(&state.db, &item_id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_ignored_upcoming_items(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<IgnoredUpcomingItem>, String> {
    list_ignored_upcoming_items(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn ignore_screentime_app(
    exe_name: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    db_ignore_screentime_app(&state.db, &exe_name).map_err(|e| e.to_string())
}

#[tauri::command]
async fn restore_screentime_app(
    exe_name: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    unignore_screentime_app(&state.db, &exe_name).map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_ignored_screentime_apps(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<IgnoredScreentimeApp>, String> {
    list_ignored_screentime_apps(&state.db).map_err(|e| e.to_string())
}

// ── Google Tasks & Calendar commands ─────────────────────────────────────────

#[tauri::command]
async fn get_google_status(state: tauri::State<'_, AppState>) -> Result<GoogleStatus, String> {
    google::get_status(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn save_google_config(
    backend_url: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    google::save_backend_url(&state.db, &backend_url).map_err(|e| e.to_string())
}

#[tauri::command]
async fn connect_google(state: tauri::State<'_, AppState>) -> Result<GoogleStatus, String> {
    google::connect_oauth(state.db.clone())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn disconnect_google(state: tauri::State<'_, AppState>) -> Result<(), String> {
    google::disconnect(state.db.clone())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_upcoming_items(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<UpcomingItem>, String> {
    let items = google::fetch_upcoming_items(&state.db)
        .await
        .map_err(|e| e.to_string())?;
    let ignored = list_ignored_upcoming_ids(&state.db).map_err(|e| e.to_string())?;
    let order_json = get_setting(&state.db, "upcoming_item_order").map_err(|e| e.to_string())?;
    let order: Vec<String> = order_json
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let mut filtered: Vec<UpcomingItem> = items
        .into_iter()
        .filter(|i| !ignored.contains(&i.id))
        .collect();

    if !order.is_empty() {
        let mut pos_map = std::collections::HashMap::new();
        for (idx, id) in order.iter().enumerate() {
            pos_map.insert(id.as_str(), idx);
        }
        filtered.sort_by_key(|item| pos_map.get(item.id.as_str()).copied().unwrap_or(usize::MAX));
    }

    Ok(filtered)
}

#[tauri::command]
async fn save_upcoming_order(
    order: Vec<String>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let json = serde_json::to_string(&order).map_err(|e| e.to_string())?;
    set_setting(&state.db, "upcoming_item_order", &json).map_err(|e| e.to_string())
}

// ── Autostart commands ───────────────────────────────────────────────────────

#[tauri::command]
async fn get_autostart() -> Result<bool, String> {
    Ok(autostart::is_autostart_enabled())
}

#[tauri::command]
async fn set_autostart(enabled: bool) -> Result<bool, String> {
    autostart::set_autostart_enabled(enabled).map_err(|e| e.to_string())?;
    Ok(autostart::is_autostart_enabled())
}

// ── Window resize / reposition helpers ───────────────────────────────────────

fn apply_window_bounds(
    win: &tauri::WebviewWindow,
    x: i32,
    y: i32,
    w: u32,
    h: u32,
    always_on_top: bool,
    skip_taskbar: bool,
) -> Result<(), String> {
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR};
        use windows::Win32::Graphics::Gdi::{SetWindowRgn, HRGN};
        use windows::Win32::UI::WindowsAndMessaging::{
            SetWindowPos, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOCOPYBITS,
        };
        if let Ok(hwnd) = win.hwnd() {
            unsafe {
                let color_none: u32 = 0xFFFFFFFE; // DWMWA_COLOR_NONE
                let _ = DwmSetWindowAttribute(
                    HWND(hwnd.0 as *mut _),
                    DWMWA_BORDER_COLOR,
                    &color_none as *const u32 as *const std::ffi::c_void,
                    std::mem::size_of::<u32>() as u32,
                );
                let _ = SetWindowRgn(HWND(hwnd.0 as *mut _), HRGN(std::ptr::null_mut()), false);
                let _ = SetWindowPos(
                    HWND(hwnd.0 as *mut _),
                    if always_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    x,
                    y,
                    w as i32,
                    h as i32,
                    SWP_NOACTIVATE | SWP_NOCOPYBITS,
                );
            }
            let _ = win.set_always_on_top(always_on_top);
            let _ = win.set_skip_taskbar(skip_taskbar);
            return Ok(());
        }
    }

    win.set_position(PhysicalPosition::new(x, y)).map_err(|e| e.to_string())?;
    win.set_size(PhysicalSize::new(w, h)).map_err(|e| e.to_string())?;
    win.set_always_on_top(always_on_top).map_err(|e| e.to_string())?;
    let _ = win.set_skip_taskbar(skip_taskbar);
    Ok(())
}

/// Resize and center window for the Main Dashboard (920 × 620).
#[tauri::command]
async fn resize_window_dashboard(app: AppHandle) -> Result<(), String> {
    let win = app.get_webview_window("main").ok_or("no main window")?;
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .ok_or("no monitor")?;
    let size = monitor.size();
    let scale = monitor.scale_factor();

    let w = (980.0 * scale) as u32;
    let h = (680.0 * scale) as u32;
    let x = (size.width.saturating_sub(w) / 2) as i32;
    let y = (size.height.saturating_sub(h) / 2) as i32;

    apply_window_bounds(&win, x, y, w, h, false, false)
}

/// Resize and center window for the Intent Picker (390 × 540).
#[tauri::command]
async fn resize_window_intent(app: AppHandle) -> Result<(), String> {
    let win = app.get_webview_window("main").ok_or("no main window")?;
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .ok_or("no monitor")?;
    let size = monitor.size();
    let scale = monitor.scale_factor();

    let w = (390.0 * scale) as u32;
    let h = (540.0 * scale) as u32;
    let x = (size.width.saturating_sub(w) / 2) as i32;
    let y = (size.height.saturating_sub(h) / 2) as i32;

    apply_window_bounds(&win, x, y, w, h, true, true)
}

/// Position window for the corner pill and clip hit-testing to the 48x48 square.
#[tauri::command]
async fn resize_window_pill(app: AppHandle) -> Result<(), String> {
    let win = app.get_webview_window("main").ok_or("no main window")?;
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .ok_or("no monitor")?;
    let screen_size = monitor.size();
    let scale = monitor.scale_factor();

    let w = (244.0 * scale) as u32;
    let h = (220.0 * scale) as u32;
    // top-right with 12px margin
    let x = (screen_size.width.saturating_sub(w).saturating_sub((12.0 * scale) as u32)) as i32;
    let y = (12.0 * scale) as i32;

    apply_window_bounds(&win, x, y, w, h, true, true)?;

    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
        if let Ok(hwnd) = win.hwnd() {
            let total_w = w as i32;
            let pill_w = (48.0 * scale) as i32;
            let pill_h = (48.0 * scale) as i32;
            let x1 = total_w - pill_w;
            let y1 = 0;
            let x2 = total_w;
            let y2 = pill_h;
            unsafe {
                let rgn = CreateRectRgn(x1, y1, x2, y2);
                let _ = SetWindowRgn(HWND(hwnd.0 as *mut _), rgn, true);
            }
        }
    }

    Ok(())
}

/// Expand hit-test region on hover (instant, 0ms, no window resize/move, zero blink).
#[tauri::command]
async fn set_pill_region_expanded(app: AppHandle) -> Result<(), String> {
    let win = app.get_webview_window("main").ok_or("no main window")?;
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::{HRGN, SetWindowRgn};
        if let Ok(hwnd) = win.hwnd() {
            unsafe {
                let _ = SetWindowRgn(HWND(hwnd.0 as *mut _), HRGN(std::ptr::null_mut()), true);
            }
        }
    }
    Ok(())
}

/// Contract hit-test region back to the 48x48 corner when mouse leaves.
#[tauri::command]
async fn set_pill_region_collapsed(app: AppHandle) -> Result<(), String> {
    let win = app.get_webview_window("main").ok_or("no main window")?;
    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
        if let Ok(hwnd) = win.hwnd() {
            let monitor = win.current_monitor().ok().flatten().ok_or("no monitor")?;
            let scale = monitor.scale_factor();
            let total_w = (244.0 * scale) as i32;
            let pill_w = (48.0 * scale) as i32;
            let pill_h = (48.0 * scale) as i32;
            let x1 = total_w - pill_w;
            let y1 = 0;
            let x2 = total_w;
            let y2 = pill_h;
            unsafe {
                let rgn = CreateRectRgn(x1, y1, x2, y2);
                let _ = SetWindowRgn(HWND(hwnd.0 as *mut _), rgn, true);
            }
        }
    }
    Ok(())
}

/// Expand window to nudge card size (280 × 220), top-right.
#[tauri::command]
async fn resize_window_nudge(app: AppHandle) -> Result<(), String> {
    let win = app.get_webview_window("main").ok_or("no main window")?;
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .ok_or("no monitor")?;
    let screen_size = monitor.size();
    let scale = monitor.scale_factor();

    let w = (280.0 * scale) as u32;
    let h = (220.0 * scale) as u32;
    let x = (screen_size.width.saturating_sub(w).saturating_sub((12.0 * scale) as u32)) as i32;
    let y = (12.0 * scale) as i32;

    apply_window_bounds(&win, x, y, w, h, true, true)
}

// ── App builder ───────────────────────────────────────────────────────────────

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .setup(|app| {
            let app_handle = app.handle().clone();

            // ── Open DB ──────────────────────────────────────────────────────
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to resolve app data dir");
            let db = open_db(data_dir).expect("Failed to open SQLite DB");
            let device_id = get_or_init_device_id(&db).expect("Failed to init device_id");

            // ── Channels ─────────────────────────────────────────────────────
            let (event_tx, event_rx) = mpsc::channel::<state_machine::FocusEvent>(512);
            let (usage_tx, usage_rx) = mpsc::channel::<Vec<AppUsageDelta>>(128);
            let (cmd_tx, cmd_rx) = mpsc::channel::<EngineCommand>(64);

            // Start batched event & usage writers
            spawn_event_writer(db.clone(), event_rx);
            spawn_usage_writer(db.clone(), device_id.clone(), usage_rx);

            // ── Get HWND of main Tauri window ────────────────────────────────
            let win = app.get_webview_window("main").expect("main window missing");

            // Extract HWND via raw-window-handle 0.6
            use raw_window_handle::{HasWindowHandle, RawWindowHandle};
            let hwnd_raw: isize = match win.window_handle().map(|h| h.as_raw()) {
                Ok(RawWindowHandle::Win32(h)) => h.hwnd.get(),
                _ => 0,
            };

            // ── Spawn Win32 watcher (dedicated OS thread) ───────────────────
            let (win_rx, _stop_flag) = win32_watcher::spawn_watcher(hwnd_raw);

            // Forward SESSION_UNLOCK sentinel events to the frontend
            let win_rx = {
                let (fwd_tx, fwd_rx) = mpsc::channel::<win32_watcher::WindowEvent>(256);
                let app2 = app_handle.clone();
                let fwd_tx_clone = fwd_tx.clone();
                // Intercept in a task
                tauri::async_runtime::spawn(async move {
                    let mut rx = win_rx;
                    while let Some(ev) = rx.recv().await {
                        if ev.exe_name == "__SESSION_UNLOCK__" {
                            let _ = app2.emit("show-intent-picker", ());
                        } else {
                            let _ = fwd_tx_clone.send(ev).await;
                        }
                    }
                });
                fwd_rx
            };

            // ── Spawn local browser extension listener (127.0.0.1:47321) ───
            let browser_rx = browser_listener::spawn_browser_listener();

            // ── Spawn state machine engine ───────────────────────────────────
            let engine_state = spawn_engine(win_rx, browser_rx, cmd_rx, event_tx, usage_tx, app_handle.clone());

            // ── Enable auto-start on boot by default (once) ──────────────────
            if get_setting(&db, "autostart_initialized").ok().flatten().is_none() {
                let _ = autostart::set_autostart_enabled(true);
                let _ = set_setting(&db, "autostart_initialized", "1");
            }

            // ── Register app state ───────────────────────────────────────────
            app.manage(AppState {
                engine_state,
                cmd_tx,
                db,
                device_id,
                current_session_id: Arc::new(Mutex::new(None)),
            });

            // ── Show Dashboard on launch ─────────────────────────────────────
            let _ = app_handle.emit("show-dashboard", ());

            // Position window for Dashboard on launch
            let win2 = app.get_webview_window("main").unwrap();
            let _ = win2.set_always_on_top(false);
            let _ = win2.set_skip_taskbar(false);
            #[cfg(target_os = "windows")]
            if let Ok(hwnd) = win2.hwnd() {
                use windows::Win32::Foundation::HWND;
                use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_BORDER_COLOR};
                unsafe {
                    let color_none: u32 = 0xFFFFFFFE; // DWMWA_COLOR_NONE
                    let _ = DwmSetWindowAttribute(
                        HWND(hwnd.0 as *mut _),
                        DWMWA_BORDER_COLOR,
                        &color_none as *const u32 as *const std::ffi::c_void,
                        std::mem::size_of::<u32>() as u32,
                    );
                }
            }
            if let Ok(Some(monitor)) = win2.current_monitor() {
                let size = monitor.size();
                let scale = monitor.scale_factor();
                let w = (980.0 * scale) as u32;
                let h = (680.0 * scale) as u32;
                let x = (size.width.saturating_sub(w) / 2) as i32;
                let y = (size.height.saturating_sub(h) / 2) as i32;
                let _ = win2.set_size(PhysicalSize::new(w, h));
                let _ = win2.set_position(PhysicalPosition::new(x, y));
            }

            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_session_state,
            start_session,
            stop_session,
            dismiss_nudge,
            switch_to_chilling,
            switch_category,
            toggle_pause,
            extend_target,
            snooze_minutes,
            get_goals,
            add_goal,
            toggle_goal,
            remove_goal,
            get_recent_sessions,
            get_today_usage,
            set_app_productive,
            dismiss_upcoming_item,
            restore_upcoming_item,
            get_ignored_upcoming_items,
            ignore_screentime_app,
            restore_screentime_app,
            get_ignored_screentime_apps,
            get_google_status,
            save_google_config,
            connect_google,
            disconnect_google,
            get_upcoming_items,
            save_upcoming_order,
            get_autostart,
            set_autostart,
            resize_window_dashboard,
            resize_window_intent,
            resize_window_pill,
            set_pill_region_expanded,
            set_pill_region_collapsed,
            resize_window_nudge,
        ])
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}
