// db.rs — SQLite persistence layer with WAL mode and batched writes
use crate::state_machine::FocusEvent;
use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio::time::{interval, Duration};

/// A sharable, mutex-guarded SQLite connection.
pub type DbHandle = Arc<Mutex<Connection>>;

/// Open (or create) the SQLite database in the app data directory.
pub fn open_db(app_data_dir: PathBuf) -> Result<DbHandle> {
    std::fs::create_dir_all(&app_data_dir)
        .context("Failed to create app data directory")?;

    let db_path = app_data_dir.join("focus.db");
    let conn = Connection::open(&db_path)
        .with_context(|| format!("Failed to open DB at {:?}", db_path))?;

    // Enable WAL mode for concurrent reads without blocking writes
    conn.execute_batch("PRAGMA journal_mode=WAL; PRAGMA synchronous=NORMAL;")?;

    create_schema(&conn)?;
    Ok(Arc::new(Mutex::new(conn)))
}

/// Create all required tables if they don't already exist.
fn create_schema(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "
        CREATE TABLE IF NOT EXISTS sessions (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            category    TEXT    NOT NULL,
            label       TEXT    NOT NULL DEFAULT '',
            target_secs INTEGER NOT NULL DEFAULT 0,
            actual_secs INTEGER NOT NULL DEFAULT 0,
            started_at  TEXT    NOT NULL,
            ended_at    TEXT
        );

        CREATE TABLE IF NOT EXISTS focus_events (
            id           INTEGER PRIMARY KEY AUTOINCREMENT,
            session_id   INTEGER REFERENCES sessions(id),
            exe_name     TEXT    NOT NULL,
            window_title TEXT    NOT NULL,
            state        TEXT    NOT NULL,
            timestamp    TEXT    NOT NULL
        );

        CREATE INDEX IF NOT EXISTS idx_focus_events_session
            ON focus_events(session_id);
        CREATE INDEX IF NOT EXISTS idx_sessions_started
            ON sessions(started_at);

        CREATE TABLE IF NOT EXISTS long_term_goals (
            id               INTEGER PRIMARY KEY AUTOINCREMENT,
            title            TEXT    NOT NULL,
            description      TEXT    NOT NULL DEFAULT '',
            target_category  TEXT    NOT NULL DEFAULT 'Building',
            deter_categories TEXT    NOT NULL DEFAULT 'Gaming',
            default_minutes  INTEGER NOT NULL DEFAULT 25,
            is_active        INTEGER NOT NULL DEFAULT 1,
            created_at       TEXT    NOT NULL
        );

        CREATE TABLE IF NOT EXISTS app_settings (
            key   TEXT PRIMARY KEY,
            value TEXT NOT NULL
        );

        -- Strictly local per-app time tracking, keyed by device_id for future LAN P2P sync
        CREATE TABLE IF NOT EXISTS app_usage_daily (
            device_id       TEXT    NOT NULL,
            usage_date      TEXT    NOT NULL,
            exe_name        TEXT    NOT NULL,
            intent_category TEXT    NOT NULL,
            total_secs      INTEGER NOT NULL DEFAULT 0,
            updated_at      TEXT    NOT NULL,
            PRIMARY KEY (device_id, usage_date, exe_name, intent_category)
        );

        CREATE INDEX IF NOT EXISTS idx_app_usage_date
            ON app_usage_daily(usage_date, device_id);

        CREATE TABLE IF NOT EXISTS app_classifications (
            exe_name      TEXT    PRIMARY KEY,
            is_productive INTEGER NOT NULL DEFAULT 1,
            updated_at    TEXT    NOT NULL
        );

        CREATE TABLE IF NOT EXISTS ignored_upcoming_items (
            item_id    TEXT PRIMARY KEY,
            title      TEXT NOT NULL DEFAULT '',
            source     TEXT NOT NULL DEFAULT '',
            ignored_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS ignored_screentime_apps (
            exe_name   TEXT PRIMARY KEY,
            ignored_at TEXT NOT NULL
        );
        ",
    )?;
    // Migrate existing ignored_upcoming_items if created before title/source columns existed
    let _ = conn.execute(
        "ALTER TABLE ignored_upcoming_items ADD COLUMN title TEXT NOT NULL DEFAULT ''",
        [],
    );
    let _ = conn.execute(
        "ALTER TABLE ignored_upcoming_items ADD COLUMN source TEXT NOT NULL DEFAULT ''",
        [],
    );
    Ok(())
}

