// browser_listener.rs — Localhost-only HTTP receiver for Chrome/Firefox/Zen extension
// Binds to 127.0.0.1:47321 so browser activity stays strictly local.

use serde::Deserialize;
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;
use tokio::sync::mpsc;

const LISTEN_ADDR: &str = "127.0.0.1:47321";

#[derive(Debug, Clone, Deserialize)]
#[allow(dead_code)]
pub struct BrowserActivity {
    pub domain: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub favicon_url: String,
    #[serde(default)]
    pub browser: String,
    #[serde(default)]
    pub is_active: Option<bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OfflineBrowserItem {
    pub date: String,
    pub domain: String,
    pub seconds: i64,
}

#[derive(Debug, Clone, Deserialize)]
struct OfflineBrowserBatch {
    items: Vec<OfflineBrowserItem>,
}

#[derive(Debug, Clone)]
pub enum BrowserMessage {
    Live(BrowserActivity),
    OfflineBatch(Vec<OfflineBrowserItem>),
}

fn extract_header<'a>(headers: &'a str, name: &str) -> Option<&'a str> {
    let target = name.to_ascii_lowercase();
    for line in headers.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().to_ascii_lowercase() == target {
                return Some(v.trim());
            }
        }
    }
    None
}

fn cors_headers(origin: Option<&str>) -> String {
    let allow_origin = origin.filter(|o| !o.is_empty()).unwrap_or("*");
    format!(
        "Access-Control-Allow-Origin: {}\r\n\
         Vary: Origin\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type, Authorization\r\n\
         Access-Control-Allow-Private-Network: true\r\n\
         Access-Control-Max-Age: 86400\r\n",
        allow_origin
    )
}

pub fn spawn_browser_listener(
    pending_close_domain: Arc<Mutex<Option<String>>>,
) -> mpsc::Receiver<BrowserMessage> {
    let (tx, rx) = mpsc::channel::<BrowserMessage>(128);

    tauri::async_runtime::spawn(async move {
        let Ok(listener) = TcpListener::bind(LISTEN_ADDR).await else {
            eprintln!("One Day: could not bind browser listener on {}", LISTEN_ADDR);
            return;
        };

        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                continue;
            };
            let tx_clone = tx.clone();
            let close_slot = pending_close_domain.clone();

            tauri::async_runtime::spawn(async move {
                let mut buf = Vec::with_capacity(4096);
                let mut tmp = [0u8; 4096];

                // Read until we have the full headers
                let header_end = loop {
                    let Ok(n) = socket.read(&mut tmp).await else {
                        return;
                    };
                    if n == 0 {
                        return;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                    if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
                        break pos + 4;
                    }
                    if buf.len() > 32768 {
                        return;
                    }
                };

                let headers_str = String::from_utf8_lossy(&buf[..header_end]).to_string();
                let first_line = headers_str.lines().next().unwrap_or("");
                let mut parts = first_line.split_whitespace();
                let method = parts.next().unwrap_or("");
                let path = parts.next().unwrap_or("");
                let origin = extract_header(&headers_str, "Origin");
                let cors = cors_headers(origin);

                // Read remaining body bytes if Content-Length is specified
                let content_length: usize = extract_header(&headers_str, "Content-Length")
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(0)
                    .min(65536);

                while buf.len() < header_end + content_length {
                    let Ok(n) = socket.read(&mut tmp).await else {
                        break;
                    };
                    if n == 0 {
                        break;
                    }
                    buf.extend_from_slice(&tmp[..n]);
                }

                // Handle CORS preflight
                if method == "OPTIONS" {
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\n{}Content-Length: 0\r\nConnection: close\r\n\r\n",
                        cors
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.shutdown().await;
                    return;
                }

                if method == "GET" && path == "/api/health" {
                    let close_dom = close_slot.lock().unwrap().take();
                    let body = if let Some(dom) = close_dom {
                        serde_json::json!({ "ok": true, "app": "One Day", "close_domain": dom })
                            .to_string()
                    } else {
                        r#"{"ok":true,"app":"One Day"}"#.to_string()
                    };
                    let resp = format!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                        cors,
                        body.len(),
                        body
                    );
                    let _ = socket.write_all(resp.as_bytes()).await;
                    let _ = socket.shutdown().await;
                    return;
                }

                if method == "POST" && path == "/api/browser-activity" {
                    let body_slice = &buf[header_end..buf.len().min(header_end + content_length)];
                    let body_str = String::from_utf8_lossy(body_slice).trim().to_string();

                    if let Ok(activity) = serde_json::from_str::<BrowserActivity>(&body_str) {
                        let _ = tx_clone.send(BrowserMessage::Live(activity)).await;
                        let close_dom = close_slot.lock().unwrap().take();
                        let ok_body = if let Some(dom) = close_dom {
                            serde_json::json!({ "ok": true, "close_domain": dom }).to_string()
                        } else {
                            r#"{"ok":true}"#.to_string()
                        };
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                            cors,
                            ok_body.len(),
                            ok_body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else {
                        let err_body = r#"{"ok":false,"error":"invalid json"}"#;
                        let resp = format!(
                            "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                            cors,
                            err_body.len(),
                            err_body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    }
                    let _ = socket.shutdown().await;
                    return;
                }

                if method == "POST" && path == "/api/browser-activity/batch" {
                    let body_slice = &buf[header_end..buf.len().min(header_end + content_length)];
                    let body_str = String::from_utf8_lossy(body_slice).trim().to_string();

                    if let Ok(batch) = serde_json::from_str::<OfflineBrowserBatch>(&body_str) {
                        let _ = tx_clone
                            .send(BrowserMessage::OfflineBatch(batch.items))
                            .await;
                        let ok_body = r#"{"ok":true}"#;
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                            cors,
                            ok_body.len(),
                            ok_body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    } else {
                        let err_body = r#"{"ok":false,"error":"invalid batch json"}"#;
                        let resp = format!(
                            "HTTP/1.1 400 Bad Request\r\nContent-Type: application/json\r\n{}Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                            cors,
                            err_body.len(),
                            err_body
                        );
                        let _ = socket.write_all(resp.as_bytes()).await;
                    }
                    let _ = socket.shutdown().await;
                    return;
                }

                let resp = format!(
                    "HTTP/1.1 404 Not Found\r\n{}Content-Length: 0\r\nConnection: close\r\n\r\n",
                    cors
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                let _ = socket.shutdown().await;
            });
        }
    });

    rx
}
