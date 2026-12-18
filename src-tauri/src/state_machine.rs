// state_machine.rs — Core focus state machine, timer tick, and category rules
use crate::browser_listener::{BrowserActivity, BrowserMessage};
use crate::db::{
    checkpoint_session, close_session, upsert_website_metadata, write_usage_deltas, AppUsageDelta,
    DbHandle, UsageWriteBatch,
};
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
    FlushUsage(Option<tokio::sync::oneshot::Sender<()>>),
    SnoozeBlocker(String),
    ClearBlocker(String),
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
    // Neutral-by-default: focus categories no longer restrict you to a short
    // executable allow-list. Figma, Notion, Slack, Word, Zoom, Excel, … are all
    // valid work tools, so they must not trigger a distraction nudge just
    // because they are not on a hard-coded list.
    //
    // Prompts now come only from the user-editable `distracting_set` (seeded
    // with obvious leisure defaults in db.rs) and are overridden by
    // `exempt_set`. `allowed_exes: None` keeps the legacy grace-nudge code path
    // available for a future opt-in "strict mode", but no category enables it.
    vec![
        CategoryRule {
            name: "Building".into(),
            allowed_exes: None,
            grace_seconds: 45,
            gaming_pings: false,
        },
        CategoryRule {
            name: "Learning".into(),
            allowed_exes: None,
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
            | "chromium.exe"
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
            | "floorp.exe"
            | "thorium.exe"
            | "helium.exe"
            | "palemoon.exe"
            | "seamonkey.exe"
            | "sidekick.exe"
            | "whale.exe"
    )
}

fn matches_distracting(set: &HashSet<String>, target: &str) -> bool {
    if set.contains(target) {
        return true;
    }
    if !target.ends_with(".exe") {
        return set
            .iter()
            .any(|d| !d.ends_with(".exe") && target.ends_with(&format!(".{d}")));
    }
    false
}

fn is_target_snoozed(snoozed: &HashMap<String, Instant>, target: &str, now: Instant) -> bool {
    if snoozed.get(target).map_or(false, |until| now < *until) {
        return true;
    }
    if !target.ends_with(".exe") {
        return snoozed.iter().any(|(d, until)| {
            now < *until && !d.ends_with(".exe") && target.ends_with(&format!(".{d}"))
        });
    }
    false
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
    pub current_hwnd: isize,           // currently focused window handle
    pub current_pid: u32,              // currently focused process id
    pub offending_hwnd: isize,         // hwnd of app that triggered blocker
    pub offending_pid: u32,            // pid of app that triggered blocker
    pub current_domain: Option<String>, // active website domain from browser extension
    pub domain_updated_at: Option<Instant>,
    pub last_browser_ping: Option<Instant>,
    pub is_user_afk: bool,             // whether user is currently AFK
    pub pending_usage: HashMap<(String, String), i64>,
    pub usage_tick_counter: u32,
    pub distracting_set: Arc<Mutex<HashSet<String>>>,
    pub exempt_set: Arc<Mutex<HashSet<String>>>,
    pub blocker_candidate: Option<(String, Instant)>,
    pub blocker_snoozed_until: HashMap<String, Instant>,
    pub active_blocker_target: Option<String>,
    pub blocker_paused_target: Option<String>,
    pub target_ping_sent: bool,
    pub nudged_apps: HashSet<String>,
    pub last_logged_window: Option<(isize, String, String)>,
}