/// Return a persistent local device identifier for future LAN-only P2P sharing.
pub fn get_or_init_device_id(conn: &DbHandle) -> Result<String> {
    if let Some(existing) = get_setting(conn, "local_device_id")? {
        if !existing.trim().is_empty() {
            return Ok(existing);
        }
    }
    let now_nanos = chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0);
    let host = std::env::var("COMPUTERNAME").unwrap_or_else(|_| "pc".to_string());
    let id = format!(
        "{}-{:x}-{:x}",
        host.to_lowercase(),
        now_nanos as u64,
        std::process::id()
    );
    set_setting(conn, "local_device_id", &id)?;
    Ok(id)
}

// ── Long-term goals ───────────────────────────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LongTermGoal {
    pub id: i64,
    pub title: String,
    pub description: String,
    pub target_category: String,
    pub deter_categories: Vec<String>,
    pub default_minutes: u32,
    pub is_active: bool,
    pub created_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SessionSummary {
    pub id: i64,
    pub category: String,
    pub label: String,
    pub target_secs: i64,
    pub actual_secs: i64,
    pub started_at: String,
    pub ended_at: Option<String>,
}

pub fn list_goals(conn: &DbHandle) -> Result<Vec<LongTermGoal>> {
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare(
        "SELECT id, title, description, target_category, deter_categories, default_minutes, is_active, created_at
         FROM long_term_goals
         ORDER BY is_active DESC, id DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        let deter_raw: String = row.get(4)?;
        let deter_categories: Vec<String> = deter_raw
            .split(',')
            .map(|s| s.trim().to_string())
            .filter(|s| !s.is_empty())
            .collect();
        Ok(LongTermGoal {
            id: row.get(0)?,
            title: row.get(1)?,
            description: row.get(2)?,
            target_category: row.get(3)?,
            deter_categories,
            default_minutes: row.get::<_, i64>(5)? as u32,
            is_active: row.get::<_, i64>(6)? != 0,
            created_at: row.get(7)?,
        })
    })?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn insert_goal(
    conn: &DbHandle,
    title: &str,
    description: &str,
    target_category: &str,
    deter_categories: &[String],
    default_minutes: u32,
) -> Result<LongTermGoal> {
    let now = chrono::Utc::now().to_rfc3339();
    let deter_str = deter_categories.join(",");
    let guard = conn.lock().unwrap();
    guard.execute(
        "INSERT INTO long_term_goals (title, description, target_category, deter_categories, default_minutes, is_active, created_at)
         VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6)",
        params![title, description, target_category, deter_str, default_minutes as i64, now],
    )?;
    let id = guard.last_insert_rowid();
    Ok(LongTermGoal {
        id,
        title: title.to_string(),
        description: description.to_string(),
        target_category: target_category.to_string(),
        deter_categories: deter_categories.to_vec(),
        default_minutes,
        is_active: true,
        created_at: now,
    })
}

pub fn set_goal_active(conn: &DbHandle, id: i64, is_active: bool) -> Result<()> {
    conn.lock().unwrap().execute(
        "UPDATE long_term_goals SET is_active = ?1 WHERE id = ?2",
        params![if is_active { 1 } else { 0 }, id],
    )?;
    Ok(())
}

pub fn delete_goal(conn: &DbHandle, id: i64) -> Result<()> {
    conn.lock().unwrap().execute(
        "DELETE FROM long_term_goals WHERE id = ?1",
        params![id],
    )?;
    Ok(())
}

