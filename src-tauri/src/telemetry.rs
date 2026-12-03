// telemetry.rs — Optional, anonymous Aptabase telemetry client
//
// Sends coarse, non-PII events (e.g. app_started, onboarding_completed, focus_session_started)
// only when `telemetry_enabled` is true and a real Aptabase App Key is configured.

use chrono::Utc;
use serde_json::{json, Value};
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use std::time::{SystemTime, UNIX_EPOCH};

pub const APTABASE_APP_KEY: &str = "A-US-0841324951";

#[derive(Clone)]
pub struct TelemetryClient {
    enabled: Arc<AtomicBool>,
    session_id: String,
    http: reqwest::Client,
}

impl TelemetryClient {
    pub fn new(enabled: Arc<AtomicBool>) -> Self {
        Self {
            enabled,
            session_id: generate_session_id(),
            http: reqwest::Client::new(),
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, val: bool) {
        self.enabled.store(val, Ordering::Relaxed);
    }

    /// Fire-and-forget anonymous event to Aptabase.
    pub fn track(&self, event_name: &str, props: Option<Value>) {
        if !self.is_enabled() {
            return;
        }
        if APTABASE_APP_KEY.is_empty() {
            return;
        }

        let Some(endpoint) = aptabase_endpoint(APTABASE_APP_KEY) else {
            return;
        };

        let mut payload = json!({
            "timestamp": Utc::now().to_rfc3339(),
            "sessionId": self.session_id,
            "eventName": event_name,
            "systemProps": {
                "isDebug": cfg!(debug_assertions),
                "osName": os_name(),
                "osVersion": "",
                "locale": "en-US",
                "appVersion": env!("CARGO_PKG_VERSION"),
                "appBuildNumber": env!("CARGO_PKG_VERSION"),
                "sdkVersion": "oneday-rust@0.1.0"
            }
        });

        if let Some(p) = props {
            if p.is_object() {
                payload["props"] = p;
            }
        }

        let http = self.http.clone();
        tauri::async_runtime::spawn(async move {
            let _ = http
                .post(endpoint)
                .header("App-Key", APTABASE_APP_KEY)
                .json(&payload)
                .send()
                .await;
        });
    }
}

fn aptabase_endpoint(app_key: &str) -> Option<&'static str> {
    if app_key.starts_with("A-US-") {
        Some("https://us.aptabase.com/api/v0/event")
    } else if app_key.starts_with("A-EU-") {
        Some("https://eu.aptabase.com/api/v0/event")
    } else if app_key.starts_with("A-DEV-") {
        Some("http://localhost:3000/api/v0/event")
    } else {
        None
    }
}

fn os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "Windows"
    } else if cfg!(target_os = "macos") {
        "macOS"
    } else {
        "Linux"
    }
}

fn generate_session_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut hasher = DefaultHasher::new();
    nanos.hash(&mut hasher);
    std::process::id().hash(&mut hasher);
    let h1 = hasher.finish();
    (h1 ^ nanos as u64).hash(&mut hasher);
    let h2 = hasher.finish();
    format!("{h1:016x}{h2:016x}")
}
