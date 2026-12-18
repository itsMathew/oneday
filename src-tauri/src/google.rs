// google.rs — Client for the separate Hono Google OAuth + Tasks & Calendar backend

use crate::db::{delete_setting, get_setting, set_setting, DbHandle};
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

// Hosted Cloudflare Worker URL used in production builds.
// Override at compile time with ONEDAY_BACKEND_URL or at runtime in dev builds.
const HOSTED_BACKEND_URL: &str = match option_env!("ONEDAY_BACKEND_URL") {
    Some(url) => url,
    None => "https://oneday-backend.mathew2103.workers.dev",
};

const KEY_BACKEND_URL: &str = "google_backend_url";
const KEY_SESSION_TOKEN: &str = "google_session_token";
const KEY_USER_EMAIL: &str = "google_user_email";

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoogleStatus {
    pub connected: bool,
    pub backend_url: String,
    pub user_email: Option<String>,
    pub is_dev: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct UpcomingItem {
    pub id: String,
    pub source: String, // "task" | "calendar" | "local"
    pub title: String,
    pub when_label: String,
    pub notes: String,
    pub suggested_category: String,
    #[serde(default)]
    pub logged_secs: i64,
}

#[derive(Debug, Deserialize)]
struct BackendUpcomingItem {
    id: String,
    source: String,
    title: String,
    when_label: String,
    #[serde(default)]
    when_iso: Option<String>,
    notes: String,
    suggested_category: String,
    #[serde(default)]
    logged_secs: i64,
}

#[derive(Debug, Deserialize)]
struct UpcomingResponse {
    items: Vec<BackendUpcomingItem>,
}

fn format_local_when_label(when_iso: Option<&str>, fallback: &str) -> String {
    let Some(raw) = when_iso.map(str::trim).filter(|s| !s.is_empty()) else {
        return fallback.to_string();
    };
    if raw.contains('T') {
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(raw) {
            let local = dt.with_timezone(&chrono::Local);
            return local
                .format("%b %d, %I:%M %p")
                .to_string()
                .replace(" 0", " ");
        }
    }
    if let Ok(d) = chrono::NaiveDate::parse_from_str(raw.get(..10).unwrap_or(raw), "%Y-%m-%d") {
        return d.format("%b %d").to_string().replace(" 0", " ");
    }
    fallback.to_string()
}

fn resolve_backend_url(db: &DbHandle) -> Result<String> {
    if cfg!(debug_assertions) {
        if let Ok(env_url) = std::env::var("ONEDAY_BACKEND_URL") {
            let trimmed = env_url.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }
        if let Some(db_url) = get_setting(db, KEY_BACKEND_URL)? {
            let trimmed = db_url.trim().trim_end_matches('/');
            if !trimmed.is_empty() {
                return Ok(trimmed.to_string());
            }
        }
    }

    Ok(HOSTED_BACKEND_URL.trim().trim_end_matches('/').to_string())
}

pub fn get_status(db: &DbHandle) -> Result<GoogleStatus> {
    let backend_url = resolve_backend_url(db)?;
    let session_token = get_setting(db, KEY_SESSION_TOKEN)?;
    let user_email = get_setting(db, KEY_USER_EMAIL)?;
    let connected = session_token.is_some();

    Ok(GoogleStatus {
        connected,
        backend_url,
        user_email,
        is_dev: cfg!(debug_assertions),
    })
}

pub fn save_backend_url(db: &DbHandle, backend_url: &str) -> Result<()> {
    if !cfg!(debug_assertions) {
        return Ok(());
    }
    let trimmed = backend_url.trim().trim_end_matches('/');
    if trimmed.is_empty() {
        delete_setting(db, KEY_BACKEND_URL)?;
    } else {
        set_setting(db, KEY_BACKEND_URL, trimmed)?;
    }
    // Clear existing session so user signs in against the newly selected backend
    let _ = delete_setting(db, KEY_SESSION_TOKEN);
    let _ = delete_setting(db, KEY_USER_EMAIL);
    Ok(())
}

pub async fn disconnect(db: DbHandle) -> Result<()> {
    let backend_url = resolve_backend_url(&db)?;
    if let Some(token) = get_setting(&db, KEY_SESSION_TOKEN)? {
        let http = reqwest::Client::new();
        let _ = http
            .post(format!("{}/auth/logout", backend_url))
            .bearer_auth(token)
            .send()
            .await;
    }
    delete_setting(&db, KEY_SESSION_TOKEN)?;
    delete_setting(&db, KEY_USER_EMAIL)?;
    Ok(())
}

pub fn open_browser(url: &str) -> Result<()> {
    #[cfg(target_os = "windows")]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .context("Failed to launch browser for Google OAuth")?;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = url;
    }
    Ok(())
}

