// state_machine.rs — Core focus state machine, timer tick, and category rules
use crate::browser_listener::{BrowserActivity, BrowserMessage};
use crate::db::AppUsageDelta;
use crate::win32_watcher::WindowEvent;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use tauri::Emitter;
use tokio::sync::mpsc;
use tokio::time::{interval, Duration};

// ── Types ────────────────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(tag = "kind")]
pub enum SessionState {
    Unassigned,
    Active {
        intent_category: String,
        task_label: String,
        target_minutes: u32,
        elapsed_seconds: u64,
        #[serde(default)]
        is_paused: bool,
    },
    Distracted {
        grace_remaining_seconds: u32,
        offending_app: String,
    },
    AFK,
}

/// A single logged focus event (sent to the batched DB writer).
#[derive(Debug, Clone)]
pub struct FocusEvent {
    pub session_id: Option<i64>,
    pub exe_name: String,
    pub window_title: String,
    pub state_label: String,
    pub timestamp: String,
}

/// Command sent from Tauri commands into the state machine.
#[derive(Debug)]
pub enum EngineCommand {
    StartSession {
        category: String,
        label: String,
        target_minutes: u32,
        session_id: i64,
    },
    StopSession,
    DismissNudge,
    SwitchToChilling,
    SwitchCategory(String),
    TogglePause,
    ExtendTarget(u32),
    SnoozeMinutes(u32),
    FlushUsage,
}

// ── Category rules ────────────────────────────────────────────────────────────

#[derive(Debug, Clone)]
pub struct CategoryRule {
    pub name: String,
    pub allowed_exes: Option<HashSet<String>>, // None = everything allowed
    pub grace_seconds: u32,
    pub gaming_pings: bool,
}

fn category_rules() -> Vec<CategoryRule> {
    fn exes(list: &[&str]) -> Option<HashSet<String>> {
        Some(list.iter().map(|s| s.to_lowercase()).collect())
    }

    vec![
        CategoryRule {
            name: "Building".into(),
            allowed_exes: exes(&[
                "code.exe",
                "windowsterminal.exe",
                "zen.exe",
                "firefox.exe",
                "chrome.exe",
                "clion64.exe",
            ]),
            grace_seconds: 45,
            gaming_pings: false,
        },
        CategoryRule {
            name: "Learning".into(),
            allowed_exes: exes(&[
                "zen.exe",
                "firefox.exe",
                "chrome.exe",
                "obsidian.exe",
                "sumatrapdf.exe",
            ]),
            grace_seconds: 45,
            gaming_pings: false,
        },
        CategoryRule {
            name: "Gaming".into(),
            allowed_exes: None, // everything
            grace_seconds: 0,
            gaming_pings: true,
        },
        CategoryRule {
            name: "Chilling".into(),
            allowed_exes: None, // everything
            grace_seconds: 0,
            gaming_pings: false,
        },
    ]
}

fn find_rule(category: &str) -> Option<CategoryRule> {
    category_rules()
        .into_iter()
        .find(|r| r.name.eq_ignore_ascii_case(category))
}

fn is_exe_allowed(rule: &CategoryRule, exe: &str) -> bool {
    match &rule.allowed_exes {
        None => true,
        Some(set) => set.contains(&exe.to_lowercase()),
    }
}

fn is_browser_exe(exe: &str) -> bool {
    matches!(
        exe.to_lowercase().as_str(),
        "chrome.exe"
            | "firefox.exe"
            | "zen.exe"
            | "zen-bin.exe"
            | "zen-browser.exe"
            | "msedge.exe"
            | "brave.exe"
            | "opera.exe"
            | "vivaldi.exe"
            | "arc.exe"
            | "waterfox.exe"
            | "librewolf.exe"
    )
}

// ── Shared mutable engine state ───────────────────────────────────────────────

#[derive(Debug)]
pub struct EngineInner {
    pub state: SessionState,
    pub session_id: Option<i64>,
    pub category: String,
    pub label: String,
    pub target_minutes: u32,
    pub elapsed_seconds: u64,
    pub is_paused: bool,
    pub grace_countdown: Option<u32>,  // seconds left in grace buffer
    pub offending_app: Option<String>,
    pub snooze_seconds: u32,           // seconds left in a snooze
    pub gaming_ping_seconds: u32,      // counter for 45-min gaming pings
    pub current_exe: String,           // currently focused executable name
    pub current_domain: Option<String>, // active website domain from browser extension
    pub domain_updated_at: Option<Instant>,
    pub is_user_afk: bool,             // whether user is currently AFK
    pub pending_usage: HashMap<(String, String), i64>,
    pub usage_tick_counter: u32,
}

