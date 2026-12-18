// lib.rs — Tauri application setup, Tauri commands, and window management

mod app_meta;
mod autostart;
mod browser_listener;
mod db;
mod google;
mod mobile_sync;
mod msix;
mod state_machine;
mod telemetry;
mod win32_watcher;

use db::{
    add_distracting_item as db_add_distracting_item, add_neutral_item as db_add_neutral_item,
    clear_phone_usage as db_clear_phone_usage, close_session, delete_daily_todo as db_delete_daily_todo, delete_goal, delete_local_task,
    ensure_app_metadata, get_logged_seconds_by_label, get_or_init_device_id, get_phone_usage_report,
    get_setting, get_today_usage_report, get_usage_report_for_date, get_weekly_usage_trend,
    ignore_screentime_app as db_ignore_screentime_app, ignore_upcoming_item, insert_daily_todo,
    insert_goal, insert_local_task, insert_session, list_daily_todos, list_distracting_items,
    list_goals, list_ignored_screentime_apps, list_ignored_upcoming_ids,
    list_ignored_upcoming_items, list_local_tasks, list_neutral_items, list_recent_sessions,
    list_usage_dates, list_exempt_blocker_items, open_db,
    remove_distracting_item as db_remove_distracting_item,
    remove_neutral_item as db_remove_neutral_item, rename_session as db_rename_session,
    seed_default_distracting_items, set_app_classification, set_goal_active, set_setting,
    spawn_event_writer, spawn_usage_writer, toggle_daily_todo as db_toggle_daily_todo,
    unignore_screentime_app, unignore_upcoming_item, write_usage_deltas, DailyTodoItem,
    DailyTrendPoint, DbHandle, IgnoredScreentimeApp, IgnoredUpcomingItem, LongTermGoal,
    PhoneUsageReport, SessionSummary, TodayUsageReport, UsageWriteBatch,
};
use google::{GoogleStatus, UpcomingItem};
use state_machine::{spawn_engine, EngineCommand, SessionState, SharedState};
use telemetry::TelemetryClient;
use std::collections::HashSet;
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc, Mutex,
};
use tauri::{
    menu::{Menu, MenuItem},
    tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent},
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize,
};
use tokio::sync::mpsc;

// ── App state accessible from Tauri commands ─────────────────────────────────

pub struct AppState {
    pub engine_state: SharedState,
    pub cmd_tx: mpsc::Sender<EngineCommand>,
    pub db: DbHandle,
    pub device_id: String,
    pub close_to_tray: Arc<AtomicBool>,
    pub quitting: Arc<AtomicBool>,
    pub telemetry: TelemetryClient,
    pub distracting_set: Arc<Mutex<HashSet<String>>>,
    pub exempt_set: Arc<Mutex<HashSet<String>>>,
    pub pending_tab_close_domain: Arc<Mutex<Option<String>>>,
    /// Track current session_id so we can close it
    pub current_session_id: Arc<Mutex<Option<i64>>>,
    /// Saved (x, y) position of the timer pill window
    pub pill_pos: Mutex<Option<(i32, i32)>>,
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

    state.telemetry.track(
        "session_started",
        Some(serde_json::json!({
            "category": category,
            "target_minutes": target_minutes,
        })),
    );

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
    // Determine elapsed and category for DB & telemetry, and clear current_session_id
    // so RunEvent::Exit does not re-close an already finished session with elapsed=0.
    let (engine_sid, elapsed, category) = {
        let engine = state.engine_state.lock().unwrap();
        let sid = engine.session_id;
        let elapsed = engine.elapsed_seconds as i64;
        let cat = engine.category.clone();
        (sid, elapsed, cat)
    };
    let tracked_sid = state.current_session_id.lock().unwrap().take();