/// Start Google sign-in via the separate Hono backend and wait for the loopback callback.
pub async fn connect_oauth(db: DbHandle) -> Result<GoogleStatus> {
    let backend_url = resolve_backend_url(&db)?;

    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .context("Failed to bind local OAuth callback port")?;
    let port = listener.local_addr()?.port();

    let mut start_url = url::Url::parse(&format!("{}/auth/google/start", backend_url))
        .context("Invalid backend URL")?;
    start_url
        .query_pairs_mut()
        .append_pair("callback_port", &port.to_string());

    open_browser(start_url.as_str())?;

    // Wait up to 3 minutes for the Hono backend to redirect back with session_token
    let (session_token, email) = tokio::time::timeout(std::time::Duration::from_secs(180), async {
        loop {
            let (mut socket, _) = listener.accept().await?;
            let mut buf = [0u8; 4096];
            let n = socket.read(&mut buf).await?;
            let req_str = String::from_utf8_lossy(&buf[..n]);

            let first_line = req_str.lines().next().unwrap_or("");
            let path = first_line.split_whitespace().nth(1).unwrap_or("/");

            if path.starts_with("/callback") {
                let parsed = url::Url::parse(&format!("http://127.0.0.1{}", path))?;
                let mut session_token: Option<String> = None;
                let mut email: Option<String> = None;
                let mut err_msg: Option<String> = None;

                for (k, v) in parsed.query_pairs() {
                    if k == "session_token" {
                        session_token = Some(v.into_owned());
                    } else if k == "email" {
                        email = Some(v.into_owned());
                    } else if k == "error" {
                        err_msg = Some(v.into_owned());
                    }
                }

                let html = if session_token.is_some() {
                    "<html><body style='font-family:sans-serif;background:#FAF7F2;color:#221E19;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;'><div style='text-align:center'><h2>Connected to OneDay</h2><p>You can close this tab and return to the app.</p></div></body></html>"
                } else {
                    "<html><body style='font-family:sans-serif;background:#FAF7F2;color:#221E19;display:flex;align-items:center;justify-content:center;height:100vh;margin:0;'><div style='text-align:center'><h2>Authorization failed</h2><p>You can close this tab and try again.</p></div></body></html>"
                };

                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    html.len(),
                    html
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;

                if let Some(e) = err_msg {
                    return Err(anyhow!("Google OAuth error: {}", e));
                }
                if let Some(tok) = session_token {
                    return Ok((tok, email));
                }
                return Err(anyhow!("Missing session_token in callback"));
            } else {
                let _ = socket
                    .write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n")
                    .await;
            }
        }
    })
    .await
    .map_err(|_| anyhow!("Timed out waiting for Google sign-in"))??;

    set_setting(&db, KEY_SESSION_TOKEN, &session_token)?;
    if let Some(em) = email {
        set_setting(&db, KEY_USER_EMAIL, &em)?;
    }

    get_status(&db)
}

/// Fetch pending Google Tasks and upcoming Google Calendar events via the Hono backend.
pub async fn fetch_upcoming_items(db: &DbHandle) -> Result<Vec<UpcomingItem>> {
    let backend_url = resolve_backend_url(db)?;
    let session_token = get_setting(db, KEY_SESSION_TOKEN)?
        .ok_or_else(|| anyhow!("Not connected to Google"))?;

    let http = reqwest::Client::new();
    let resp = http
        .get(format!("{}/api/upcoming", backend_url))
        .bearer_auth(session_token)
        .send()
        .await
        .with_context(|| format!("Failed to reach Hono backend at {}", backend_url))?;

    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        let _ = delete_setting(db, KEY_SESSION_TOKEN);
        let _ = delete_setting(db, KEY_USER_EMAIL);
        return Err(anyhow!("Session expired on backend. Please reconnect Google."));
    }

    if !resp.status().is_success() {
        let txt = resp.text().await.unwrap_or_default();
        return Err(anyhow!("Backend error: {}", txt));
    }

    let parsed = resp
        .json::<UpcomingResponse>()
        .await
        .context("Invalid response from Hono backend")?;

    Ok(parsed
        .items
        .into_iter()
        .map(|item| UpcomingItem {
            id: item.id,
            source: item.source,
            title: item.title,
            when_label: format_local_when_label(item.when_iso.as_deref(), &item.when_label),
            notes: item.notes,
            suggested_category: item.suggested_category,
            logged_secs: item.logged_secs,
        })
        .collect())
}
