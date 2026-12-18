// mobile_sync.rs — Localhost / LAN-only HTTP sync server for the Android companion app.
// Binds to 0.0.0.0:47322 so both USB (`adb reverse tcp:47322 tcp:47322` -> 127.0.0.1:47322)
// and same-Wi-Fi LAN (`http://<desktop-ip>:47322`) work with zero external servers.

use crate::db::{
    get_today_usage_report, list_daily_todos, upsert_phone_usage_batch, DbHandle,
    PhoneAppUsageInput,
};
use serde::Deserialize;
use std::net::UdpSocket;
use std::time::Duration;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, UdpSocket as TokioUdpSocket};

pub const MOBILE_SYNC_PORT: u16 = 47322;
pub const MOBILE_DISCOVERY_PORT: u16 = 47323;

#[derive(Debug, Deserialize)]
struct MobileSyncPayload {
    #[serde(default)]
    device_id: String,
    #[serde(default)]
    device_name: String,
    date: String,
    #[serde(default)]
    apps: Vec<PhoneAppUsageInput>,
}

/// Discover the primary local LAN IPv4 address without sending any network traffic.
pub fn get_local_lan_ip() -> Option<String> {
    let socket = UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("8.8.8.8:80").ok()?;
    let addr = socket.local_addr().ok()?;
    Some(addr.ip().to_string())
}

pub fn spawn_mobile_sync_server(app: AppHandle, db: DbHandle, device_id: String) {
    // Spawn UDP LAN discovery responder on 0.0.0.0:47323
    tauri::async_runtime::spawn(async move {
        let addr = format!("0.0.0.0:{}", MOBILE_DISCOVERY_PORT);
        let Ok(udp) = TokioUdpSocket::bind(&addr).await else {
            eprintln!("OneDay: could not bind UDP discovery on {}", addr);
            return;
        };
        let _ = udp.set_broadcast(true);
        let mut buf = [0u8; 256];
        loop {
            let Ok((len, peer)) = udp.recv_from(&mut buf).await else {
                continue;
            };
            let msg = std::str::from_utf8(&buf[..len]).unwrap_or("").trim();
            if msg == "ONEDAY_DISCOVER" {
                let host_name = std::env::var("COMPUTERNAME")
                    .or_else(|_| std::env::var("HOSTNAME"))
                    .unwrap_or_else(|_| "Desktop".to_string());
                let reply = serde_json::json!({
                    "app": "One Day",
                    "port": MOBILE_SYNC_PORT,
                    "lan_ip": get_local_lan_ip(),
                    "device_name": host_name,
                })
                .to_string();
                let _ = udp.send_to(reply.as_bytes(), peer).await;
            }
        }
    });

    let addr = format!("0.0.0.0:{}", MOBILE_SYNC_PORT);
    tauri::async_runtime::spawn(async move {
        let Ok(listener) = TcpListener::bind(&addr).await else {
            eprintln!("OneDay: could not bind mobile sync listener on {}", addr);
            return;
        };

        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                continue;
            };
            let app_clone = app.clone();
            let db_clone = db.clone();
            let desktop_device_id = device_id.clone();

            tauri::async_runtime::spawn(async move {
                let mut buf = Vec::with_capacity(8192);
                let mut tmp = [0u8; 4096];

                let read_result = tokio::time::timeout(Duration::from_secs(4), async {
                    loop {
                        let n = socket.read(&mut tmp).await?;
                        if n == 0 {
                            break;
                        }
                        buf.extend_from_slice(&tmp[..n]);
                        if let Some(hdr_end) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                            let hdr_str = String::from_utf8_lossy(&buf[..hdr_end]);
                            let content_len = hdr_str
                                .lines()
                                .find_map(|l| {
                                    let (k, v) = l.split_once(':')?;
                                    if k.trim().eq_ignore_ascii_case("content-length") {
                                        v.trim().parse::<usize>().ok()
                                    } else {
                                        None
                                    }
                                })
                                .unwrap_or(0);
                            if buf.len() >= hdr_end + 4 + content_len {
                                break;
                            }
                        }
                        if buf.len() > 512 * 1024 {
                            break;
                        }
                    }
                    Ok::<(), std::io::Error>(())
                })
                .await;

                if read_result.is_err() {
                    return;
                }

                let req_str = String::from_utf8_lossy(&buf);
                let Some(hdr_end) = req_str.find("\r\n\r\n") else {
                    return;
                };
                let headers = &req_str[..hdr_end];
                let body = req_str[hdr_end + 4..].trim();
                let first_line = headers.lines().next().unwrap_or("");
                let mut parts = first_line.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("");

                let (status, json_body) = match (method, path) {
                    ("GET", "/api/mobile/ping") => (
                        "200 OK",
                        r#"{"ok":true,"app":"One Day","local_only":true}"#.to_string(),
                    ),
                    ("GET", "/api/mobile/desktop-usage") => {
                        let desktop_usage =
                            get_today_usage_report(&db_clone, &desktop_device_id).ok();
                        let daily_todos = list_daily_todos(&db_clone).unwrap_or_default();
                        let payload = serde_json::json!({
                            "ok": true,
                            "desktop_usage": desktop_usage,
                            "daily_todos": daily_todos,
                        });
                        ("200 OK", payload.to_string())
                    }
                    ("POST", "/api/mobile/sync") => {
                        match serde_json::from_str::<MobileSyncPayload>(body) {
                            Ok(payload) => {
                                if let Err(e) = upsert_phone_usage_batch(
                                    &db_clone,
                                    &payload.device_id,
                                    &payload.device_name,
                                    &payload.date,
                                    &payload.apps,
                                ) {
                                    (
                                        "500 Internal Server Error",
                                        serde_json::json!({ "ok": false, "error": e.to_string() })
                                            .to_string(),
                                    )
                                } else {
                                    let _ = app_clone.emit("phone-usage-updated", ());
                                    let desktop_usage =
                                        get_today_usage_report(&db_clone, &desktop_device_id)
                                            .ok();
                                    let daily_todos =
                                        list_daily_todos(&db_clone).unwrap_or_default();
                                    (
                                        "200 OK",
                                        serde_json::json!({
                                            "ok": true,
                                            "desktop_usage": desktop_usage,
                                            "daily_todos": daily_todos,
                                        })
                                        .to_string(),
                                    )
                                }
                            }
                            Err(e) => (
                                "400 Bad Request",
                                serde_json::json!({ "ok": false, "error": e.to_string() })
                                    .to_string(),
                            ),
                        }
                    }
                    _ => (
                        "404 Not Found",
                        r#"{"ok":false,"error":"Not found"}"#.to_string(),
                    ),
                };

                let response = format!(
                    "HTTP/1.1 {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                    status,
                    json_body.len(),
                    json_body
                );
                let _ = socket.write_all(response.as_bytes()).await;
            });
        }
    });
}