impl EngineInner {
    fn new() -> Self {
        Self {
            state: SessionState::Unassigned,
            session_id: None,
            category: "Building".into(),
            label: String::new(),
            target_minutes: 25,
            elapsed_seconds: 0,
            is_paused: false,
            grace_countdown: None,
            offending_app: None,
            snooze_seconds: 0,
            gaming_ping_seconds: 0,
            current_exe: String::new(),
            current_domain: None,
            domain_updated_at: None,
            is_user_afk: false,
            pending_usage: HashMap::new(),
            usage_tick_counter: 0,
        }
    }

    fn drain_usage_deltas(&mut self) -> Vec<AppUsageDelta> {
        self.pending_usage
            .drain()
            .map(|((exe_name, intent_category), seconds)| AppUsageDelta {
                exe_name,
                intent_category,
                seconds,
                usage_date: None,
            })
            .collect()
    }
}

pub type SharedState = Arc<Mutex<EngineInner>>;

// ── Engine ────────────────────────────────────────────────────────────────────

/// Spawn the main state-machine engine. Returns a shared state handle plus
/// a channel to send frontend events.
pub fn spawn_engine(
    mut win_rx: mpsc::Receiver<WindowEvent>,
    mut browser_rx: mpsc::Receiver<BrowserMessage>,
    mut cmd_rx: mpsc::Receiver<EngineCommand>,
    event_tx: mpsc::Sender<FocusEvent>,
    usage_tx: mpsc::Sender<Vec<AppUsageDelta>>,
    tauri_app: tauri::AppHandle,
) -> SharedState {
    let inner = Arc::new(Mutex::new(EngineInner::new()));
    let inner_clone = inner.clone();

    tauri::async_runtime::spawn(async move {
        let mut tick = interval(Duration::from_secs(1));

        loop {
            tokio::select! {
                // ─ 1-second timer tick ─
                _ = tick.tick() => {
                    handle_tick(&inner_clone, &event_tx, &usage_tx, &tauri_app).await;
                }

                // ─ Window-change events from Win32 watcher ─
                Some(ev) = win_rx.recv() => {
                    handle_window_event(&inner_clone, ev, &event_tx, &tauri_app).await;
                }

                // ─ Browser website activity from extension ─
                Some(msg) = browser_rx.recv() => {
                    match msg {
                        BrowserMessage::Live(activity) => {
                            handle_browser_activity(&inner_clone, activity, &event_tx).await;
                        }
                        BrowserMessage::OfflineBatch(items) => {
                            let deltas: Vec<AppUsageDelta> = items
                                .into_iter()
                                .filter(|i| !i.domain.trim().is_empty() && i.seconds > 0)
                                .map(|i| AppUsageDelta {
                                    exe_name: i.domain.trim().to_lowercase().trim_start_matches("www.").to_string(),
                                    intent_category: "Unassigned".to_string(),
                                    seconds: i.seconds,
                                    usage_date: Some(i.date),
                                })
                                .collect();
                            if !deltas.is_empty() {
                                let _ = usage_tx.send(deltas).await;
                            }
                        }
                    }
                }

                // ─ Commands from Tauri frontend ─
                Some(cmd) = cmd_rx.recv() => {
                    handle_command(&inner_clone, cmd, &event_tx, &usage_tx, &tauri_app).await;
                }
            }
        }
    });

    inner
}

// ── Tick handler ──────────────────────────────────────────────────────────────

