use crate::types::{
    AppState, IncomingOfferEvent, IncomingOfferPayload, IncomingTextPayload, ManifestFile,
    ManifestResponse, PendingOffer, TransferProgress,
};
use axum::{
    body::Body,
    extract::{Path as AxumPath, Query, State},
    http::{header, HeaderMap, StatusCode},
    response::{Html, IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use futures_util::StreamExt;
use std::collections::HashMap;
use std::net::SocketAddr;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tauri::{AppHandle, Emitter};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::sync::oneshot;
use tower_http::cors::CorsLayer;

const CHUNK_SIZE: usize = 64 * 1024; // 64 KB chunks

#[derive(Clone)]
struct HttpCtx {
    app: AppHandle,
    state: Arc<AppState>,
}

pub async fn start_http_server(
    app: AppHandle,
    state: Arc<AppState>,
) -> Result<oneshot::Sender<()>, String> {
    let (tx, rx) = oneshot::channel::<()>();
    let port = state.port;
    let addr: SocketAddr = format!("0.0.0.0:{}", port)
        .parse()
        .map_err(|e| format!("Invalid bind address: {}", e))?;

    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("Failed to bind HTTP server on port {}: {}", port, e))?;

    let ctx = HttpCtx {
        app: app.clone(),
        state: state.clone(),
    };

    let router = Router::new()
        .route("/", get(handle_index))
        .route("/manifest.json", get(handle_manifest))
        .route("/offer", post(handle_offer))
        .route("/text", post(handle_text))
        .route("/*file_path", get(handle_file_download))
        .layer(CorsLayer::permissive())
        .with_state(ctx);

    tokio::spawn(async move {
        let _ = axum::serve(listener, router)
            .with_graceful_shutdown(async move {
                let _ = rx.await;
            })
            .await;
    });

    Ok(tx)
}

async fn is_authorized(
    state: &AppState,
    query: &HashMap<String, String>,
    headers: &HeaderMap,
) -> bool {
    if !*state.pin_required.read().await {
        return true;
    }
    let expected_token = state.token.read().await.clone();
    let expected_pin = state.pin.read().await.clone();

    if let Some(t) = query.get("token") {
        if t == &expected_token {
            return true;
        }
    }
    if let Some(p) = query.get("pin") {
        if p == &expected_pin {
            return true;
        }
    }
    if let Some(auth_val) = headers.get("x-frog-pin").and_then(|v| v.to_str().ok()) {
        if auth_val == expected_pin || auth_val == expected_token {
            return true;
        }
    }
    if let Some(auth_val) = headers.get(header::AUTHORIZATION).and_then(|v| v.to_str().ok()) {
        let stripped = auth_val.strip_prefix("Bearer ").unwrap_or(auth_val);
        if stripped == expected_token || stripped == expected_pin {
            return true;
        }
    }
    false
}

async fn handle_index(
    State(ctx): State<HttpCtx>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    let device_name = ctx.state.device_name.read().await.clone();
    let authorized = is_authorized(&ctx.state, &query, &headers).await;
    let pin_required = *ctx.state.pin_required.read().await;

    if pin_required && !authorized {
        let html = render_pin_prompt_html(&device_name);
        return (StatusCode::UNAUTHORIZED, Html(html)).into_response();
    }

    let files = ctx.state.shared_files.read().await.clone();
    let shared_text = ctx.state.shared_text.read().await.clone();
    let token_qs = if pin_required {
        if let Some(t) = query.get("token") {
            format!("?token={}", urlencoding::encode(t))
        } else if let Some(p) = query.get("pin") {
            format!("?pin={}", urlencoding::encode(p))
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    let html = render_index_html(&device_name, &files, shared_text.as_deref(), &token_qs);
    (StatusCode::OK, Html(html)).into_response()
}

async fn handle_manifest(
    State(ctx): State<HttpCtx>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    if !is_authorized(&ctx.state, &query, &headers).await {
        return (
            StatusCode::UNAUTHORIZED,
            Json(serde_json::json!({ "error": "PIN or token required" })),
        )
            .into_response();
    }

    let files = ctx.state.shared_files.read().await.clone();
    let total_size: u64 = files.iter().map(|f| f.size).sum();
    let manifest_files: Vec<ManifestFile> = files
        .into_iter()
        .map(|f| ManifestFile {
            rel_path: f.rel_path,
            name: f.name,
            size: f.size,
            mime_type: f.mime_type,
        })
        .collect();

    let resp = ManifestResponse {
        device_name: ctx.state.device_name.read().await.clone(),
        os: crate::types::current_os_name().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        total_size,
        file_count: manifest_files.len(),
        files: manifest_files,
        shared_text: ctx.state.shared_text.read().await.clone(),
        pin_required: *ctx.state.pin_required.read().await,
    };

    (StatusCode::OK, Json(resp)).into_response()
}

async fn handle_file_download(
    State(ctx): State<HttpCtx>,
    AxumPath(raw_path): AxumPath<String>,
    Query(query): Query<HashMap<String, String>>,
    headers: HeaderMap,
) -> Response {
    if !is_authorized(&ctx.state, &query, &headers).await {
        return (StatusCode::UNAUTHORIZED, "PIN or token required").into_response();
    }

    let decoded = percent_encoding::percent_decode_str(&raw_path)
        .decode_utf8_lossy()
        .to_string();

    if !is_safe_rel_path(&decoded) {
        return (StatusCode::FORBIDDEN, "Invalid file path").into_response();
    }

    let entry = {
        let files = ctx.state.shared_files.read().await;
        files
            .iter()
            .find(|f| f.rel_path == decoded || f.rel_path == decoded.trim_start_matches('/'))
            .cloned()
    };

    let Some(file_entry) = entry else {
        return (StatusCode::NOT_FOUND, "File not found").into_response();
    };

    let file = match tokio::fs::File::open(&file_entry.abs_path).await {
        Ok(f) => f,
        Err(_) => return (StatusCode::NOT_FOUND, "Unable to open file").into_response(),
    };

    let total_bytes = file_entry.size;
    let file_name = file_entry.name.clone();
    let transfer_id = uuid::Uuid::new_v4().to_string();
    let app = ctx.app.clone();
    let mime = file_entry.mime_type.clone();

    let stream = futures_util::stream::unfold(
        (file, 0u64, Instant::now(), Instant::now()),
        move |(mut f, mut sent, start, mut last_emit)| {
            let app = app.clone();
            let tid = transfer_id.clone();
            let fname = file_name.clone();
            async move {
                let mut buf = vec![0u8; CHUNK_SIZE];
                match f.read(&mut buf).await {
                    Ok(0) => {
                        let elapsed = start.elapsed().as_secs_f64().max(0.001);
                        let _ = app.emit(
                            "transfer-progress",
                            TransferProgress {
                                transfer_id: tid,
                                direction: "send".to_string(),
                                file_name: fname,
                                bytes_transferred: sent,
                                total_bytes,
                                percent: 100.0,
                                speed_mb_s: (sent as f64 / 1_048_576.0) / elapsed,
                                done: true,
                            },
                        );
                        None
                    }
                    Ok(n) => {
                        sent += n as u64;
                        buf.truncate(n);
                        if last_emit.elapsed().as_millis() > 120 || sent == total_bytes {
                            let elapsed = start.elapsed().as_secs_f64().max(0.001);
                            let pct = if total_bytes > 0 {
                                (sent as f64 / total_bytes as f64) * 100.0
                            } else {
                                100.0
                            };
                            let _ = app.emit(
                                "transfer-progress",
                                TransferProgress {
                                    transfer_id: tid,
                                    direction: "send".to_string(),
                                    file_name: fname,
                                    bytes_transferred: sent,
                                    total_bytes,
                                    percent: pct,
                                    speed_mb_s: (sent as f64 / 1_048_576.0) / elapsed,
                                    done: sent == total_bytes,
                                },
                            );
                            last_emit = Instant::now();
                        }
                        Some((Ok::<bytes::Bytes, std::io::Error>(bytes::Bytes::from(buf)), (f, sent, start, last_emit)))
                    }
                    Err(e) => Some((Err(e), (f, sent, start, last_emit))),
                }
            }
        },
    );

    let body = Body::from_stream(stream);
    let safe_disposition = format!(
        "attachment; filename=\"{}\"",
        file_entry.name.replace('"', "_")
    );

    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, mime)
        .header(header::CONTENT_LENGTH, total_bytes)
        .header(header::CONTENT_DISPOSITION, safe_disposition)
        .body(body)
        .unwrap_or_else(|_| (StatusCode::INTERNAL_SERVER_ERROR, "Response error").into_response())
}

/// AirDrop-style push offer endpoint.
/// Holds the request open until the user clicks Accept or Decline in the frontend.
async fn handle_offer(
    State(ctx): State<HttpCtx>,
    Json(payload): Json<IncomingOfferPayload>,
) -> Response {
    let transfer_id = payload
        .transfer_id
        .unwrap_or_else(|| uuid::Uuid::new_v4().to_string());

    let event_payload = IncomingOfferEvent {
        transfer_id: transfer_id.clone(),
        sender_name: payload.sender_name.clone(),
        sender_os: payload.sender_os.clone(),
        sender_url: payload.sender_url.clone(),
        total_size: payload.total_size,
        files: payload.files.clone(),
    };

    let (tx, rx) = oneshot::channel::<bool>();
    {
        let mut offers = ctx.state.pending_offers.write().await;
        offers.insert(
            transfer_id.clone(),
            PendingOffer {
                responder: tx,
                payload: event_payload.clone(),
            },
        );
    }

    let _ = ctx.app.emit("incoming-offer", event_payload.clone());

    // Best-effort native notification
    #[allow(unused_imports)]
    {
        use tauri_plugin_notification::NotificationExt;
        let _ = ctx
            .app
            .notification()
            .builder()
            .title("Wifi File Frog — Incoming Transfer")
            .body(format!(
                "{} wants to send {} file(s).",
                payload.sender_name,
                payload.files.len()
            ))
            .show();
    }

    // Wait up to 90 seconds for user decision
    let accepted = match tokio::time::timeout(std::time::Duration::from_secs(90), rx).await {
        Ok(Ok(decision)) => decision,
        _ => {
            ctx.state.pending_offers.write().await.remove(&transfer_id);
            false
        }
    };

    if accepted {
        // If sender provided a sender_url, download files right away in background
        if let Some(sender_url) = payload.sender_url.clone() {
            let app_dl = ctx.app.clone();
            let state_dl = ctx.state.clone();
            let token = payload.pin_token.clone();
            tokio::spawn(async move {
                let _ = download_from_url_impl(app_dl, state_dl, sender_url, token).await;
            });
        }

        (
            StatusCode::OK,
            Json(serde_json::json!({ "accepted": true, "transfer_id": transfer_id })),
        )
            .into_response()
    } else {
        (
            StatusCode::OK,
            Json(serde_json::json!({ "accepted": false, "transfer_id": transfer_id })),
        )
            .into_response()
    }
}

/// Text, Link & Clipboard Drop endpoint.
async fn handle_text(
    State(ctx): State<HttpCtx>,
    Json(payload): Json<IncomingTextPayload>,
) -> Response {
    let _ = ctx.app.emit("incoming-text", &payload);

    {
        use tauri_plugin_notification::NotificationExt;
        let preview: String = payload.content.chars().take(80).collect();
        let _ = ctx
            .app
            .notification()
            .builder()
            .title(format!("Message from {}", payload.sender_name))
            .body(preview)
            .show();
    }

    (
        StatusCode::OK,
        Json(serde_json::json!({ "received": true })),
    )
        .into_response()
}

pub fn is_safe_rel_path(rel_path: &str) -> bool {
    if rel_path.contains('\0') || rel_path.contains('\\') {
        return false;
    }
    let path = Path::new(rel_path);
    for comp in path.components() {
        match comp {
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return false,
            _ => {}
        }
    }
    true
}

/// Download all files listed in `<base_url>/manifest.json` into the receiver's save folder.
pub async fn download_from_url_impl(
    app: AppHandle,
    state: Arc<AppState>,
    base_url: String,
    pin_or_token: Option<String>,
) -> Result<usize, String> {
    let clean_base = base_url.trim().trim_end_matches('/').to_string();
    if !clean_base.starts_with("http://") && !clean_base.starts_with("https://") {
        return Err("URL must start with http:// or https://".to_string());
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(300))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let manifest_url = format!("{}/manifest.json", clean_base);
    let mut req = client.get(&manifest_url);
    if let Some(ref auth) = pin_or_token {
        if !auth.trim().is_empty() {
            req = req.header("x-frog-pin", auth.trim());
        }
    }

    let resp = req
        .send()
        .await
        .map_err(|e| format!("Failed to fetch manifest from {}: {}", manifest_url, e))?;

    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err("PIN required or incorrect. Please enter the 4-digit PIN.".to_string());
    }
    if !resp.status().is_success() {
        return Err(format!("Server returned HTTP {}", resp.status()));
    }

    let manifest: ManifestResponse = resp
        .json()
        .await
        .map_err(|e| format!("Invalid manifest JSON: {}", e))?;

    // If shared text is included, emit it too
    if let Some(text) = manifest.shared_text.clone() {
        if !text.trim().is_empty() {
            let is_url = text.trim().starts_with("http://") || text.trim().starts_with("https://");
            let _ = app.emit(
                "incoming-text",
                IncomingTextPayload {
                    sender_name: manifest.device_name.clone(),
                    content: text,
                    is_url,
                },
            );
        }
    }

    let dest_root = state.receive_dir.read().await.clone();
    std::fs::create_dir_all(&dest_root)
        .map_err(|e| format!("Cannot create save directory: {}", e))?;

    let mut count = 0usize;
    for mf in manifest.files {
        if !is_safe_rel_path(&mf.rel_path) {
            continue;
        }
        let encoded_rel = mf
            .rel_path
            .split('/')
            .map(|seg| urlencoding::encode(seg).into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let file_url = format!("{}/{}", clean_base, encoded_rel);

        let mut freq = client.get(&file_url);
        if let Some(ref auth) = pin_or_token {
            if !auth.trim().is_empty() {
                freq = freq.header("x-frog-pin", auth.trim());
            }
        }

        let fresp = freq
            .send()
            .await
            .map_err(|e| format!("Failed downloading {}: {}", mf.name, e))?;
        if !fresp.status().is_success() {
            return Err(format!(
                "Failed downloading {}: HTTP {}",
                mf.name,
                fresp.status()
            ));
        }

        let target_path: PathBuf = dest_root.join(&mf.rel_path);
        if let Some(parent) = target_path.parent() {
            let _ = tokio::fs::create_dir_all(parent).await;
        }

        let mut out_file = tokio::fs::File::create(&target_path)
            .await
            .map_err(|e| format!("Cannot create file {:?}: {}", target_path, e))?;

        let mut stream = fresp.bytes_stream();
        let mut received = 0u64;
        let total = mf.size;
        let start = Instant::now();
        let mut last_emit = Instant::now();
        let tid = uuid::Uuid::new_v4().to_string();

        while let Some(chunk_res) = stream.next().await {
            let chunk = chunk_res.map_err(|e| format!("Download stream error: {}", e))?;
            out_file
                .write_all(&chunk)
                .await
                .map_err(|e| format!("Disk write error: {}", e))?;
            received += chunk.len() as u64;

            if last_emit.elapsed().as_millis() > 120 || received == total {
                let elapsed = start.elapsed().as_secs_f64().max(0.001);
                let pct = if total > 0 {
                    (received as f64 / total as f64) * 100.0
                } else {
                    100.0
                };
                let _ = app.emit(
                    "transfer-progress",
                    TransferProgress {
                        transfer_id: tid.clone(),
                        direction: "receive".to_string(),
                        file_name: mf.name.clone(),
                        bytes_transferred: received,
                        total_bytes: total,
                        percent: pct,
                        speed_mb_s: (received as f64 / 1_048_576.0) / elapsed,
                        done: received == total,
                    },
                );
                last_emit = Instant::now();
            }
        }
        let _ = out_file.flush().await;
        count += 1;
    }

    Ok(count)
}

fn render_pin_prompt_html(device_name: &str) -> String {
    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>Wifi File Frog — Enter PIN</title>
<style>
  body {{ font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; background:#0b1220; color:#f1f5f9; display:flex; align-items:center; justify-content:center; min-height:100vh; margin:0; padding:16px; }}
  .card {{ background:#111b2e; border:1px solid #1e293b; border-radius:16px; padding:28px; max-width:360px; width:100%; text-align:center; box-shadow:0 20px 50px rgba(0,0,0,.45); }}
  h1 {{ margin:0 0 8px; font-size:22px; color:#34d399; }}
  p {{ margin:0 0 20px; color:#94a3b8; font-size:14px; }}
  input {{ width:100%; box-sizing:border-box; padding:14px; border-radius:10px; border:1px solid #334155; background:#0f172a; color:#fff; font-size:24px; letter-spacing:8px; text-align:center; margin-bottom:14px; }}
  button {{ width:100%; padding:13px; border:none; border-radius:10px; background:#10b981; color:#06281e; font-weight:700; font-size:15px; cursor:pointer; }}
</style>
</head>
<body>
  <form class="card" method="GET" action="/">
    <h1>Wifi File Frog</h1>
    <p>Enter the 4-digit PIN shown on <strong>{}</strong></p>
    <input type="text" name="pin" maxlength="4" pattern="[0-9]{{4}}" placeholder="0000" autofocus required />
    <button type="submit">Unlock Downloads</button>
  </form>
</body>
</html>"#,
        escape_html(device_name)
    )
}

fn render_index_html(
    device_name: &str,
    files: &[crate::types::FileEntry],
    shared_text: Option<&str>,
    token_qs: &str,
) -> String {
    let mut list_html = String::new();
    for f in files {
        let encoded = f
            .rel_path
            .split('/')
            .map(|s| urlencoding::encode(s).into_owned())
            .collect::<Vec<_>>()
            .join("/");
        let size_str = format_bytes(f.size);
        list_html.push_str(&format!(
            r#"<a class="file" href="/{}{}">
                <div class="meta"><div class="name">{}</div><div class="size">{}</div></div>
                <span class="btn">Download</span>
              </a>"#,
            encoded,
            token_qs,
            escape_html(&f.rel_path),
            size_str
        ));
    }

    if list_html.is_empty() {
        list_html = r#"<p class="empty">No files queued yet.</p>"#.to_string();
    }

    let text_block = if let Some(txt) = shared_text {
        if !txt.trim().is_empty() {
            format!(
                r#"<div class="text-box">
                    <div class="label">Shared Text / Link</div>
                    <pre>{}</pre>
                   </div>"#,
                escape_html(txt)
            )
        } else {
            String::new()
        }
    } else {
        String::new()
    };

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width,initial-scale=1" />
<title>Wifi File Frog — {}</title>
<style>
  body {{ font-family: -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif; background:#0b1220; color:#f1f5f9; margin:0; padding:24px 16px; }}
  .wrap {{ max-width:640px; margin:0 auto; }}
  .header {{ display:flex; align-items:center; justify-content:space-between; margin-bottom:20px; }}
  h1 {{ margin:0; font-size:24px; color:#34d399; }}
  .sub {{ color:#94a3b8; font-size:13px; }}
  .file {{ display:flex; align-items:center; justify-content:space-between; gap:12px; background:#111b2e; border:1px solid #1e293b; border-radius:12px; padding:14px 16px; margin-bottom:10px; text-decoration:none; color:#f1f5f9; }}
  .file:hover {{ border-color:#10b981; }}
  .name {{ font-weight:600; word-break:break-word; }}
  .size {{ font-size:12px; color:#94a3b8; margin-top:2px; }}
  .btn {{ background:#10b981; color:#06281e; padding:8px 14px; border-radius:8px; font-weight:700; font-size:13px; white-space:nowrap; }}
  .text-box {{ background:#111b2e; border:1px solid #1e293b; border-radius:12px; padding:14px 16px; margin-bottom:16px; }}
  .label {{ font-size:12px; text-transform:uppercase; color:#34d399; font-weight:700; margin-bottom:6px; }}
  pre {{ margin:0; white-space:pre-wrap; word-break:break-word; font-family:inherit; }}
  .empty {{ color:#94a3b8; text-align:center; padding:24px; }}
</style>
</head>
<body>
  <div class="wrap">
    <div class="header">
      <div>
        <h1>Wifi File Frog</h1>
        <div class="sub">Sharing from {}</div>
      </div>
    </div>
    {}
    {}
  </div>
</body>
</html>"#,
        escape_html(device_name),
        escape_html(device_name),
        text_block,
        list_html
    )
}

fn escape_html(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    let mut val = bytes as f64;
    let mut idx = 0;
    while val >= 1024.0 && idx < UNITS.len() - 1 {
        val /= 1024.0;
        idx += 1;
    }
    if idx == 0 {
        format!("{} B", bytes)
    } else {
        format!("{:.1} {}", val, UNITS[idx])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal() {
        assert!(!is_safe_rel_path("../secret.txt"));
        assert!(!is_safe_rel_path("folder/../../etc/passwd"));
        assert!(!is_safe_rel_path("/etc/passwd"));
        assert!(!is_safe_rel_path("a\\b.txt"));
        assert!(is_safe_rel_path("photos/vacation.jpg"));
        assert!(is_safe_rel_path("report.pdf"));
    }
}