pub fn list_recent_sessions(conn: &DbHandle, limit: usize) -> Result<Vec<SessionSummary>> {
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare(
        "SELECT id, category, label, target_secs, actual_secs, started_at, ended_at
         FROM sessions
         ORDER BY id DESC
         LIMIT ?1",
    )?;
    let rows = stmt.query_map(params![limit as i64], |row| {
        Ok(SessionSummary {
            id: row.get(0)?,
            category: row.get(1)?,
            label: row.get(2)?,
            target_secs: row.get(3)?,
            actual_secs: row.get(4)?,
            started_at: row.get(5)?,
            ended_at: row.get(6)?,
        })
    })?;

    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

// ── App settings helpers ──────────────────────────────────────────────────────

pub fn get_setting(conn: &DbHandle, key: &str) -> Result<Option<String>> {
    let guard = conn.lock().unwrap();
    let val = guard
        .query_row(
            "SELECT value FROM app_settings WHERE key = ?1",
            params![key],
            |row| row.get::<_, String>(0),
        )
        .optional()?;
    Ok(val)
}

pub fn set_setting(conn: &DbHandle, key: &str, value: &str) -> Result<()> {
    conn.lock().unwrap().execute(
        "INSERT INTO app_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn delete_setting(conn: &DbHandle, key: &str) -> Result<()> {
    conn.lock().unwrap().execute(
        "DELETE FROM app_settings WHERE key = ?1",
        params![key],
    )?;
    Ok(())
}

// ── Session record helpers ────────────────────────────────────────────────────

/// Insert a new session and return its row ID.
pub fn insert_session(
    conn: &DbHandle,
    category: &str,
    label: &str,
    target_secs: i64,
) -> Result<i64> {
    let now = chrono::Utc::now().to_rfc3339();
    let handle = conn.lock().unwrap();
    handle.execute(
        "INSERT INTO sessions (category, label, target_secs, started_at)
         VALUES (?1, ?2, ?3, ?4)",
        params![category, label, target_secs, now],
    )?;
    Ok(handle.last_insert_rowid())
}

/// Update a session's end time and actual elapsed seconds.
pub fn close_session(conn: &DbHandle, session_id: i64, actual_secs: i64) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    conn.lock().unwrap().execute(
        "UPDATE sessions SET actual_secs = ?1, ended_at = ?2 WHERE id = ?3",
        params![actual_secs, now, session_id],
    )?;
    Ok(())
}

// ── Batched event writer ──────────────────────────────────────────────────────

/// Spawn a Tokio task that drains a channel of `FocusEvent`s and writes them
/// to SQLite in batches every 15 seconds (or when the channel closes).
pub fn spawn_event_writer(
    conn: DbHandle,
    mut rx: mpsc::Receiver<FocusEvent>,
) {
    tauri::async_runtime::spawn(async move {
        let mut batch: Vec<FocusEvent> = Vec::with_capacity(64);
        let mut flush_tick = interval(Duration::from_secs(15));
        flush_tick.tick().await; // skip the immediate first tick

        loop {
            tokio::select! {
                // Accumulate incoming events
                maybe_event = rx.recv() => {
                    match maybe_event {
                        Some(ev) => {
                            batch.push(ev);
                            // Flush immediately on state-change events
                            if batch.len() >= 64 {
                                flush_batch(&conn, &mut batch);
                            }
                        }
                        None => {
                            // Channel closed — final flush
                            flush_batch(&conn, &mut batch);
                            break;
                        }
                    }
                }
                // Periodic 15-second flush
                _ = flush_tick.tick() => {
                    if !batch.is_empty() {
                        flush_batch(&conn, &mut batch);
                    }
                }
            }
        }
    });
}

fn flush_batch(conn: &DbHandle, batch: &mut Vec<FocusEvent>) {
    if batch.is_empty() {
        return;
    }

    // Drain the batch first so we don't hold a borrow on `batch` while `guard` is live
    let events: Vec<FocusEvent> = batch.drain(..).collect();

    let guard = conn.lock().unwrap();

    // Use execute_batch inside a manual transaction block
    // We build one large INSERT via prepared statement + loop
    let _ = guard.execute_batch("BEGIN;");
    for ev in &events {
        let _ = guard.execute(
            "INSERT INTO focus_events (session_id, exe_name, window_title, state, timestamp)
             VALUES (?1, ?2, ?3, ?4, ?5)",
            params![
                ev.session_id,
                ev.exe_name,
                ev.window_title,
                ev.state_label,
                ev.timestamp,
            ],
        );
    }
    let _ = guard.execute_batch("COMMIT;");
}

// ── Local Per-App Usage Tracking (LAN-sync-ready) ────────────────────────────

#[derive(Debug, Clone)]
pub struct AppUsageDelta {
    pub exe_name: String,
    pub intent_category: String,
    pub seconds: i64,
    pub usage_date: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppUsageSummary {
    pub exe_name: String,
    pub total_secs: i64,
    pub productive_secs: i64,
    pub leisure_secs: i64,
    pub distracted_secs: i64,
    pub top_category: String,
    pub is_productive_override: Option<bool>,
}

pub fn set_app_classification(
    conn: &DbHandle,
    exe_name: &str,
    is_productive: Option<bool>,
) -> Result<()> {
    let key = exe_name.trim().to_lowercase();
    let guard = conn.lock().unwrap();
    match is_productive {
        Some(val) => {
            let now = chrono::Utc::now().to_rfc3339();
            guard.execute(
                "INSERT INTO app_classifications (exe_name, is_productive, updated_at)
                 VALUES (?1, ?2, ?3)
                 ON CONFLICT(exe_name) DO UPDATE SET
                    is_productive = excluded.is_productive,
                    updated_at = excluded.updated_at",
                params![key, if val { 1 } else { 0 }, now],
            )?;
        }
        None => {
            guard.execute(
                "DELETE FROM app_classifications WHERE exe_name = ?1",
                params![key],
            )?;
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IgnoredUpcomingItem {
    pub item_id: String,
    pub title: String,
    pub source: String,
    pub ignored_at: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IgnoredScreentimeApp {
    pub exe_name: String,
    pub ignored_at: String,
}

pub fn ignore_upcoming_item(
    conn: &DbHandle,
    item_id: &str,
    title: &str,
    source: &str,
) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    conn.lock().unwrap().execute(
        "INSERT INTO ignored_upcoming_items (item_id, title, source, ignored_at)
         VALUES (?1, ?2, ?3, ?4)
         ON CONFLICT(item_id) DO UPDATE SET
            title = excluded.title,
            source = excluded.source",
        params![item_id, title, source, now],
    )?;
    Ok(())
}

pub fn unignore_upcoming_item(conn: &DbHandle, item_id: &str) -> Result<()> {
    conn.lock().unwrap().execute(
        "DELETE FROM ignored_upcoming_items WHERE item_id = ?1",
        params![item_id],
    )?;
    Ok(())
}

pub fn list_ignored_upcoming_items(conn: &DbHandle) -> Result<Vec<IgnoredUpcomingItem>> {
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare(
        "SELECT item_id, title, source, ignored_at FROM ignored_upcoming_items ORDER BY ignored_at DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(IgnoredUpcomingItem {
            item_id: row.get(0)?,
            title: row.get(1)?,
            source: row.get(2)?,
            ignored_at: row.get(3)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn list_ignored_upcoming_ids(conn: &DbHandle) -> Result<std::collections::HashSet<String>> {
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare("SELECT item_id FROM ignored_upcoming_items")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut out = std::collections::HashSet::new();
    for r in rows {
        out.insert(r?);
    }
    Ok(out)
}

pub fn ignore_screentime_app(conn: &DbHandle, exe_name: &str) -> Result<()> {
    let key = exe_name.trim().to_lowercase();
    let now = chrono::Utc::now().to_rfc3339();
    conn.lock().unwrap().execute(
        "INSERT OR IGNORE INTO ignored_screentime_apps (exe_name, ignored_at) VALUES (?1, ?2)",
        params![key, now],
    )?;
    Ok(())
}

pub fn unignore_screentime_app(conn: &DbHandle, exe_name: &str) -> Result<()> {
    let key = exe_name.trim().to_lowercase();
    conn.lock().unwrap().execute(
        "DELETE FROM ignored_screentime_apps WHERE exe_name = ?1",
        params![key],
    )?;
    Ok(())
}

pub fn list_ignored_screentime_apps(conn: &DbHandle) -> Result<Vec<IgnoredScreentimeApp>> {
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare(
        "SELECT exe_name, ignored_at FROM ignored_screentime_apps ORDER BY ignored_at DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(IgnoredScreentimeApp {
            exe_name: row.get(0)?,
            ignored_at: row.get(1)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TodayUsageReport {
    pub date: String,
    pub device_id: String,
    pub total_tracked_secs: i64,
    pub productive_secs: i64,
    pub non_productive_secs: i64,
    pub apps: Vec<AppUsageSummary>,
}

/// Spawn a background writer that upserts batched per-app usage deltas into SQLite.
pub fn spawn_usage_writer(
    conn: DbHandle,
    device_id: String,
    mut rx: mpsc::Receiver<Vec<AppUsageDelta>>,
) {
    tauri::async_runtime::spawn(async move {
        while let Some(deltas) = rx.recv().await {
            if deltas.is_empty() {
                continue;
            }
            let default_date = chrono::Local::now().format("%Y-%m-%d").to_string();
            let now = chrono::Utc::now().to_rfc3339();
            let guard = conn.lock().unwrap();
            let _ = guard.execute_batch("BEGIN;");
            for d in deltas {
                if d.exe_name.trim().is_empty() || d.seconds <= 0 {
                    continue;
                }
                let date = d.usage_date.as_deref().unwrap_or(&default_date);
                let _ = guard.execute(
                    "INSERT INTO app_usage_daily (device_id, usage_date, exe_name, intent_category, total_secs, updated_at)
                     VALUES (?1, ?2, ?3, ?4, ?5, ?6)
                     ON CONFLICT(device_id, usage_date, exe_name, intent_category)
                     DO UPDATE SET
                        total_secs = app_usage_daily.total_secs + excluded.total_secs,
                        updated_at = excluded.updated_at",
                    params![device_id, date, d.exe_name, d.intent_category, d.seconds, now],
                );
            }
            let _ = guard.execute_batch("COMMIT;");
        }
    });
}

/// Query today's per-app usage breakdown (aggregated across all local/LAN-synced devices).
pub fn get_today_usage_report(conn: &DbHandle, device_id: &str) -> Result<TodayUsageReport> {
    use std::collections::HashMap;

    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare(
        "SELECT exe_name, intent_category, SUM(total_secs) as secs
         FROM app_usage_daily
         WHERE usage_date = ?1
         GROUP BY exe_name, intent_category",
    )?;

    struct Acc {
        total: i64,
        productive: i64,
        leisure: i64,
        distracted: i64,
        best_cat: String,
        best_cat_secs: i64,
    }

    let mut by_app: HashMap<String, Acc> = HashMap::new();
    let rows = stmt.query_map(params![date], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
        ))
    })?;

    for r in rows {
        let (exe, cat, secs) = r?;
        let lower = exe.to_lowercase();
        // Skip Windows shell/system UI processes from user-facing breakdown
        if matches!(
            lower.as_str(),
            "explorer.exe"
                | "shellexperiencehost.exe"
                | "searchhost.exe"
                | "startmenuexperiencehost.exe"
                | "lockapp.exe"
                | "applicationframehost.exe"
        ) {
            continue;
        }
        let entry = by_app.entry(exe).or_insert_with(|| Acc {
            total: 0,
            productive: 0,
            leisure: 0,
            distracted: 0,
            best_cat: cat.clone(),
            best_cat_secs: 0,
        });
        entry.total += secs;
        match cat.as_str() {
            "Building" | "Learning" => entry.productive += secs,
            "Gaming" | "Chilling" => entry.leisure += secs,
            _ => entry.distracted += secs,
        }
        if secs > entry.best_cat_secs {
            entry.best_cat_secs = secs;
            entry.best_cat = cat;
        }
    }

    // If any specific website domain has been tracked today, hide generic browser .exe entries
    let has_websites = by_app
        .keys()
        .any(|k| !k.to_lowercase().ends_with(".exe") && k.contains('.'));

    if has_websites {
        by_app.retain(|k, _| {
            !matches!(
                k.to_lowercase().as_str(),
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
        });
    }

    let mut ignored_apps: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Ok(mut i_stmt) = guard.prepare("SELECT exe_name FROM ignored_screentime_apps") {
        if let Ok(i_rows) = i_stmt.query_map([], |row| row.get::<_, String>(0)) {
            for r in i_rows.flatten() {
                ignored_apps.insert(r);
            }
        }
    }

    let mut classifications: HashMap<String, bool> = HashMap::new();
    if let Ok(mut c_stmt) = guard.prepare("SELECT exe_name, is_productive FROM app_classifications") {
        if let Ok(c_rows) = c_stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)? != 0))
        }) {
            for c in c_rows.flatten() {
                classifications.insert(c.0, c.1);
            }
        }
    }

    let mut total_tracked_secs = 0;
    let mut productive_secs = 0;
    let mut non_productive_secs = 0;

    let mut apps: Vec<AppUsageSummary> = by_app
        .into_iter()
        .filter(|(exe_name, _)| !ignored_apps.contains(&exe_name.to_lowercase()))
        .map(|(exe_name, acc)| {
            let override_val = classifications.get(&exe_name.to_lowercase()).copied();
            let (prod, leis, dist) = match override_val {
                Some(true) => (acc.total, 0, 0),
                Some(false) => (0, 0, acc.total),
                None => (acc.productive, acc.leisure, acc.distracted),
            };
            total_tracked_secs += acc.total;
            productive_secs += prod;
            non_productive_secs += leis + dist;
            AppUsageSummary {
                exe_name,
                total_secs: acc.total,
                productive_secs: prod,
                leisure_secs: leis,
                distracted_secs: dist,
                top_category: acc.best_cat,
                is_productive_override: override_val,
            }
        })
        .collect();

    apps.sort_by(|a, b| b.total_secs.cmp(&a.total_secs));

    Ok(TodayUsageReport {
        date,
        device_id: device_id.to_string(),
        total_tracked_secs,
        productive_secs,
        non_productive_secs,
        apps,
    })
}