async fn handle_tick(
    inner: &SharedState,
    event_tx: &mpsc::Sender<FocusEvent>,
    usage_tx: &mpsc::Sender<Vec<AppUsageDelta>>,
    app: &tauri::AppHandle,
) {
    let (emit_state, emit_distraction, emit_gaming_ping, usage_batch) = {
        let mut s = inner.lock().unwrap();

        // Advance snooze
        if s.snooze_seconds > 0 {
            s.snooze_seconds = s.snooze_seconds.saturating_sub(1);
        }

        // Track per-app time spent locally all the time whenever user is not AFK
        if !s.is_user_afk && !s.current_exe.is_empty() {
            let bucket = if s.is_paused {
                Some("Unassigned".to_string())
            } else {
                match &s.state {
                    SessionState::Active { intent_category, .. } => Some(intent_category.clone()),
                    SessionState::Distracted { .. } => Some("Distracted".to_string()),
                    SessionState::Unassigned => Some("Unassigned".to_string()),
                    SessionState::AFK => None,
                }
            };
            if let Some(cat) = bucket {
                let tracked_key = if is_browser_exe(&s.current_exe) {
                    let fresh = s
                        .domain_updated_at
                        .map_or(false, |t| t.elapsed().as_secs() < 300);
                    if fresh {
                        s.current_domain
                            .clone()
                            .unwrap_or_else(|| s.current_exe.clone())
                    } else {
                        s.current_exe.clone()
                    }
                } else {
                    s.current_exe.clone()
                };
                *s.pending_usage.entry((tracked_key, cat)).or_insert(0) += 1;
            }
        }

        s.usage_tick_counter += 1;
        let usage_batch = if s.usage_tick_counter >= 15 && !s.pending_usage.is_empty() {
            s.usage_tick_counter = 0;
            s.drain_usage_deltas()
        } else {
            Vec::new()
        };

        match &s.state.clone() {
            SessionState::Active { intent_category, .. } => {
                if !s.is_paused {
                    s.elapsed_seconds += 1;
                }

                // Grace buffer countdown
                let distraction_fired = if !s.is_paused {
                    if let Some(ref mut grace) = s.grace_countdown {
                        *grace = grace.saturating_sub(1);
                        if *grace == 0 {
                            s.grace_countdown = None;
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                };

                // 45-min gaming ping
                let gaming_ping = if !s.is_paused && find_rule(intent_category).map_or(false, |r| r.gaming_pings) {
                    s.gaming_ping_seconds += 1;
                    if s.gaming_ping_seconds >= 45 * 60 {
                        s.gaming_ping_seconds = 0;
                        true
                    } else {
                        false
                    }
                } else {
                    false
                };

                // Update elapsed in state — read the value first to avoid borrow conflict
                let new_elapsed = s.elapsed_seconds;
                let paused = s.is_paused;
                if let SessionState::Active { ref mut elapsed_seconds, ref mut is_paused, .. } = s.state {
                    *elapsed_seconds = new_elapsed;
                    *is_paused = paused;
                }

                (true, distraction_fired, gaming_ping, usage_batch)
            }
            _ => (false, false, false, usage_batch),
        }
    };

    if !usage_batch.is_empty() {
        let _ = usage_tx.send(usage_batch).await;
    }

    if emit_state {
        emit_state_update(inner, app);
    }
    if emit_distraction {
        let offending = {
            inner.lock().unwrap().offending_app.clone().unwrap_or_default()
        };
        // Transition to Distracted state
        {
            let mut s = inner.lock().unwrap();
            s.state = SessionState::Distracted {
                grace_remaining_seconds: 0,
                offending_app: offending.clone(),
            };
        }
        let _ = app.emit(
            "distraction-alert",
            serde_json::json!({ "offending_app": offending }),
        );
        emit_state_update(inner, app);
        log_event(
            inner,
            event_tx,
            &offending,
            "Distraction",
            "Distracted",
        )
        .await;
    }
    if emit_gaming_ping {
        let _ = app.emit("gaming-time-ping", serde_json::json!({ "minutes": 45 }));
    }
}

// ── Window-event handler ──────────────────────────────────────────────────────

async fn handle_window_event(
    inner: &SharedState,
    ev: WindowEvent,
    event_tx: &mpsc::Sender<FocusEvent>,
    app: &tauri::AppHandle,
) {
    // Check idle / AFK
    if ev.is_afk {
        let was_active = {
            let mut s = inner.lock().unwrap();
            s.is_user_afk = true;
            matches!(s.state, SessionState::Active { .. })
        };
        if was_active {
            {
                inner.lock().unwrap().state = SessionState::AFK;
            }
            let _ = app.emit("session-afk", ());
            emit_state_update(inner, app);
        }
        return;
    }

    // Track latest active foreground executable & clear AFK flag
    {
        let mut s = inner.lock().unwrap();
        s.is_user_afk = false;
        if !ev.exe_name.trim().is_empty() {
            s.current_exe = ev.exe_name.clone();
        }
    }

    // AFK recovery
    let was_afk = {
        matches!(inner.lock().unwrap().state, SessionState::AFK)
    };
    if was_afk {
        // Restore Active state (keep elapsed) and show nudge
        {
            let mut s = inner.lock().unwrap();
            let cat = s.category.clone();
            let lbl = s.label.clone();
            let tgt = s.target_minutes;
            let elapsed = s.elapsed_seconds;
            let paused = s.is_paused;
            s.state = SessionState::Active {
                intent_category: cat,
                task_label: lbl,
                target_minutes: tgt,
                elapsed_seconds: elapsed,
                is_paused: paused,
            };
        }
        let _ = app.emit("afk-resumed", ());
        emit_state_update(inner, app);
        return;
    }

    // Grace buffer logic (only in Active state with restricted category)
    let action = {
        let s = inner.lock().unwrap();
        if let SessionState::Active { ref intent_category, .. } = s.state {
            if let Some(rule) = find_rule(intent_category) {
                if s.snooze_seconds == 0 && !is_exe_allowed(&rule, &ev.exe_name) {
                    // Unapproved app — start or continue grace countdown
                    if s.grace_countdown.is_none() {
                        Some(("start_grace", rule.grace_seconds, ev.exe_name.clone()))
                    } else {
                        None // already counting
                    }
                } else {
                    // Approved or snoozed — reset grace
                    if s.grace_countdown.is_some() {
                        Some(("reset_grace", 0, String::new()))
                    } else {
                        None
                    }
                }
            } else {
                None
            }
        } else {
            None
        }
    };

    match action {
        Some(("start_grace", grace_secs, exe)) => {
            let mut s = inner.lock().unwrap();
            s.grace_countdown = Some(grace_secs);
            s.offending_app = Some(exe);
        }
        Some(("reset_grace", _, _)) => {
            let mut s = inner.lock().unwrap();
            s.grace_countdown = None;
            s.offending_app = None;
        }
        _ => {}
    }

    // Log the event
    log_event(inner, event_tx, &ev.exe_name, &ev.window_title, "Active").await;
}

// ── Browser extension activity handler ────────────────────────────────────────

async fn handle_browser_activity(
    inner: &SharedState,
    activity: BrowserActivity,
    event_tx: &mpsc::Sender<FocusEvent>,
) {
    let cleaned = activity
        .domain
        .trim()
        .to_lowercase()
        .strip_prefix("www.")
        .map(|s| s.to_string())
        .unwrap_or_else(|| activity.domain.trim().to_lowercase());

    let should_log = {
        let mut s = inner.lock().unwrap();
        if activity.is_active == Some(false) || cleaned.is_empty() {
            s.current_domain = None;
            s.domain_updated_at = None;
            false
        } else {
            let changed = s.current_domain.as_deref() != Some(cleaned.as_str());
            s.current_domain = Some(cleaned.clone());
            s.domain_updated_at = Some(Instant::now());
            changed
        }
    };

    if should_log {
        log_event(inner, event_tx, &cleaned, &activity.title, "Browser").await;
    }
}

// ── Command handler ───────────────────────────────────────────────────────────

async fn handle_command(
    inner: &SharedState,
    cmd: EngineCommand,
    event_tx: &mpsc::Sender<FocusEvent>,
    usage_tx: &mpsc::Sender<Vec<AppUsageDelta>>,
    app: &tauri::AppHandle,
) {
    match cmd {
        EngineCommand::StartSession {
            category,
            label,
            target_minutes,
            session_id,
        } => {
            {
                let mut s = inner.lock().unwrap();
                s.category = category.clone();
                s.label = label.clone();
                s.target_minutes = target_minutes;
                s.state = SessionState::Active {
                    intent_category: category.clone(),
                    task_label: label.clone(),
                    target_minutes,
                    elapsed_seconds: 0,
                    is_paused: false,
                };
                s.session_id = Some(session_id);
                s.elapsed_seconds = 0;
                s.is_paused = false;
                s.grace_countdown = None;
                s.offending_app = None;
                s.snooze_seconds = 0;
                s.gaming_ping_seconds = 0;
            }
            emit_state_update(inner, app);
            log_event(inner, event_tx, "", &label, "SessionStart").await;
        }

        EngineCommand::StopSession => {
            {
                let mut s = inner.lock().unwrap();
                s.state = SessionState::Unassigned;
                s.session_id = None;
                s.elapsed_seconds = 0;
                s.is_paused = false;
            }
            emit_state_update(inner, app);
        }

        EngineCommand::DismissNudge => {
            {
                let mut s = inner.lock().unwrap();
                let cat = s.category.clone();
                let lbl = s.label.clone();
                let tgt = s.target_minutes;
                let elapsed = s.elapsed_seconds;
                let paused = s.is_paused;
                s.grace_countdown = None;
                s.offending_app = None;
                s.snooze_seconds = 15; // 15s grace buffer to switch back to task window
                s.state = SessionState::Active {
                    intent_category: cat,
                    task_label: lbl,
                    target_minutes: tgt,
                    elapsed_seconds: elapsed,
                    is_paused: paused,
                };
            }
            emit_state_update(inner, app);
        }

        EngineCommand::SwitchToChilling => {
            {
                let mut s = inner.lock().unwrap();
                s.category = "Chilling".into();
                let elapsed = s.elapsed_seconds;
                let paused = s.is_paused;
                s.state = SessionState::Active {
                    intent_category: "Chilling".into(),
                    task_label: String::new(),
                    target_minutes: 0,
                    elapsed_seconds: elapsed,
                    is_paused: paused,
                };
                s.grace_countdown = None;
                s.offending_app = None;
            }
            emit_state_update(inner, app);
        }

        EngineCommand::SwitchCategory(category) => {
            {
                let mut s = inner.lock().unwrap();
                s.category = category.clone();
                let elapsed = s.elapsed_seconds;
                let paused = s.is_paused;
                let (old_label, old_target) = match &s.state {
                    SessionState::Active { task_label, target_minutes, .. } => {
                        (task_label.clone(), *target_minutes)
                    }
                    _ => (s.label.clone(), s.target_minutes),
                };
                s.state = SessionState::Active {
                    intent_category: category,
                    task_label: old_label,
                    target_minutes: old_target,
                    elapsed_seconds: elapsed,
                    is_paused: paused,
                };
                s.grace_countdown = None;
                s.offending_app = None;
            }
            emit_state_update(inner, app);
        }

        EngineCommand::TogglePause => {
            {
                let mut s = inner.lock().unwrap();
                s.is_paused = !s.is_paused;
                s.grace_countdown = None;
                let paused = s.is_paused;
                if let SessionState::Active { ref mut is_paused, .. } = s.state {
                    *is_paused = paused;
                }
            }
            emit_state_update(inner, app);
        }

        EngineCommand::ExtendTarget(minutes) => {
            {
                let mut s = inner.lock().unwrap();
                if let SessionState::Active { ref mut target_minutes, .. } = s.state {
                    *target_minutes = target_minutes.saturating_add(minutes);
                }
            }
            emit_state_update(inner, app);
        }

        EngineCommand::SnoozeMinutes(minutes) => {
            {
                let mut s = inner.lock().unwrap();
                s.snooze_seconds = minutes * 60;
                s.grace_countdown = None;
                // Keep current Active state (or restore if Distracted)
                if let SessionState::Distracted { .. } = s.state.clone() {
                    let elapsed = s.elapsed_seconds;
                    let paused = s.is_paused;
                    s.state = SessionState::Active {
                        intent_category: "Building".into(), // best-effort
                        task_label: String::new(),
                        target_minutes: 0,
                        elapsed_seconds: elapsed,
                        is_paused: paused,
                    };
                }
            }
            emit_state_update(inner, app);
        }

        EngineCommand::FlushUsage => {
            let batch = inner.lock().unwrap().drain_usage_deltas();
            if !batch.is_empty() {
                let _ = usage_tx.send(batch).await;
            }
        }
    }
}

// ── Helpers ───────────────────────────────────────────────────────────────────

fn emit_state_update(inner: &SharedState, app: &tauri::AppHandle) {
    let state = inner.lock().unwrap().state.clone();
    let _ = app.emit("session-state-update", &state);
}

async fn log_event(
    inner: &SharedState,
    event_tx: &mpsc::Sender<FocusEvent>,
    exe: &str,
    title: &str,
    state_label: &str,
) {
    let session_id = inner.lock().unwrap().session_id;
    let ev = FocusEvent {
        session_id,
        exe_name: exe.to_string(),
        window_title: title.to_string(),
        state_label: state_label.to_string(),
        timestamp: chrono::Utc::now().to_rfc3339(),
    };
    let _ = event_tx.send(ev).await;
}