impl EngineInner {
    fn new(
        distracting_set: Arc<Mutex<HashSet<String>>>,
        exempt_set: Arc<Mutex<HashSet<String>>>,
    ) -> Self {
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
            current_hwnd: 0,
            current_pid: 0,
            offending_hwnd: 0,
            offending_pid: 0,
            current_domain: None,
            domain_updated_at: None,
            last_browser_ping: None,
            is_user_afk: false,
            pending_usage: HashMap::new(),
            usage_tick_counter: 0,
            distracting_set,
            exempt_set,
            blocker_candidate: None,
            blocker_snoozed_until: HashMap::new(),
            active_blocker_target: None,
            blocker_paused_target: None,
            target_ping_sent: false,
            nudged_apps: HashSet::new(),
            last_logged_window: None,
        }
    }

    pub fn drain_usage_deltas(&mut self) -> Vec<AppUsageDelta> {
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
    usage_tx: mpsc::Sender<UsageWriteBatch>,
    distracting_set: Arc<Mutex<HashSet<String>>>,
    exempt_set: Arc<Mutex<HashSet<String>>>,
    db: DbHandle,
    device_id: String,
    tauri_app: tauri::AppHandle,
) -> SharedState {
    let inner = Arc::new(Mutex::new(EngineInner::new(distracting_set, exempt_set)));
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
                    handle_window_event(&inner_clone, ev, &event_tx, &db, &device_id, &tauri_app).await;
                }

                // ─ Browser website activity from extension ─
                Some(msg) = browser_rx.recv() => {
                    match msg {
                        BrowserMessage::Live(activity) => {
                            handle_browser_activity(&inner_clone, activity, &event_tx, &db).await;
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
                                let _ = usage_tx
                                    .send(UsageWriteBatch { deltas, ack: None })
                                    .await;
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
    usage_tx: &mpsc::Sender<UsageWriteBatch>,
    app: &tauri::AppHandle,
) {
    let (emit_state, emit_distraction, emit_gaming_ping, emit_time_up, usage_batch, blocker_prompt) = {
        let mut s = inner.lock().unwrap();

        // Advance snooze
        if s.snooze_seconds > 0 {
            s.snooze_seconds = s.snooze_seconds.saturating_sub(1);
        }

        // Track per-app time spent locally all the time whenever user is not AFK
        let mut active_tracked_key: Option<String> = None;
        let has_fresh_domain = s
            .domain_updated_at
            .map_or(false, |t| t.elapsed().as_secs() < 60)
            && s.current_domain.is_some();
        if !s.is_user_afk && (!s.current_exe.is_empty() || has_fresh_domain) {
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
                let tracked_key = if s.current_exe.is_empty() || is_browser_exe(&s.current_exe) {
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
                if !tracked_key.is_empty() {
                    active_tracked_key = Some(tracked_key.clone());
                    *s.pending_usage.entry((tracked_key, cat)).or_insert(0) += 1;
                }
            }
        }

        // Distracting app/website prompts are session-scoped: they only run
        // while a Building/Learning session is active. Popping a blocker card
        // while the user is simply browsing with no session is punitive and
        // was one of the main "this app is nagging me" complaints.
        let allow_blocker = !s.is_user_afk
            && match &s.state {
                SessionState::Active { intent_category, .. } => {
                    !matches!(intent_category.as_str(), "Gaming" | "Chilling")
                }
                _ => false,
            };

        let mut blocker_prompt: Option<(String, bool)> = None;
        if let Some(ref paused_target) = s.blocker_paused_target {
            let still_in_target = active_tracked_key.as_deref().map_or(false, |k| {
                let kl = k.to_lowercase();
                kl == *paused_target
                    || (!paused_target.ends_with(".exe")
                        && kl.ends_with(&format!(".{paused_target}")))
            });
            if !still_in_target && !s.is_user_afk {
                s.blocker_paused_target = None;
                s.is_paused = false;
            }
        }
        if allow_blocker {
            if let Some(key) = active_tracked_key {
                let lower = key.to_lowercase();
                let is_exempt = s.exempt_set.lock().unwrap().contains(&lower);
                let is_distracting = !is_exempt && {
                    let set = s.distracting_set.lock().unwrap();
                    matches_distracting(&set, &lower)
                };
                let now = Instant::now();
                s.blocker_snoozed_until.retain(|_, until| now < *until);
                let is_snoozed = is_target_snoozed(&s.blocker_snoozed_until, &lower, now);

                if is_distracting && !is_snoozed && s.active_blocker_target.as_deref() != Some(&lower) {
                    match &s.blocker_candidate {
                        Some((cand, started)) if cand == &lower => {
                            if started.elapsed().as_secs() >= 3 {
                                s.blocker_candidate = None;
                                s.active_blocker_target = Some(lower.clone());
                                s.offending_hwnd = s.current_hwnd;
                                s.offending_pid = s.current_pid;
                                let is_web = !lower.ends_with(".exe");
                                blocker_prompt = Some((lower, is_web));
                            }
                        }
                        _ => {
                            s.blocker_candidate = Some((lower, Instant::now()));
                        }
                    }
                } else if !is_distracting || is_snoozed {
                    s.blocker_candidate = None;
                    s.active_blocker_target = None;
                }
            }
        } else {
            s.blocker_candidate = None;
            s.active_blocker_target = None;
        }

        s.usage_tick_counter += 1;
        let usage_batch = if s.usage_tick_counter >= 15 && !s.pending_usage.is_empty() {
            s.usage_tick_counter = 0;
            s.drain_usage_deltas()
        } else {
            Vec::new()
        };

        match &s.state.clone() {
            SessionState::Active { intent_category, target_minutes, .. } => {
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

                // Subtle target-time-done reminder for Gaming / Chilling
                let time_up = if !s.is_paused
                    && matches!(intent_category.as_str(), "Gaming" | "Chilling")
                    && *target_minutes > 0
                    && !s.target_ping_sent
                    && s.elapsed_seconds >= (*target_minutes as u64) * 60
                {
                    s.target_ping_sent = true;
                    Some((intent_category.clone(), *target_minutes))
                } else {
                    None
                };

                // Update elapsed in state — read the value first to avoid borrow conflict
                let new_elapsed = s.elapsed_seconds;
                let paused = s.is_paused;
                if let SessionState::Active { ref mut elapsed_seconds, ref mut is_paused, .. } = s.state {
                    *elapsed_seconds = new_elapsed;
                    *is_paused = paused;
                }

                (true, distraction_fired, gaming_ping, time_up, usage_batch, blocker_prompt)
            }
            _ => (false, false, false, None, usage_batch, blocker_prompt),
        }
    };

    if !usage_batch.is_empty() {
        let _ = usage_tx
            .send(UsageWriteBatch {
                deltas: usage_batch,
                ack: None,
            })
            .await;
    }

    if let Some((target, is_website)) = blocker_prompt {
        use tauri::Manager;
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.set_always_on_top(true);
            let _ = w.unminimize();
            let _ = w.show();
        }
        let _ = app.emit(
            "blocker-prompt",
            serde_json::json!({ "target": target, "is_website": is_website }),
        );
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
            if !offending.is_empty() {
                s.nudged_apps.insert(offending.to_lowercase());
            }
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
    if let Some((cat, mins)) = emit_time_up {
        let _ = app.emit(
            "session-time-up",
            serde_json::json!({ "category": cat, "minutes": mins }),
        );
    }
}

// ── Window-event handler ──────────────────────────────────────────────────────

async fn handle_window_event(
    inner: &SharedState,
    ev: WindowEvent,
    event_tx: &mpsc::Sender<FocusEvent>,
    db: &DbHandle,
    device_id: &str,
    app: &tauri::AppHandle,
) {
    // Handle global Ctrl+Shift+Space hotkey
    if ev.exe_name == "__GLOBAL_HOTKEY__" {
        use tauri::Manager;
        if let Some(w) = app.get_webview_window("main") {
            let _ = w.show();
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
        let _ = app.emit("show-intent-picker", ());
        return;
    }

    // Handle Windows shutdown / logoff: flush usage and close active session immediately
    if ev.exe_name == "__SYSTEM_SHUTDOWN__" {
        let (sid, elapsed, deltas) = {
            let mut s = inner.lock().unwrap();
            let sid = s.session_id.take();
            let elapsed = s.elapsed_seconds as i64;
            let deltas = s.drain_usage_deltas();
            s.state = SessionState::Unassigned;
            s.is_paused = false;
            s.last_logged_window = None;
            (sid, elapsed, deltas)
        };
        write_usage_deltas(db, device_id, &deltas);
        if let Some(id) = sid {
            let _ = close_session(db, id, elapsed);
        }
        return;
    }

    // Handle Windows sleep / suspend: pause session, checkpoint elapsed, and flush usage
    if ev.exe_name == "__SYSTEM_SUSPEND__" {
        let (was_active, sid, elapsed, deltas) = {
            let mut s = inner.lock().unwrap();
            s.is_user_afk = true;
            s.last_logged_window = None;
            let was_active = matches!(s.state, SessionState::Active { .. });
            if was_active {
                s.is_paused = true;
                s.state = SessionState::AFK;
            }
            let sid = s.session_id;
            let elapsed = s.elapsed_seconds as i64;
            let deltas = s.drain_usage_deltas();
            (was_active, sid, elapsed, deltas)
        };
        write_usage_deltas(db, device_id, &deltas);
        if let Some(id) = sid {
            let _ = checkpoint_session(db, id, elapsed);
        }
        if was_active {
            let _ = app.emit("session-afk", ());
            emit_state_update(inner, app);
        }
        return;
    }

    // Check idle / AFK — pause active session while AFK
    if ev.is_afk {
        let was_active = {
            let mut s = inner.lock().unwrap();
            s.is_user_afk = true;
            s.last_logged_window = None;
            let active = matches!(s.state, SessionState::Active { .. });
            if active {
                s.is_paused = true;
            }
            active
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

    // Track latest active foreground executable & clear AFK flag (ignore OneDay's own window)
    {
        let mut s = inner.lock().unwrap();
        s.is_user_afk = false;
        if ev.process_id != std::process::id() && !ev.exe_name.trim().is_empty() {
            s.current_exe = ev.exe_name.clone();
            s.current_hwnd = ev.hwnd;
            s.current_pid = ev.process_id;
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
                if s.snooze_seconds == 0
                    && !is_exe_allowed(&rule, &ev.exe_name)
                    && !s.nudged_apps.contains(&ev.exe_name.to_lowercase())
                {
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

    // Deduplicate periodic WM_TIMER foreground refreshes so focus_events only records actual changes
    let should_log_window = if ev.exe_name.trim().is_empty() {
        false
    } else {
        let mut s = inner.lock().unwrap();
        let next_key = (ev.hwnd, ev.exe_name.clone(), ev.window_title.clone());
        if s.last_logged_window.as_ref() == Some(&next_key) {
            false
        } else {
            s.last_logged_window = Some(next_key);
            true
        }
    };
    if should_log_window {
        log_event(inner, event_tx, &ev.exe_name, &ev.window_title, "Active").await;
    }
}

// ── Browser extension activity handler ────────────────────────────────────────

async fn handle_browser_activity(
    inner: &SharedState,
    activity: BrowserActivity,
    event_tx: &mpsc::Sender<FocusEvent>,
    db: &DbHandle,
) {
    let cleaned = activity
        .domain
        .trim()
        .to_lowercase()
        .strip_prefix("www.")
        .map(|s| s.to_string())
        .unwrap_or_else(|| activity.domain.trim().to_lowercase());

    if !cleaned.is_empty() && activity.is_active != Some(false) {
        upsert_website_metadata(db, &cleaned, &activity.title, &activity.favicon_url);
    }

    let should_log = {
        let mut s = inner.lock().unwrap();
        s.last_browser_ping = Some(Instant::now());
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
    usage_tx: &mpsc::Sender<UsageWriteBatch>,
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
                s.blocker_paused_target = None;
                s.blocker_candidate = None;
                s.active_blocker_target = None;
                s.grace_countdown = None;
                s.offending_app = None;
                s.snooze_seconds = 0;
                s.gaming_ping_seconds = 0;
                s.target_ping_sent = false;
                s.nudged_apps.clear();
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
                s.blocker_paused_target = None;
                s.target_ping_sent = false;
                s.nudged_apps.clear();
            }
            emit_state_update(inner, app);
        }

        EngineCommand::DismissNudge => {
            {
                let mut s = inner.lock().unwrap();
                let dismissed_app = match &s.state {
                    SessionState::Distracted { offending_app, .. } if !offending_app.is_empty() => {
                        Some(offending_app.to_lowercase())
                    }
                    _ => s.offending_app.as_ref().map(|a| a.to_lowercase()),
                };
                if let Some(app_name) = dismissed_app {
                    s.nudged_apps.insert(app_name);
                }
                let cat = s.category.clone();
                let lbl = s.label.clone();
                let tgt = s.target_minutes;
                let elapsed = s.elapsed_seconds;
                s.is_paused = false;
                s.grace_countdown = None;
                s.offending_app = None;
                s.snooze_seconds = 15; // 15s grace buffer to switch back to task window
                s.state = SessionState::Active {
                    intent_category: cat,
                    task_label: lbl,
                    target_minutes: tgt,
                    elapsed_seconds: elapsed,
                    is_paused: false,
                };
            }
            emit_state_update(inner, app);
        }

        EngineCommand::SwitchToChilling => {
            {
                let mut s = inner.lock().unwrap();
                s.category = "Chilling".into();
                s.is_paused = false;
                s.target_ping_sent = false;
                let elapsed = s.elapsed_seconds;
                s.state = SessionState::Active {
                    intent_category: "Chilling".into(),
                    task_label: String::new(),
                    target_minutes: 0,
                    elapsed_seconds: elapsed,
                    is_paused: false,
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
                s.target_ping_sent = false;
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
                s.blocker_paused_target = None;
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
                s.target_ping_sent = false;
                if let SessionState::Active { ref mut target_minutes, .. } = s.state {
                    *target_minutes = target_minutes.saturating_add(minutes);
                }
            }
            emit_state_update(inner, app);
        }

        EngineCommand::SnoozeMinutes(minutes) => {
            {
                let mut s = inner.lock().unwrap();
                let minutes = minutes.max(1);
                let until = Instant::now() + Duration::from_secs(minutes as u64 * 60);
                s.snooze_seconds = minutes * 60;
                s.grace_countdown = None;
                // Snoozing silences *all* prompt sources for this window, not
                // just the category grace timer. "Remind me later" and "allow
                // for the rest of the session" both route through here.
                if let Some(app) = s.offending_app.as_ref().map(|a| a.to_lowercase()) {
                    s.blocker_snoozed_until.insert(app, until);
                }
                if let Some(target) = s.active_blocker_target.clone() {
                    s.blocker_snoozed_until.insert(target, until);
                }
                s.blocker_candidate = None;
                s.active_blocker_target = None;

                // Restore the real session if we were in the Distracted state
                // (the old code hard-coded Building with a 0m target).
                if let SessionState::Distracted { .. } = s.state.clone() {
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
                    s.offending_app = None;
                }
            }
            emit_state_update(inner, app);
        }

        EngineCommand::FlushUsage(ack) => {
            let batch = inner.lock().unwrap().drain_usage_deltas();
            if let Err(_) = usage_tx
                .send(UsageWriteBatch {
                    deltas: batch,
                    ack,
                })
                .await
            {
                // Receiver closed; ack drops automatically
            }
        }

        EngineCommand::SnoozeBlocker(target) => {
            let mut changed_pause = false;
            {
                let mut s = inner.lock().unwrap();
                let key = target.trim().to_lowercase();
                s.blocker_snoozed_until
                    .insert(key.clone(), Instant::now() + Duration::from_secs(5 * 60));
                s.blocker_candidate = None;
                s.active_blocker_target = None;

                if matches!(s.state, SessionState::Active { .. }) && !s.is_paused {
                    s.is_paused = true;
                    s.blocker_paused_target = Some(key);
                    if let SessionState::Active { ref mut is_paused, .. } = s.state {
                        *is_paused = true;
                    }
                    changed_pause = true;
                }
            }
            if changed_pause {
                emit_state_update(inner, app);
            }
        }

        EngineCommand::ClearBlocker(target) => {
            let mut s = inner.lock().unwrap();
            let key = target.trim().to_lowercase();
            // Short 5s cooldown so the window/tab finishes closing without re-firing
            s.blocker_snoozed_until
                .insert(key, Instant::now() + Duration::from_secs(5));
            s.blocker_candidate = None;
            s.active_blocker_target = None;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn snooze_matches_exact_and_subdomains() {
        let now = Instant::now();
        let mut snoozed = HashMap::new();
        snoozed.insert("youtube.com".to_string(), now + Duration::from_secs(60));
        snoozed.insert("steam.exe".to_string(), now + Duration::from_secs(60));

        assert!(is_target_snoozed(&snoozed, "youtube.com", now));
        assert!(is_target_snoozed(&snoozed, "m.youtube.com", now));
        assert!(!is_target_snoozed(&snoozed, "notyoutube.com", now));
        assert!(is_target_snoozed(&snoozed, "steam.exe", now));
        assert!(!is_target_snoozed(
            &snoozed,
            "youtube.com",
            now + Duration::from_secs(61)
        ));
    }
}