    if let Some(sid) = tracked_sid.or(engine_sid) {
        close_session(&state.db, sid, elapsed).map_err(|e| e.to_string())?;
        state.telemetry.track(
            "session_ended",
            Some(serde_json::json!({
                "category": category,
                "duration_minutes": elapsed / 60,
            })),
        );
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
    let (elapsed, old_cat) = {
        let engine = state.engine_state.lock().unwrap();
        (engine.elapsed_seconds as i64, engine.category.clone())
    };
    if let Some(old_sid) = state.current_session_id.lock().unwrap().take() {
        let _ = close_session(&state.db, old_sid, elapsed);
        state.telemetry.track(
            "session_ended",
            Some(serde_json::json!({
                "category": old_cat,
                "duration_minutes": elapsed / 60,
            })),
        );
    }

    let new_sid =
        insert_session(&state.db, "Chilling", "Chilling", 25 * 60).map_err(|e| e.to_string())?;
    *state.current_session_id.lock().unwrap() = Some(new_sid);

    state.telemetry.track(
        "session_started",
        Some(serde_json::json!({
            "category": "Chilling",
            "target_minutes": 25,
        })),
    );

    state
        .cmd_tx
        .send(EngineCommand::StartSession {
            category: "Chilling".to_string(),
            label: "Chilling".to_string(),
            target_minutes: 25,
            session_id: new_sid,
        })
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn switch_category(category: String, state: tauri::State<'_, AppState>) -> Result<(), String> {
    let (elapsed, old_cat, old_label, old_target) = {
        let s = state.engine_state.lock().unwrap();
        let (lbl, tgt) = match &s.state {
            SessionState::Active {
                task_label,
                target_minutes,
                ..
            } => (task_label.clone(), *target_minutes),
            _ => (s.label.clone(), s.target_minutes),
        };
        (s.elapsed_seconds as i64, s.category.clone(), lbl, tgt)
    };

    if let Some(old_sid) = state.current_session_id.lock().unwrap().take() {
        let _ = close_session(&state.db, old_sid, elapsed);
        state.telemetry.track(
            "session_ended",
            Some(serde_json::json!({
                "category": old_cat,
                "duration_minutes": elapsed / 60,
            })),
        );
    }

    let new_label = if matches!(category.as_str(), "Gaming" | "Chilling") {
        String::new()
    } else {
        old_label
    };
    let new_target = if old_target > 0 { old_target } else { 25 };

    let new_sid = insert_session(&state.db, &category, &new_label, (new_target as i64) * 60)
        .map_err(|e| e.to_string())?;
    *state.current_session_id.lock().unwrap() = Some(new_sid);

    state.telemetry.track(
        "session_started",
        Some(serde_json::json!({
            "category": category,
            "target_minutes": new_target,
        })),
    );

    state
        .cmd_tx
        .send(EngineCommand::StartSession {
            category,
            label: new_label,
            target_minutes: new_target,
            session_id: new_sid,
        })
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
    list_recent_sessions(&state.db, 200).map_err(|e| e.to_string())
}

async fn flush_usage_and_wait(cmd_tx: &mpsc::Sender<EngineCommand>) {
    let (ack_tx, ack_rx) = tokio::sync::oneshot::channel();
    if cmd_tx
        .send(EngineCommand::FlushUsage(Some(ack_tx)))
        .await
        .is_ok()
    {
        let _ = tokio::time::timeout(std::time::Duration::from_secs(1), ack_rx).await;
    }
}

#[tauri::command]
async fn get_today_usage(
    state: tauri::State<'_, AppState>,
) -> Result<TodayUsageReport, String> {
    flush_usage_and_wait(&state.cmd_tx).await;
    get_today_usage_report(&state.db, &state.device_id).map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
struct LocalSyncInfo {
    port: u16,
    lan_ip: Option<String>,
}

#[tauri::command]
async fn get_phone_usage(
    date: Option<String>,
    state: tauri::State<'_, AppState>,
) -> Result<PhoneUsageReport, String> {
    get_phone_usage_report(&state.db, date.as_deref()).map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_local_sync_info() -> Result<LocalSyncInfo, String> {
    Ok(LocalSyncInfo {
        port: mobile_sync::MOBILE_SYNC_PORT,
        lan_ip: mobile_sync::get_local_lan_ip(),
    })
}

#[tauri::command]
async fn clear_phone_usage(state: tauri::State<'_, AppState>) -> Result<(), String> {
    db_clear_phone_usage(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_usage_dates(state: tauri::State<'_, AppState>) -> Result<Vec<String>, String> {
    list_usage_dates(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_usage_for_date(
    date: String,
    state: tauri::State<'_, AppState>,
) -> Result<TodayUsageReport, String> {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    if date == today {
        flush_usage_and_wait(&state.cmd_tx).await;
    }
    get_usage_report_for_date(&state.db, &state.device_id, &date).map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_weekly_trend(state: tauri::State<'_, AppState>) -> Result<Vec<DailyTrendPoint>, String> {
    flush_usage_and_wait(&state.cmd_tx).await;
    get_weekly_usage_trend(&state.db, &state.device_id).map_err(|e| e.to_string())
}

#[derive(serde::Serialize)]
struct ExtensionStatus {
    connected: bool,
    last_seen_secs: Option<u64>,
}

#[tauri::command]
async fn get_extension_status(state: tauri::State<'_, AppState>) -> Result<ExtensionStatus, String> {
    let last = state.engine_state.lock().unwrap().last_browser_ping;
    match last {
        Some(t) => {
            let secs = t.elapsed().as_secs();
            Ok(ExtensionStatus {
                connected: secs < 90,
                last_seen_secs: Some(secs),
            })
        }
        None => Ok(ExtensionStatus {
            connected: false,
            last_seen_secs: None,
        }),
    }
}

#[tauri::command]
async fn set_app_productive(
    exe_name: String,
    is_productive: Option<bool>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    set_app_classification(&state.db, &exe_name, is_productive).map_err(|e| e.to_string())?;
    let updated = list_exempt_blocker_items(&state.db).unwrap_or_default();
    *state.exempt_set.lock().unwrap() = updated;
    Ok(())
}

#[tauri::command]
async fn dismiss_upcoming_item(
    item_id: String,
    title: String,
    source: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    if let Some(raw_id) = item_id.strip_prefix("local:") {
        if let Ok(num_id) = raw_id.parse::<i64>() {
            return delete_local_task(&state.db, num_id).map_err(|e| e.to_string());
        }
    }
    ignore_upcoming_item(&state.db, &item_id, &title, &source).map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_local_task(
    title: String,
    category: String,
    state: tauri::State<'_, AppState>,
) -> Result<UpcomingItem, String> {
    let row = insert_local_task(&state.db, &title, &category).map_err(|e| e.to_string())?;
    let logged_map = get_logged_seconds_by_label(&state.db).unwrap_or_default();
    let logged_secs = logged_map
        .get(&row.title.trim().to_lowercase())
        .copied()
        .unwrap_or(0);
    Ok(UpcomingItem {
        id: format!("local:{}", row.id),
        source: "local".to_string(),
        title: row.title,
        when_label: "Local task".to_string(),
        notes: String::new(),
        suggested_category: row.category,
        logged_secs,
    })
}

#[tauri::command]
async fn get_daily_todos(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<DailyTodoItem>, String> {
    list_daily_todos(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_daily_todo(
    title: String,
    category: String,
    is_recurring: bool,
    state: tauri::State<'_, AppState>,
) -> Result<DailyTodoItem, String> {
    if title.trim().is_empty() {
        return Err("Todo title cannot be empty".to_string());
    }
    insert_daily_todo(&state.db, &title, &category, is_recurring).map_err(|e| e.to_string())
}

#[tauri::command]
async fn toggle_daily_todo(
    id: i64,
    state: tauri::State<'_, AppState>,
) -> Result<DailyTodoItem, String> {
    db_toggle_daily_todo(&state.db, id).map_err(|e| e.to_string())
}

#[tauri::command]
async fn delete_daily_todo(
    id: i64,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    db_delete_daily_todo(&state.db, id).map_err(|e| e.to_string())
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
    db_ignore_screentime_app(&state.db, &exe_name).map_err(|e| e.to_string())?;
    let updated = list_exempt_blocker_items(&state.db).unwrap_or_default();
    *state.exempt_set.lock().unwrap() = updated;
    Ok(())
}

#[tauri::command]
async fn restore_screentime_app(
    exe_name: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    unignore_screentime_app(&state.db, &exe_name).map_err(|e| e.to_string())?;
    let updated = list_exempt_blocker_items(&state.db).unwrap_or_default();
    *state.exempt_set.lock().unwrap() = updated;
    Ok(())
}

#[tauri::command]
async fn get_ignored_screentime_apps(
    state: tauri::State<'_, AppState>,
) -> Result<Vec<IgnoredScreentimeApp>, String> {
    list_ignored_screentime_apps(&state.db).map_err(|e| e.to_string())
}

// ── Distracting Apps & Websites Blocker commands ─────────────────────────────

#[tauri::command]
async fn get_distracting_items(state: tauri::State<'_, AppState>) -> Result<Vec<String>, String> {
    list_distracting_items(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_distracting_item(
    name: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, String> {
    let added = db_add_distracting_item(&state.db, &name).map_err(|e| e.to_string())?;
    state.distracting_set.lock().unwrap().insert(added);
    list_distracting_items(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_distracting_item(
    name: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, String> {
    db_remove_distracting_item(&state.db, &name).map_err(|e| e.to_string())?;
    state
        .distracting_set
        .lock()
        .unwrap()
        .remove(&name.trim().to_lowercase());
    list_distracting_items(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_neutral_items(state: tauri::State<'_, AppState>) -> Result<Vec<String>, String> {
    list_neutral_items(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn add_neutral_item(
    name: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, String> {
    db_add_neutral_item(&state.db, &name).map_err(|e| e.to_string())?;
    let updated = list_exempt_blocker_items(&state.db).unwrap_or_default();
    *state.exempt_set.lock().unwrap() = updated;
    list_neutral_items(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn remove_neutral_item(
    name: String,
    state: tauri::State<'_, AppState>,
) -> Result<Vec<String>, String> {
    db_remove_neutral_item(&state.db, &name).map_err(|e| e.to_string())?;
    let updated = list_exempt_blocker_items(&state.db).unwrap_or_default();
    *state.exempt_set.lock().unwrap() = updated;
    list_neutral_items(&state.db).map_err(|e| e.to_string())
}

#[tauri::command]
async fn rename_session(
    session_id: i64,
    label: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    db_rename_session(&state.db, session_id, &label).map_err(|e| e.to_string())
}

#[tauri::command]
async fn close_distracting_target(
    target: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let lower = target.trim().to_lowercase();
    let is_website = !lower.ends_with(".exe");

    if is_website {
        *state.pending_tab_close_domain.lock().unwrap() = Some(lower.clone());
    } else {
        #[cfg(target_os = "windows")]
        {
            use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
            use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_CLOSE};
            let hwnd_raw = state.engine_state.lock().unwrap().offending_hwnd;
            if hwnd_raw != 0 {
                unsafe {
                    let _ = PostMessageW(
                        HWND(hwnd_raw as *mut _),
                        WM_CLOSE,
                        WPARAM(0),
                        LPARAM(0),
                    );
                }
            }
        }
    }

    let _ = state.cmd_tx.send(EngineCommand::ClearBlocker(lower)).await;
    Ok(())
}

#[tauri::command]
async fn snooze_distracting_target(
    target: String,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    state
        .cmd_tx
        .send(EngineCommand::SnoozeBlocker(target))
        .await
        .map_err(|e| e.to_string())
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
    let local_rows = list_local_tasks(&state.db).map_err(|e| e.to_string())?;
    let mut items: Vec<UpcomingItem> = local_rows
        .into_iter()
        .map(|r| UpcomingItem {
            id: format!("local:{}", r.id),
            source: "local".to_string(),
            title: r.title,
            when_label: "Local task".to_string(),
            notes: String::new(),
            suggested_category: r.category,
            logged_secs: 0,
        })
        .collect();

    let status = google::get_status(&state.db).map_err(|e| e.to_string())?;
    if status.connected {
        let google_items = google::fetch_upcoming_items(&state.db)
            .await
            .map_err(|e| e.to_string())?;
        items.extend(google_items);
    }

    let ignored = list_ignored_upcoming_ids(&state.db).map_err(|e| e.to_string())?;
    let logged_map = get_logged_seconds_by_label(&state.db).unwrap_or_default();
    let order_json = get_setting(&state.db, "upcoming_item_order").map_err(|e| e.to_string())?;
    let order: Vec<String> = order_json
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    let mut filtered: Vec<UpcomingItem> = items
        .into_iter()
        .filter(|i| !ignored.contains(&i.id))
        .map(|mut i| {
            i.logged_secs = logged_map
                .get(&i.title.trim().to_lowercase())
                .copied()
                .unwrap_or(0);
            i
        })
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

#[tauri::command]
async fn get_close_to_tray(state: tauri::State<'_, AppState>) -> Result<bool, String> {
    Ok(state.close_to_tray.load(Ordering::Relaxed))
}

#[tauri::command]
async fn set_close_to_tray(
    enabled: bool,
    state: tauri::State<'_, AppState>,
) -> Result<bool, String> {
    state.close_to_tray.store(enabled, Ordering::Relaxed);
    set_setting(&state.db, "close_to_tray", if enabled { "1" } else { "0" })
        .map_err(|e| e.to_string())?;
    Ok(enabled)
}

#[tauri::command]
async fn get_onboarding_completed(state: tauri::State<'_, AppState>) -> Result<bool, String> {
    let val = get_setting(&state.db, "onboarding_completed").map_err(|e| e.to_string())?;
    Ok(val.as_deref() == Some("1"))
}

#[tauri::command]
async fn set_onboarding_completed(
    completed: bool,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    set_setting(
        &state.db,
        "onboarding_completed",
        if completed { "1" } else { "0" },
    )
    .map_err(|e| e.to_string())?;
    if completed {
        state.telemetry.track("onboarding_completed", None);
    }
    Ok(())
}

#[tauri::command]
async fn get_telemetry_enabled(state: tauri::State<'_, AppState>) -> Result<bool, String> {
    Ok(state.telemetry.is_enabled())
}

#[tauri::command]
async fn set_telemetry_enabled(
    enabled: bool,
    state: tauri::State<'_, AppState>,
) -> Result<bool, String> {
    state.telemetry.set_enabled(enabled);
    set_setting(&state.db, "telemetry_enabled", if enabled { "1" } else { "0" })
        .map_err(|e| e.to_string())?;
    Ok(enabled)
}

#[tauri::command]
async fn track_telemetry_event(
    event_name: String,
    props: Option<serde_json::Value>,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    state.telemetry.track(&event_name, props);
    Ok(())
}

#[tauri::command]
async fn open_external_url(url: String) -> Result<(), String> {
    if !url.starts_with("https://") {
        return Err("Only https URLs are allowed".to_string());
    }
    google::open_browser(&url).map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_hide_island_gaming(state: tauri::State<'_, AppState>) -> Result<bool, String> {
    let val = get_setting(&state.db, "hide_island_gaming").map_err(|e| e.to_string())?;
    Ok(val.as_deref() == Some("1"))
}

#[tauri::command]
async fn set_hide_island_gaming(
    enabled: bool,
    state: tauri::State<'_, AppState>,
) -> Result<bool, String> {
    set_setting(
        &state.db,
        "hide_island_gaming",
        if enabled { "1" } else { "0" },
    )
    .map_err(|e| e.to_string())?;
    Ok(enabled)
}

#[tauri::command]
async fn get_sound_reminders(state: tauri::State<'_, AppState>) -> Result<bool, String> {
    let val = get_setting(&state.db, "sound_reminders").map_err(|e| e.to_string())?;
    Ok(val.as_deref() != Some("0"))
}

#[tauri::command]
async fn set_sound_reminders(
    enabled: bool,
    state: tauri::State<'_, AppState>,
) -> Result<bool, String> {
    set_setting(
        &state.db,
        "sound_reminders",
        if enabled { "1" } else { "0" },
    )
    .map_err(|e| e.to_string())?;
    Ok(enabled)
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
            SWP_SHOWWINDOW,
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
                let flags = if always_on_top {
                    SWP_NOACTIVATE | SWP_NOCOPYBITS | SWP_SHOWWINDOW
                } else {
                    SWP_NOACTIVATE | SWP_NOCOPYBITS
                };
                let _ = SetWindowPos(
                    HWND(hwnd.0 as *mut _),
                    if always_on_top { HWND_TOPMOST } else { HWND_NOTOPMOST },
                    x,
                    y,
                    w as i32,
                    h as i32,
                    flags,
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

    let w = (1040.0 * scale) as u32;
    let h = (720.0 * scale) as u32;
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
async fn resize_window_pill(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let win = app.get_webview_window("main").ok_or("no main window")?;
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .ok_or("no monitor")?;
    let screen_size = monitor.size();
    let scale = monitor.scale_factor();

    let w = (244.0 * scale) as u32;
    let h = (284.0 * scale) as u32;
    let pill_w = (48.0 * scale) as i32;
    let pill_h = (48.0 * scale) as i32;

    let saved = *state.pill_pos.lock().unwrap();
    let (x, y) = if let Some((sx, sy)) = saved {
        let min_x = -(w as i32 - pill_w);
        let max_x = (screen_size.width as i32 - pill_w).max(min_x);
        let max_y = (screen_size.height as i32 - pill_h).max(0);
        (sx.clamp(min_x, max_x), sy.clamp(0, max_y))
    } else {
        (
            (screen_size.width.saturating_sub(w).saturating_sub((12.0 * scale) as u32)) as i32,
            (12.0 * scale) as i32,
        )
    };

    apply_window_bounds(&win, x, y, w, h, true, true)?;

    #[cfg(target_os = "windows")]
    {
        use windows::Win32::Foundation::HWND;
        use windows::Win32::Graphics::Gdi::{CreateRectRgn, SetWindowRgn};
        if let Ok(hwnd) = win.hwnd() {
            let total_w = w as i32;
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

/// Persist the current timer pill outer window position so it stays where dragged.
#[tauri::command]
async fn save_pill_position(
    app: AppHandle,
    state: tauri::State<'_, AppState>,
) -> Result<(), String> {
    let win = app.get_webview_window("main").ok_or("no main window")?;
    let pos = win.outer_position().map_err(|e| e.to_string())?;
    *state.pill_pos.lock().unwrap() = Some((pos.x, pos.y));
    let _ = set_setting(&state.db, "pill_pos", &format!("{},{}", pos.x, pos.y));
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

/// Expand window to blocker prompt size (305 × 235), top-right.
#[tauri::command]
async fn resize_window_blocker(app: AppHandle) -> Result<(), String> {
    let win = app.get_webview_window("main").ok_or("no main window")?;
    let monitor = win
        .current_monitor()
        .ok()
        .flatten()
        .ok_or("no monitor")?;
    let screen_size = monitor.size();
    let scale = monitor.scale_factor();

    let w = (305.0 * scale) as u32;
    let h = (235.0 * scale) as u32;
    let x = (screen_size.width.saturating_sub(w).saturating_sub((12.0 * scale) as u32)) as i32;
    let y = (12.0 * scale) as i32;

    apply_window_bounds(&win, x, y, w, h, true, true)
}

// ── App builder ───────────────────────────────────────────────────────────────

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        // Second launch (Start menu / shortcut) focuses the running instance.
        // Must be the first plugin registered.
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(w) = app.get_webview_window("main") {
                let _ = w.show();
                let _ = w.unminimize();
                let _ = w.set_focus();
            }
        }))
        .setup(|app| {
            let app_handle = app.handle().clone();

            // ── Open DB ──────────────────────────────────────────────────────
            let data_dir = app
                .path()
                .app_data_dir()
                .expect("Failed to resolve app data dir");
            let db = open_db(data_dir).expect("Failed to open SQLite DB");
            let device_id = get_or_init_device_id(&db).expect("Failed to init device_id");
            let _ = seed_default_distracting_items(&db);
            let initial_distracting: HashSet<String> = list_distracting_items(&db)
                .unwrap_or_default()
                .into_iter()
                .collect();
            let distracting_set = Arc::new(Mutex::new(initial_distracting));
            let initial_exempt = list_exempt_blocker_items(&db).unwrap_or_default();
            let exempt_set = Arc::new(Mutex::new(initial_exempt));
            let pending_tab_close_domain = Arc::new(Mutex::new(None));

            // ── Channels ─────────────────────────────────────────────────────
            let (event_tx, event_rx) = mpsc::channel::<state_machine::FocusEvent>(512);
            let (usage_tx, usage_rx) = mpsc::channel::<UsageWriteBatch>(128);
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

            // Forward SESSION_UNLOCK sentinel events to the frontend and cache app icons/names
            let win_rx = {
                let (fwd_tx, fwd_rx) = mpsc::channel::<win32_watcher::WindowEvent>(256);
                let app2 = app_handle.clone();
                let fwd_tx_clone = fwd_tx.clone();
                let db_meta = db.clone();
                // Intercept in a task
                tauri::async_runtime::spawn(async move {
                    let mut rx = win_rx;
                    let mut seen_meta = HashSet::<String>::new();
                    while let Some(ev) = rx.recv().await {
                        if ev.exe_name == "__SESSION_UNLOCK__" {
                            if let Some(w) = app2.get_webview_window("main") {
                                let _ = w.show();
                                let _ = w.unminimize();
                                let _ = w.set_focus();
                            }
                            let _ = app2.emit("show-intent-picker", ());
                        } else {
                            if !ev.exe_name.is_empty() && !ev.exe_path.is_empty() {
                                let key = ev.exe_name.to_lowercase();
                                if seen_meta.insert(key) {
                                    ensure_app_metadata(&db_meta, &ev.exe_name, &ev.exe_path);
                                }
                            }
                            let _ = fwd_tx_clone.send(ev).await;
                        }
                    }
                });
                fwd_rx
            };

            // ── Spawn local browser extension listener (127.0.0.1:47321) ───
            let browser_rx = browser_listener::spawn_browser_listener(pending_tab_close_domain.clone());

            // ── Spawn local mobile sync listener (0.0.0.0:47322) ────────────
            mobile_sync::spawn_mobile_sync_server(
                app_handle.clone(),
                db.clone(),
                device_id.clone(),
            );

            // ── Spawn state machine engine ───────────────────────────────────
            let engine_state = spawn_engine(
                win_rx,
                browser_rx,
                cmd_rx,
                event_tx,
                usage_tx,
                distracting_set.clone(),
                exempt_set.clone(),
                db.clone(),
                device_id.clone(),
                app_handle.clone(),
            );

            // ── Enable / refresh auto-start to release exe ───────────────────
            if get_setting(&db, "autostart_initialized").ok().flatten().is_none() {
                if autostart::set_autostart_enabled(true).is_ok() {
                    let _ = set_setting(&db, "autostart_initialized", "1");
                }
            } else if autostart::is_autostart_enabled() {
                // Ensure any stale debug path in HKCU Run is updated to release exe
                let _ = autostart::set_autostart_enabled(true);
            }

            let close_to_tray_val = get_setting(&db, "close_to_tray")
                .ok()
                .flatten()
                .map(|v| v != "0")
                .unwrap_or(true);
            let close_to_tray = Arc::new(AtomicBool::new(close_to_tray_val));
            let quitting = Arc::new(AtomicBool::new(false));
            let telemetry_val = get_setting(&db, "telemetry_enabled")
                .ok()
                .flatten()
                .map(|v| v != "0")
                .unwrap_or(true);
            let telemetry = TelemetryClient::new(Arc::new(AtomicBool::new(telemetry_val)));
            telemetry.track("app_started", None);

            // ── System Tray setup ────────────────────────────────────────────
            let open_item = MenuItem::with_id(app, "open", "Open OneDay", true, None::<&str>)?;
            let picker_item =
                MenuItem::with_id(app, "picker", "Start Focus Session", true, None::<&str>)?;
            let quit_item = MenuItem::with_id(app, "quit", "Quit OneDay", true, None::<&str>)?;
            let tray_menu = Menu::with_items(app, &[&open_item, &picker_item, &quit_item])?;

            let mut tray_builder = TrayIconBuilder::new()
                .menu(&tray_menu)
                .tooltip("OneDay")
                .on_menu_event(|app, event| match event.id.as_ref() {
                    "open" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                        let _ = app.emit("show-dashboard", ());
                    }
                    "picker" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                        let _ = app.emit("show-intent-picker", ());
                    }
                    "quit" => {
                        if let Some(st) = app.try_state::<AppState>() {
                            st.quitting.store(true, Ordering::Relaxed);
                        }
                        app.exit(0);
                    }
                    _ => {}
                })
                .on_tray_icon_event(|tray, event| {
                    if let TrayIconEvent::Click {
                        button: MouseButton::Left,
                        button_state: MouseButtonState::Up,
                        ..
                    } = event
                    {
                        let app = tray.app_handle();
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.unminimize();
                            let _ = w.set_focus();
                        }
                    }
                });

            if let Some(icon) = app.default_window_icon() {
                tray_builder = tray_builder.icon(icon.clone());
            }
            let _tray = tray_builder.build(app)?;

            let saved_pill_pos = get_setting(&db, "pill_pos")
                .ok()
                .flatten()
                .and_then(|s| {
                    let (xs, ys) = s.split_once(',')?;
                    Some((xs.trim().parse::<i32>().ok()?, ys.trim().parse::<i32>().ok()?))
                });

            // ── Register app state ───────────────────────────────────────────
            app.manage(AppState {
                engine_state,
                cmd_tx,
                db,
                device_id,
                close_to_tray,
                quitting,
                telemetry,
                distracting_set,
                exempt_set,
                pending_tab_close_domain,
                current_session_id: Arc::new(Mutex::new(None)),
                pill_pos: Mutex::new(saved_pill_pos),
            });

            // ── Show Dashboard on launch ─────────────────────────────────────
            let _ = app_handle.emit("show-dashboard", ());

            // Position window for Dashboard on launch
            let win2 = app.get_webview_window("main").unwrap();
            if let Some(icon) = app.default_window_icon() {
                let _ = win2.set_icon(icon.clone());
            }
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
                let w = (1040.0 * scale) as u32;
                let h = (720.0 * scale) as u32;
                let x = (size.width.saturating_sub(w) / 2) as i32;
                let y = (size.height.saturating_sub(h) / 2) as i32;
                let _ = win2.set_size(PhysicalSize::new(w, h));
                let _ = win2.set_position(PhysicalPosition::new(x, y));
            }

            Ok(())
        })
        .on_window_event(|window, event| {
            if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                let app = window.app_handle();
                if let Some(st) = app.try_state::<AppState>() {
                    if st.close_to_tray.load(Ordering::Relaxed)
                        && !st.quitting.load(Ordering::Relaxed)
                    {
                        api.prevent_close();
                        let _ = app.emit("collapse-to-island", ());
                    }
                }
            }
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
            rename_session,
            get_today_usage,
            get_phone_usage,
            get_local_sync_info,
            clear_phone_usage,
            get_usage_dates,
            get_usage_for_date,
            get_weekly_trend,
            get_extension_status,
            set_app_productive,
            get_neutral_items,
            add_neutral_item,
            remove_neutral_item,
            dismiss_upcoming_item,
            restore_upcoming_item,
            get_ignored_upcoming_items,
            ignore_screentime_app,
            restore_screentime_app,
            get_ignored_screentime_apps,
            get_distracting_items,
            add_distracting_item,
            remove_distracting_item,
            close_distracting_target,
            snooze_distracting_target,
            get_google_status,
            save_google_config,
            connect_google,
            disconnect_google,
            get_upcoming_items,
            add_local_task,
            get_daily_todos,
            add_daily_todo,
            toggle_daily_todo,
            delete_daily_todo,
            save_upcoming_order,
            get_autostart,
            set_autostart,
            get_close_to_tray,
            set_close_to_tray,
            get_onboarding_completed,
            set_onboarding_completed,
            get_telemetry_enabled,
            set_telemetry_enabled,
            track_telemetry_event,
            open_external_url,
            get_hide_island_gaming,
            set_hide_island_gaming,
            get_sound_reminders,
            set_sound_reminders,
            resize_window_dashboard,
            resize_window_intent,
            resize_window_pill,
            save_pill_position,
            set_pill_region_expanded,
            set_pill_region_collapsed,
            resize_window_nudge,
            resize_window_blocker,
        ])
        .build(tauri::generate_context!())
        .expect("error while building tauri application")
        .run(|app_handle, event| {
            if let tauri::RunEvent::Exit = event {
                if let Some(st) = app_handle.try_state::<AppState>() {
                    let deltas = st.engine_state.lock().unwrap().drain_usage_deltas();
                    write_usage_deltas(&st.db, &st.device_id, &deltas);
                    let sid = st.current_session_id.lock().unwrap().take();
                    if let Some(id) = sid {
                        let elapsed = st.engine_state.lock().unwrap().elapsed_seconds as i64;
                        let _ = close_session(&st.db, id, elapsed);
                    }
                }
            }
        });
}
