// db.rs — SQLite persistence layer with WAL mode and batched writes
use crate::state_machine::FocusEvent;
use anyhow::{Context, Result};
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use tokio::sync::mpsc;
use tokio::time::{interval, Duration};

/// A sharable, mutex-guarded SQLite connection.
pub type DbHandle = Arc<Mutex<Connection>>;

/// Open (or create) the SQLite database in the app data directory.
pub fn open_db(app_data_dir: PathBuf) -> Result<DbHandle> {
    // MSIX only: copy the pre-packaged DB into the package data dir on first run.
    crate::msix::migrate_legacy_data(&app_data_dir)?;

    std::fs::create_dir_all(&app_data_dir)
        .context("Failed to create app data directory")?;

    let db_path = app_data_dir.join("oneday.db");
    let legacy_db = app_data_dir.join("focus.db");
    if legacy_db.exists() && !db_path.exists() {
        let _ = std::fs::rename(&legacy_db, &db_path);
        let _ = std::fs::rename(app_data_dir.join("focus.db-wal"), app_data_dir.join("oneday.db-wal"));
        let _ = std::fs::rename(app_data_dir.join("focus.db-shm"), app_data_dir.join("oneday.db-shm"));
    }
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

        CREATE TABLE IF NOT EXISTS local_tasks (
            id          INTEGER PRIMARY KEY AUTOINCREMENT,
            title       TEXT    NOT NULL,
            category    TEXT    NOT NULL DEFAULT 'Building',
            is_done     INTEGER NOT NULL DEFAULT 0,
            created_at  TEXT    NOT NULL
        );

        CREATE TABLE IF NOT EXISTS daily_todos (
            id                  INTEGER PRIMARY KEY AUTOINCREMENT,
            title               TEXT    NOT NULL,
            category            TEXT    NOT NULL DEFAULT 'Building',
            is_recurring        INTEGER NOT NULL DEFAULT 0,
            task_date           TEXT    NOT NULL,
            last_completed_date TEXT,
            created_at          TEXT    NOT NULL
        );

        CREATE TABLE IF NOT EXISTS phone_usage (
            date           TEXT    NOT NULL,
            device_id      TEXT    NOT NULL,
            device_name    TEXT    NOT NULL DEFAULT 'Phone',
            package_name   TEXT    NOT NULL,
            app_name       TEXT    NOT NULL,
            total_secs     INTEGER NOT NULL DEFAULT 0,
            classification TEXT    NOT NULL DEFAULT 'neutral',
            icon_url       TEXT,
            updated_at     TEXT    NOT NULL,
            PRIMARY KEY (date, device_id, package_name)
        );

        CREATE TABLE IF NOT EXISTS distracting_items (
            name       TEXT PRIMARY KEY,
            created_at TEXT NOT NULL
        );

        CREATE TABLE IF NOT EXISTS app_metadata (
            exe_name     TEXT PRIMARY KEY,
            display_name TEXT NOT NULL,
            icon_url     TEXT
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
    let _ = conn.execute(
        "ALTER TABLE phone_usage ADD COLUMN icon_url TEXT",
        [],
    );

    // Prune focus_events older than 30 days to keep DB size bounded
    let cutoff = (chrono::Utc::now() - chrono::Duration::days(30)).to_rfc3339();
    let _ = conn.execute(
        "DELETE FROM focus_events WHERE timestamp < ?1",
        params![cutoff],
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
         WHERE actual_secs >= 15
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
/// Sessions shorter than 15 seconds are discarded to avoid cluttering history.
pub fn close_session(conn: &DbHandle, session_id: i64, actual_secs: i64) -> Result<()> {
    let guard = conn.lock().unwrap();
    if actual_secs < 15 {
        let _ = guard.execute(
            "DELETE FROM focus_events WHERE session_id = ?1",
            params![session_id],
        );
        guard.execute("DELETE FROM sessions WHERE id = ?1", params![session_id])?;
        return Ok(());
    }
    let now = chrono::Utc::now().to_rfc3339();
    guard.execute(
        "UPDATE sessions SET actual_secs = ?1, ended_at = ?2 WHERE id = ?3",
        params![actual_secs, now, session_id],
    )?;
    Ok(())
}

pub fn checkpoint_session(conn: &DbHandle, session_id: i64, actual_secs: i64) -> Result<()> {
    conn.lock().unwrap().execute(
        "UPDATE sessions SET actual_secs = ?1 WHERE id = ?2",
        params![actual_secs, session_id],
    )?;
    Ok(())
}

pub fn rename_session(conn: &DbHandle, session_id: i64, label: &str) -> Result<()> {
    let clean = label.trim().chars().take(80).collect::<String>();
    conn.lock().unwrap().execute(
        "UPDATE sessions SET label = ?1 WHERE id = ?2",
        params![clean, session_id],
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

    let mut guard = conn.lock().unwrap();
    let Ok(tx) = guard.transaction() else {
        return;
    };
    if let Ok(mut stmt) = tx.prepare_cached(
        "INSERT INTO focus_events (session_id, exe_name, window_title, state, timestamp)
         VALUES (?1, ?2, ?3, ?4, ?5)",
    ) {
        for ev in &events {
            let _ = stmt.execute(params![
                ev.session_id,
                ev.exe_name,
                ev.window_title,
                ev.state_label,
                ev.timestamp,
            ]);
        }
    }
    let _ = tx.commit();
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
    pub display_name: Option<String>,
    pub icon_url: Option<String>,
    pub total_secs: i64,
    pub productive_secs: i64,
    pub leisure_secs: i64,
    pub distracted_secs: i64,
    pub top_category: String,
    pub classification: String, // "productive" | "neutral" | "distracting"
    pub is_productive_override: Option<bool>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FragmentationInsight {
    pub primary_app: String,
    pub switches: usize,
    pub longest_streak_secs: i64,
}

pub fn ensure_app_metadata(conn: &DbHandle, exe_name: &str, exe_path: &str) {
    let key = exe_name.trim().to_lowercase();
    if key.is_empty() || exe_path.trim().is_empty() {
        return;
    }
    {
        let guard = conn.lock().unwrap();
        let exists: bool = guard
            .query_row(
                "SELECT 1 FROM app_metadata WHERE exe_name = ?1",
                params![key],
                |_| Ok(true),
            )
            .unwrap_or(false);
        if exists {
            return;
        }
    }

    let meta = crate::app_meta::extract_exe_metadata(exe_path, exe_name);
    let _ = conn.lock().unwrap().execute(
        "INSERT OR IGNORE INTO app_metadata (exe_name, display_name, icon_url) VALUES (?1, ?2, ?3)",
        params![key, meta.display_name, meta.icon_data_url],
    );
}

pub fn clean_website_display_name(domain: &str) -> String {
    let lower = domain.trim().to_lowercase();
    let clean = lower.strip_prefix("www.").unwrap_or(&lower);
    match clean {
        "youtube.com" | "m.youtube.com" | "youtu.be" => return "YouTube".to_string(),
        "music.youtube.com" => return "YouTube Music".to_string(),
        "github.com" => return "GitHub".to_string(),
        "reddit.com" | "old.reddit.com" | "new.reddit.com" | "sh.reddit.com" => {
            return "Reddit".to_string()
        }
        "x.com" | "twitter.com" => return "X".to_string(),
        "google.com" => return "Google".to_string(),
        "gemini.google.com" => return "Gemini".to_string(),
        "tasks.google.com" => return "Google Tasks".to_string(),
        "calendar.google.com" => return "Google Calendar".to_string(),
        "mail.google.com" => return "Gmail".to_string(),
        "docs.google.com" => return "Google Docs".to_string(),
        "drive.google.com" => return "Google Drive".to_string(),
        "support.google.com" => return "Google Support".to_string(),
        "web.whatsapp.com" | "whatsapp.com" => return "WhatsApp".to_string(),
        "instagram.com" | "m.instagram.com" => return "Instagram".to_string(),
        "twitch.tv" => return "Twitch".to_string(),
        "netflix.com" => return "Netflix".to_string(),
        "tiktok.com" => return "TikTok".to_string(),
        "stackoverflow.com" => return "Stack Overflow".to_string(),
        "claude.ai" => return "Claude".to_string(),
        "chatgpt.com" | "chat.openai.com" => return "ChatGPT".to_string(),
        "localhost" | "127.0.0.1" => return "Localhost".to_string(),
        _ => {}
    }

    let parts: Vec<&str> = clean.split('.').collect();
    let brand = if parts.len() >= 2 {
        // e.g. news.ycombinator.com -> ycombinator, or docs.rs -> docs
        if parts.len() >= 3 && parts[parts.len() - 1].len() <= 3 && parts[parts.len() - 2].len() <= 3 {
            parts[parts.len() - 3]
        } else {
            parts[parts.len() - 2]
        }
    } else {
        clean
    };
    let mut chars = brand.chars();
    match chars.next() {
        Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
        None => clean.to_string(),
    }
}

pub fn upsert_website_metadata(
    conn: &DbHandle,
    domain: &str,
    _tab_title: &str,
    favicon_url: &str,
) {
    let key = domain.trim().to_lowercase();
    if key.is_empty() {
        return;
    }
    let display = clean_website_display_name(&key);
    let icon: Option<&str> = if favicon_url.trim().is_empty() {
        None
    } else {
        Some(favicon_url.trim())
    };
    let _ = conn.lock().unwrap().execute(
        "INSERT INTO app_metadata (exe_name, display_name, icon_url)
         VALUES (?1, ?2, ?3)
         ON CONFLICT(exe_name) DO UPDATE SET
            display_name = excluded.display_name,
            icon_url     = COALESCE(excluded.icon_url, app_metadata.icon_url)",
        params![key, display, icon],
    );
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LocalTaskRow {
    pub id: i64,
    pub title: String,
    pub category: String,
    pub created_at: String,
}

pub fn insert_local_task(conn: &DbHandle, title: &str, category: &str) -> Result<LocalTaskRow> {
    let now = chrono::Utc::now().to_rfc3339();
    let guard = conn.lock().unwrap();
    guard.execute(
        "INSERT INTO local_tasks (title, category, is_done, created_at) VALUES (?1, ?2, 0, ?3)",
        params![title.trim(), category.trim(), now],
    )?;
    let id = guard.last_insert_rowid();
    Ok(LocalTaskRow {
        id,
        title: title.trim().to_string(),
        category: category.trim().to_string(),
        created_at: now,
    })
}

pub fn list_local_tasks(conn: &DbHandle) -> Result<Vec<LocalTaskRow>> {
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare(
        "SELECT id, title, category, created_at FROM local_tasks WHERE is_done = 0 ORDER BY id DESC",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok(LocalTaskRow {
            id: row.get(0)?,
            title: row.get(1)?,
            category: row.get(2)?,
            created_at: row.get(3)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn delete_local_task(conn: &DbHandle, id: i64) -> Result<()> {
    conn.lock()
        .unwrap()
        .execute("DELETE FROM local_tasks WHERE id = ?1", params![id])?;
    Ok(())
}

// ── Daily Todos (Recurring & Today-only) ─────────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyTodoItem {
    pub id: i64,
    pub title: String,
    pub category: String,
    pub is_recurring: bool,
    pub is_done_today: bool,
    pub task_date: String,
    pub created_at: String,
}

fn today_local_date() -> String {
    chrono::Local::now().format("%Y-%m-%d").to_string()
}

pub fn list_daily_todos(conn: &DbHandle) -> Result<Vec<DailyTodoItem>> {
    let today = today_local_date();
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare(
        "SELECT id, title, category, is_recurring, task_date, last_completed_date, created_at
         FROM daily_todos
         WHERE is_recurring = 1 OR task_date = ?1
         ORDER BY (CASE WHEN last_completed_date = ?1 THEN 1 ELSE 0 END) ASC, is_recurring DESC, id DESC",
    )?;
    let rows = stmt.query_map(params![today], |row| {
        let is_rec: i64 = row.get(3)?;
        let last_done: Option<String> = row.get(5)?;
        Ok(DailyTodoItem {
            id: row.get(0)?,
            title: row.get(1)?,
            category: row.get(2)?,
            is_recurring: is_rec != 0,
            is_done_today: last_done.as_deref() == Some(today.as_str()),
            task_date: row.get(4)?,
            created_at: row.get(6)?,
        })
    })?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn insert_daily_todo(
    conn: &DbHandle,
    title: &str,
    category: &str,
    is_recurring: bool,
) -> Result<DailyTodoItem> {
    let today = today_local_date();
    let now = chrono::Utc::now().to_rfc3339();
    let clean_title = title.trim();
    let clean_cat = if category.trim().is_empty() {
        "Building"
    } else {
        category.trim()
    };
    let guard = conn.lock().unwrap();
    guard.execute(
        "INSERT INTO daily_todos (title, category, is_recurring, task_date, last_completed_date, created_at)
         VALUES (?1, ?2, ?3, ?4, NULL, ?5)",
        params![clean_title, clean_cat, if is_recurring { 1 } else { 0 }, today, now],
    )?;
    let id = guard.last_insert_rowid();
    Ok(DailyTodoItem {
        id,
        title: clean_title.to_string(),
        category: clean_cat.to_string(),
        is_recurring,
        is_done_today: false,
        task_date: today,
        created_at: now,
    })
}

pub fn toggle_daily_todo(conn: &DbHandle, id: i64) -> Result<DailyTodoItem> {
    let today = today_local_date();
    let guard = conn.lock().unwrap();
    let (title, category, is_rec, task_date, last_done, created_at): (
        String,
        String,
        i64,
        String,
        Option<String>,
        String,
    ) = guard.query_row(
        "SELECT title, category, is_recurring, task_date, last_completed_date, created_at
         FROM daily_todos WHERE id = ?1",
        params![id],
        |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get(3)?,
                row.get(4)?,
                row.get(5)?,
            ))
        },
    )?;

    let currently_done = last_done.as_deref() == Some(today.as_str());
    let next_done: Option<&str> = if currently_done {
        None
    } else {
        Some(today.as_str())
    };
    guard.execute(
        "UPDATE daily_todos SET last_completed_date = ?1 WHERE id = ?2",
        params![next_done, id],
    )?;

    Ok(DailyTodoItem {
        id,
        title,
        category,
        is_recurring: is_rec != 0,
        is_done_today: !currently_done,
        task_date,
        created_at,
    })
}

pub fn delete_daily_todo(conn: &DbHandle, id: i64) -> Result<()> {
    conn.lock()
        .unwrap()
        .execute("DELETE FROM daily_todos WHERE id = ?1", params![id])?;
    Ok(())
}

// ── Phone Usage (Synced locally from Android) ────────────────────────────────

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhoneAppUsageInput {
    pub package_name: String,
    pub app_name: String,
    pub total_secs: i64,
    #[serde(default = "default_neutral_classification")]
    pub classification: String,
    #[serde(default)]
    pub icon_url: Option<String>,
}

fn default_neutral_classification() -> String {
    "neutral".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhoneAppUsageItem {
    pub package_name: String,
    pub app_name: String,
    pub total_secs: i64,
    pub classification: String,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PhoneUsageReport {
    pub date: String,
    pub device_name: String,
    pub total_tracked_secs: i64,
    pub productive_secs: i64,
    pub neutral_secs: i64,
    pub distracting_secs: i64,
    pub apps: Vec<PhoneAppUsageItem>,
    pub last_synced_at: Option<String>,
}

pub fn upsert_phone_usage_batch(
    conn: &DbHandle,
    device_id: &str,
    device_name: &str,
    date: &str,
    apps: &[PhoneAppUsageInput],
) -> Result<()> {
    let now = chrono::Utc::now().to_rfc3339();
    let clean_device = if device_id.trim().is_empty() {
        "android-phone"
    } else {
        device_id.trim()
    };
    let clean_name = if device_name.trim().is_empty() {
        "Phone"
    } else {
        device_name.trim()
    };

    let mut guard = conn.lock().unwrap();
    let tx = guard.transaction()?;
    {
        let mut stmt = tx.prepare(
            "INSERT INTO phone_usage (date, device_id, device_name, package_name, app_name, total_secs, classification, icon_url, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
             ON CONFLICT(date, device_id, package_name) DO UPDATE SET
                 device_name = excluded.device_name,
                 app_name = excluded.app_name,
                 total_secs = excluded.total_secs,
                 classification = excluded.classification,
                 icon_url = COALESCE(excluded.icon_url, phone_usage.icon_url),
                 updated_at = excluded.updated_at",
        )?;
        for app in apps {
            if app.total_secs <= 0 || app.package_name.trim().is_empty() {
                continue;
            }
            let cls = match app.classification.as_str() {
                "productive" | "neutral" | "distracting" => app.classification.as_str(),
                _ => "neutral",
            };
            let icon = app.icon_url.as_deref().map(str::trim).filter(|s| !s.is_empty());
            stmt.execute(params![
                date,
                clean_device,
                clean_name,
                app.package_name.trim(),
                app.app_name.trim(),
                app.total_secs,
                cls,
                icon,
                now
            ])?;
        }
    }
    tx.commit()?;
    Ok(())
}

pub fn get_phone_usage_report(conn: &DbHandle, date: Option<&str>) -> Result<PhoneUsageReport> {
    let target_date = date
        .map(|s| s.to_string())
        .unwrap_or_else(today_local_date);
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare(
        "SELECT package_name, app_name, total_secs, classification, device_name, updated_at, icon_url
         FROM phone_usage
         WHERE date = ?1
         ORDER BY total_secs DESC",
    )?;
    let rows = stmt.query_map(params![target_date], |row| {
        Ok((
            row.get::<_, String>(0)?,
            row.get::<_, String>(1)?,
            row.get::<_, i64>(2)?,
            row.get::<_, String>(3)?,
            row.get::<_, String>(4)?,
            row.get::<_, String>(5)?,
            row.get::<_, Option<String>>(6)?,
        ))
    })?;

    let mut apps = Vec::new();
    let mut total = 0i64;
    let mut prod = 0i64;
    let mut neut = 0i64;
    let mut dist = 0i64;
    let mut dev_name = "Phone".to_string();
    let mut last_synced: Option<String> = None;

    for r in rows {
        let (pkg, name, secs, cls, dname, updated, icon_url) = r?;
        dev_name = dname;
        if last_synced.as_ref().map_or(true, |prev| updated > *prev) {
            last_synced = Some(updated);
        }
        total += secs;
        match cls.as_str() {
            "productive" => prod += secs,
            "distracting" => dist += secs,
            _ => neut += secs,
        }
        apps.push(PhoneAppUsageItem {
            package_name: pkg,
            app_name: name,
            total_secs: secs,
            classification: cls,
            icon_url,
        });
    }

    Ok(PhoneUsageReport {
        date: target_date,
        device_name: dev_name,
        total_tracked_secs: total,
        productive_secs: prod,
        neutral_secs: neut,
        distracting_secs: dist,
        apps,
        last_synced_at: last_synced,
    })
}

pub fn clear_phone_usage(conn: &DbHandle) -> Result<()> {
    conn.lock().unwrap().execute("DELETE FROM phone_usage", [])?;
    Ok(())
}

// ── Distracting Apps & Websites (Blocker List) ───────────────────────────────

const DEFAULT_DISTRACTING_ITEMS: &[&str] = &[
    "instagram.com",
    "tiktok.com",
    "x.com",
    "twitter.com",
    "reddit.com",
    "twitch.tv",
    "youtube.com",
    "netflix.com",
    "steam.exe",
    "epicgameslauncher.exe",
];

pub fn normalize_distracting_name(raw: &str) -> String {
    let mut s = raw.trim().to_lowercase();
    for prefix in ["https://", "http://"] {
        if let Some(rest) = s.strip_prefix(prefix) {
            s = rest.to_string();
        }
    }
    if let Some(idx) = s.find(['/', '?', '#']) {
        s.truncate(idx);
    }
    if let Some(rest) = s.strip_prefix("www.") {
        s = rest.to_string();
    }
    s.trim_end_matches('.').trim().to_string()
}

pub fn seed_default_distracting_items(conn: &DbHandle) -> Result<()> {
    // Normalize any previously saved raw URLs in distracting_items and deduplicate
    {
        let guard = conn.lock().unwrap();
        let mut existing = Vec::new();
        if let Ok(mut stmt) = guard.prepare("SELECT name FROM distracting_items") {
            if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) {
                for r in rows.flatten() {
                    existing.push(r);
                }
            }
        }
        let now = chrono::Utc::now().to_rfc3339();
        for raw in existing {
            let norm = normalize_distracting_name(&raw);
            if norm != raw {
                let _ = guard.execute("DELETE FROM distracting_items WHERE name = ?1", params![raw]);
                if !norm.is_empty() {
                    let _ = guard.execute(
                        "INSERT OR IGNORE INTO distracting_items (name, created_at) VALUES (?1, ?2)",
                        params![norm, now],
                    );
                }
            }
        }
    }

    if get_setting(conn, "distracting_seeded")?.is_some() {
        return Ok(());
    }
    let now = chrono::Utc::now().to_rfc3339();
    {
        let guard = conn.lock().unwrap();
        for item in DEFAULT_DISTRACTING_ITEMS {
            let _ = guard.execute(
                "INSERT OR IGNORE INTO distracting_items (name, created_at) VALUES (?1, ?2)",
                params![item, now],
            );
        }
    }
    set_setting(conn, "distracting_seeded", "1")?;
    Ok(())
}

pub fn list_distracting_items(conn: &DbHandle) -> Result<Vec<String>> {
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare("SELECT name FROM distracting_items ORDER BY name ASC")?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

pub fn add_distracting_item(conn: &DbHandle, name: &str) -> Result<String> {
    let normalized = normalize_distracting_name(name);
    if normalized.is_empty() {
        anyhow::bail!("Item name cannot be empty");
    }
    let now = chrono::Utc::now().to_rfc3339();
    conn.lock().unwrap().execute(
        "INSERT OR IGNORE INTO distracting_items (name, created_at) VALUES (?1, ?2)",
        params![normalized, now],
    )?;
    Ok(normalized)
}

pub fn remove_distracting_item(conn: &DbHandle, name: &str) -> Result<()> {
    let normalized = normalize_distracting_name(name);
    let raw_lower = name.trim().to_lowercase();
    let guard = conn.lock().unwrap();
    guard.execute(
        "DELETE FROM distracting_items WHERE name = ?1 OR name = ?2",
        params![normalized, raw_lower],
    )?;
    Ok(())
}

pub fn list_neutral_items(conn: &DbHandle) -> Result<Vec<String>> {
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare(
        "SELECT exe_name FROM app_classifications WHERE is_productive = 2 ORDER BY exe_name ASC",
    )?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Return all apps/domains that should be exempt from distracting-subdomain matching
/// (ignored screentime items + apps/sites explicitly marked Productive or Neutral).
pub fn list_exempt_blocker_items(conn: &DbHandle) -> Result<std::collections::HashSet<String>> {
    let guard = conn.lock().unwrap();
    let mut out = std::collections::HashSet::new();
    if let Ok(mut stmt) = guard.prepare("SELECT exe_name FROM ignored_screentime_apps") {
        if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) {
            for r in rows.flatten() {
                out.insert(r.trim().to_lowercase());
            }
        }
    }
    if let Ok(mut stmt) =
        guard.prepare("SELECT exe_name FROM app_classifications WHERE is_productive IN (1, 2)")
    {
        if let Ok(rows) = stmt.query_map([], |row| row.get::<_, String>(0)) {
            for r in rows.flatten() {
                out.insert(r.trim().to_lowercase());
            }
        }
    }
    Ok(out)
}

pub fn add_neutral_item(conn: &DbHandle, name: &str) -> Result<String> {
    let normalized = normalize_distracting_name(name);
    if normalized.is_empty() {
        anyhow::bail!("Item name cannot be empty");
    }
    let now = chrono::Utc::now().to_rfc3339();
    conn.lock().unwrap().execute(
        "INSERT INTO app_classifications (exe_name, is_productive, updated_at)
         VALUES (?1, 2, ?2)
         ON CONFLICT(exe_name) DO UPDATE SET is_productive = 2, updated_at = excluded.updated_at",
        params![normalized, now],
    )?;
    Ok(normalized)
}

pub fn remove_neutral_item(conn: &DbHandle, name: &str) -> Result<()> {
    let normalized = normalize_distracting_name(name);
    conn.lock().unwrap().execute(
        "DELETE FROM app_classifications WHERE exe_name = ?1 AND is_productive = 2",
        params![normalized],
    )?;
    Ok(())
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
    pub neutral_secs: i64,
    pub distracting_secs: i64,
    pub non_productive_secs: i64,
    pub fragmentation: Option<FragmentationInsight>,
    pub apps: Vec<AppUsageSummary>,
}

fn is_builtin_productive(lower: &str) -> bool {
    matches!(
        lower,
        "code.exe"
            | "windowsterminal.exe"
            | "clion64.exe"
            | "idea64.exe"
            | "pycharm64.exe"
            | "webstorm64.exe"
            | "rustrover64.exe"
            | "cursor.exe"
            | "zed.exe"
            | "obsidian.exe"
            | "sumatrapdf.exe"
            | "github.com"
            | "gitlab.com"
            | "stackoverflow.com"
            | "docs.rs"
            | "crates.io"
            | "developer.mozilla.org"
            | "leetcode.com"
            | "gemini.google.com"
            | "chatgpt.com"
            | "claude.ai"
            | "localhost"
            | "127.0.0.1"
    )
}

fn is_builtin_neutral(lower: &str) -> bool {
    matches!(
        lower,
        "google.com"
            | "tasks.google.com"
            | "calendar.google.com"
            | "support.google.com"
            | "mail.google.com"
            | "oneday.exe"
            | "focus.exe"
            | "msedgewebview2.exe"
            | "searchapp.exe"
            | "taskmgr.exe"
            | "notepad.exe"
    )
}

pub struct UsageWriteBatch {
    pub deltas: Vec<AppUsageDelta>,
    pub ack: Option<tokio::sync::oneshot::Sender<()>>,
}

pub fn write_usage_deltas(conn: &DbHandle, device_id: &str, deltas: &[AppUsageDelta]) {
    if deltas.is_empty() {
        return;
    }
    let default_date = chrono::Local::now().format("%Y-%m-%d").to_string();
    let now = chrono::Utc::now().to_rfc3339();
    let mut guard = conn.lock().unwrap();
    let Ok(tx) = guard.transaction() else {
        return;
    };
    if let Ok(mut stmt) = tx.prepare_cached(
        "INSERT INTO app_usage_daily (device_id, usage_date, exe_name, intent_category, total_secs, updated_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT(device_id, usage_date, exe_name, intent_category)
         DO UPDATE SET
            total_secs = app_usage_daily.total_secs + excluded.total_secs,
            updated_at = excluded.updated_at",
    ) {
        for d in deltas {
            if d.exe_name.trim().is_empty() || d.seconds <= 0 {
                continue;
            }
            let date = d.usage_date.as_deref().unwrap_or(&default_date);
            let _ = stmt.execute(params![device_id, date, d.exe_name, d.intent_category, d.seconds, now]);
        }
    }
    let _ = tx.commit();
}

/// Spawn a background writer that upserts batched per-app usage deltas into SQLite.
pub fn spawn_usage_writer(
    conn: DbHandle,
    device_id: String,
    mut rx: mpsc::Receiver<UsageWriteBatch>,
) {
    tauri::async_runtime::spawn(async move {
        while let Some(batch) = rx.recv().await {
            if !batch.deltas.is_empty() {
                write_usage_deltas(&conn, &device_id, &batch.deltas);
            }
            if let Some(ack) = batch.ack {
                let _ = ack.send(());
            }
        }
    });
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DailyTrendPoint {
    pub date: String,
    pub productive_secs: i64,
    pub neutral_secs: i64,
    pub distracting_secs: i64,
}

/// Return the last 7 days (oldest to newest) of productive/neutral/distracting seconds.
pub fn get_weekly_usage_trend(conn: &DbHandle, device_id: &str) -> Result<Vec<DailyTrendPoint>> {
    let mut out = Vec::with_capacity(7);
    let today = chrono::Local::now().date_naive();
    for offset in (0..7).rev() {
        let d = today - chrono::Duration::days(offset);
        let date_str = d.format("%Y-%m-%d").to_string();
        let rep = get_usage_report_for_date_inner(conn, device_id, &date_str, false)?;
        out.push(DailyTrendPoint {
            date: date_str,
            productive_secs: rep.productive_secs,
            neutral_secs: rep.neutral_secs,
            distracting_secs: rep.distracting_secs,
        });
    }
    Ok(out)
}

/// Query today's per-app usage breakdown (aggregated across all local/LAN-synced devices).
pub fn get_today_usage_report(conn: &DbHandle, device_id: &str) -> Result<TodayUsageReport> {
    let date = chrono::Local::now().format("%Y-%m-%d").to_string();
    get_usage_report_for_date(conn, device_id, &date)
}

/// List all local dates (`YYYY-MM-DD`) that have recorded screen time, newest first.
pub fn list_usage_dates(conn: &DbHandle) -> Result<Vec<String>> {
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare(
        "SELECT DISTINCT usage_date FROM app_usage_daily ORDER BY usage_date DESC LIMIT 90",
    )?;
    let rows = stmt.query_map([], |row| row.get::<_, String>(0))?;
    let mut out = Vec::new();
    for r in rows {
        out.push(r?);
    }
    Ok(out)
}

/// Query per-app usage breakdown for a specific `YYYY-MM-DD` date.
pub fn get_usage_report_for_date(
    conn: &DbHandle,
    device_id: &str,
    date_str: &str,
) -> Result<TodayUsageReport> {
    let today = chrono::Local::now().format("%Y-%m-%d").to_string();
    get_usage_report_for_date_inner(conn, device_id, date_str, date_str == today)
}

fn get_usage_report_for_date_inner(
    conn: &DbHandle,
    device_id: &str,
    date_str: &str,
    include_fragmentation: bool,
) -> Result<TodayUsageReport> {
    use std::collections::HashMap;

    let date = date_str.to_string();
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

    // If specific website domains have been tracked today, hide only tiny (<30s) generic browser .exe noise
    let has_websites = by_app
        .keys()
        .any(|k| !k.to_lowercase().ends_with(".exe") && k.contains('.'));

    if has_websites {
        by_app.retain(|k, acc| {
            let is_browser = matches!(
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
            );
            !is_browser || acc.total >= 30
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

    let mut classifications: HashMap<String, i64> = HashMap::new();
    if let Ok(mut c_stmt) = guard.prepare("SELECT exe_name, is_productive FROM app_classifications") {
        if let Ok(c_rows) = c_stmt.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        }) {
            for c in c_rows.flatten() {
                classifications.insert(c.0, c.1);
            }
        }
    }

    let mut metadata_map: HashMap<String, (String, Option<String>)> = HashMap::new();
    if let Ok(mut m_stmt) =
        guard.prepare("SELECT exe_name, display_name, icon_url FROM app_metadata")
    {
        if let Ok(m_rows) = m_stmt.query_map([], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Option<String>>(2)?,
            ))
        }) {
            for m in m_rows.flatten() {
                metadata_map.insert(m.0, (m.1, m.2));
            }
        }
    }

    let mut distracting_set: std::collections::HashSet<String> = std::collections::HashSet::new();
    if let Ok(mut d_stmt) = guard.prepare("SELECT name FROM distracting_items") {
        if let Ok(d_rows) = d_stmt.query_map([], |row| row.get::<_, String>(0)) {
            for r in d_rows.flatten() {
                distracting_set.insert(r);
            }
        }
    }

    let mut total_tracked_secs = 0;
    let mut productive_secs = 0;
    let mut neutral_secs = 0;
    let mut distracting_secs = 0;

    let mut apps: Vec<AppUsageSummary> = by_app
        .into_iter()
        .filter(|(exe_name, _)| !ignored_apps.contains(&exe_name.to_lowercase()))
        .map(|(exe_name, acc)| {
            let lower = exe_name.to_lowercase();
            let override_raw = classifications.get(&lower).copied();
            let override_val = match override_raw {
                Some(1) => Some(true),
                Some(0) => Some(false),
                _ => None,
            };
            let is_flagged_distracting = distracting_set.contains(&lower)
                || (!lower.ends_with(".exe")
                    && distracting_set
                        .iter()
                        .any(|d| !d.ends_with(".exe") && lower.ends_with(&format!(".{d}"))));

            let classification = match override_raw {
                Some(1) => "productive".to_string(),
                Some(0) => "distracting".to_string(),
                Some(2) => "neutral".to_string(),
                _ => {
                    if is_flagged_distracting
                        || acc.best_cat == "Distracted"
                        || acc.best_cat == "Gaming"
                    {
                        "distracting".to_string()
                    } else if is_builtin_productive(&lower) || acc.productive > 0 {
                        "productive".to_string()
                    } else if is_builtin_neutral(&lower) {
                        "neutral".to_string()
                    } else {
                        "neutral".to_string()
                    }
                }
            };

            let (prod, leis, dist) = match classification.as_str() {
                "productive" => (acc.total, 0, 0),
                "distracting" => (0, 0, acc.total),
                _ => (0, acc.leisure, 0),
            };

            total_tracked_secs += acc.total;
            match classification.as_str() {
                "productive" => productive_secs += acc.total,
                "distracting" => distracting_secs += acc.total,
                _ => neutral_secs += acc.total,
            }

            let meta = metadata_map.get(&lower);
            let is_website = !lower.ends_with(".exe") && lower.contains('.');
            let display_name = if is_website {
                Some(clean_website_display_name(&lower))
            } else {
                meta.map(|m| m.0.clone())
            };
            AppUsageSummary {
                display_name,
                icon_url: meta.and_then(|m| m.1.clone()),
                exe_name,
                total_secs: acc.total,
                productive_secs: prod,
                leisure_secs: leis,
                distracted_secs: dist,
                top_category: acc.best_cat,
                classification,
                is_productive_override: override_val,
            }
        })
        .collect();

    apps.sort_by(|a, b| b.total_secs.cmp(&a.total_secs));

    // Detect context-switching fragmentation in the last 20 minutes (today only)
    let fragmentation = if include_fragmentation {
        compute_recent_fragmentation(&guard, &metadata_map, &classifications)
    } else {
        None
    };

    Ok(TodayUsageReport {
        date,
        device_id: device_id.to_string(),
        total_tracked_secs,
        productive_secs,
        neutral_secs,
        distracting_secs,
        non_productive_secs: distracting_secs,
        fragmentation,
        apps,
    })
}

fn is_productive_exe(lower: &str, classifications: &HashMap<String, i64>) -> bool {
    match classifications.get(lower).copied() {
        Some(1) => true,
        Some(0) | Some(2) => false,
        _ => is_builtin_productive(lower),
    }
}

fn compute_recent_fragmentation(
    conn: &Connection,
    metadata_map: &HashMap<String, (String, Option<String>)>,
    classifications: &HashMap<String, i64>,
) -> Option<FragmentationInsight> {
    let cutoff = (chrono::Utc::now() - chrono::Duration::minutes(20)).to_rfc3339();
    let mut stmt = conn
        .prepare(
            "SELECT exe_name, timestamp FROM focus_events
             WHERE timestamp >= ?1 AND exe_name != ''
             ORDER BY id ASC",
        )
        .ok()?;
    let rows = stmt
        .query_map(params![cutoff], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
        })
        .ok()?;

    let mut events: Vec<(String, i64)> = Vec::new();
    for r in rows.flatten() {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(&r.1) {
            events.push((r.0.to_lowercase(), dt.timestamp()));
        }
    }
    if events.len() < 4 {
        return None;
    }

    // Find primary productive app in recent window
    let mut switches = 0usize;
    let mut longest_streak = 0i64;
    let mut prod_counts: HashMap<String, usize> = HashMap::new();

    for i in 0..events.len() {
        let (ref exe, ts) = events[i];
        if is_productive_exe(exe, classifications) {
            *prod_counts.entry(exe.clone()).or_insert(0) += 1;
            let next_ts = events
                .get(i + 1)
                .map(|e| e.1)
                .unwrap_or_else(|| chrono::Utc::now().timestamp());
            let dur = (next_ts - ts).max(0);
            if dur > longest_streak {
                longest_streak = dur;
            }
            if let Some((ref next_exe, _)) = events.get(i + 1) {
                if next_exe != exe && !is_productive_exe(next_exe, classifications) {
                    switches += 1;
                }
            }
        }
    }

    let primary_exe = prod_counts
        .into_iter()
        .max_by_key(|(_, c)| *c)
        .map(|(k, _)| k)?;

    if switches < 6 {
        return None;
    }

    let primary_app = metadata_map
        .get(&primary_exe)
        .map(|m| m.0.clone())
        .unwrap_or(primary_exe);

    Some(FragmentationInsight {
        primary_app,
        switches,
        longest_streak_secs: longest_streak,
    })
}

/// Sum total logged session seconds per lowercase task label.
pub fn get_logged_seconds_by_label(conn: &DbHandle) -> Result<HashMap<String, i64>> {
    let guard = conn.lock().unwrap();
    let mut stmt = guard.prepare(
        "SELECT lower(trim(label)), SUM(actual_secs)
         FROM sessions
         WHERE trim(label) != ''
         GROUP BY lower(trim(label))",
    )?;
    let rows = stmt.query_map([], |row| {
        Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
    })?;
    let mut out = HashMap::new();
    for r in rows.flatten() {
        out.insert(r.0, r.1);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mem_db() -> DbHandle {
        let conn = Connection::open_in_memory().unwrap();
        create_schema(&conn).unwrap();
        Arc::new(Mutex::new(conn))
    }

    #[test]
    fn close_session_keeps_valid_and_discards_short() {
        let db = mem_db();
        let short_id = insert_session(&db, "Building", "Short", 1500).unwrap();
        close_session(&db, short_id, 10).unwrap();

        let kept_id = insert_session(&db, "Building", "Real work", 1500).unwrap();
        close_session(&db, kept_id, 120).unwrap();

        let recent = list_recent_sessions(&db, 10).unwrap();
        assert_eq!(recent.len(), 1);
        assert_eq!(recent[0].id, kept_id);
        assert_eq!(recent[0].actual_secs, 120);
    }

    #[test]
    fn usage_deltas_roundtrip_and_normalize_distracting() {
        let db = mem_db();
        write_usage_deltas(
            &db,
            "dev-1",
            &[
                AppUsageDelta {
                    exe_name: "code.exe".into(),
                    intent_category: "Building".into(),
                    seconds: 120,
                    usage_date: None,
                },
                AppUsageDelta {
                    exe_name: "youtube.com".into(),
                    intent_category: "Unassigned".into(),
                    seconds: 45,
                    usage_date: None,
                },
            ],
        );
        seed_default_distracting_items(&db).unwrap();
        let rep = get_today_usage_report(&db, "dev-1").unwrap();
        assert_eq!(rep.productive_secs, 120);
        assert_eq!(rep.distracting_secs, 45);
        assert_eq!(
            normalize_distracting_name("https://www.Reddit.com/r/rust?foo=1"),
            "reddit.com"
        );
    }
}
