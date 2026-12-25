pub mod discovery;
pub mod hotspot;
pub mod keep_awake;
pub mod network;
pub mod server;
pub mod storage;
pub mod types;

use std::path::PathBuf;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State, WindowEvent};
use types::{
    generate_pin, generate_token, AppInfo, AppState, FileEntry, HotspotStatus,
    IncomingOfferPayload, IncomingTextPayload, NearbyDevice, OfferFileMeta, ServerStatus,
};
use walkdir::WalkDir;

#[tauri::command]
async fn get_app_info(state: State<'_, Arc<AppState>>) -> Result<AppInfo, String> {
    let ip = network::detect_active_ip();
    *state.active_ip.write().await = ip.clone();
    Ok(AppInfo {
        device_name: state.device_name.read().await.clone(),
        os: types::current_os_name().to_string(),
        version: env!("CARGO_PKG_VERSION").to_string(),
        active_ip: ip,
        receive_dir: state.receive_dir.read().await.to_string_lossy().to_string(),
        data_dir: state.data_dir.to_string_lossy().to_string(),
        portable_mode: storage::is_portable_mode(),
    })
}

#[tauri::command]
async fn set_device_name(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    name: String,
) -> Result<String, String> {
    let cleaned = name.trim().to_string();
    if cleaned.is_empty() {
        return Err("Device name cannot be empty.".to_string());
    }
    *state.device_name.write().await = cleaned.clone();

    // Restart discovery so peers see the updated alias
    let running = *state.server_running.read().await;
    if let Some(ip) = state.active_ip.read().await.clone() {
        restart_discovery(&app, state.inner().clone(), ip, running).await;
    }
    Ok(cleaned)
}

#[tauri::command]
async fn set_receive_dir(
    state: State<'_, Arc<AppState>>,
    path: String,
) -> Result<String, String> {
    let pb = PathBuf::from(path.trim());
    std::fs::create_dir_all(&pb).map_err(|e| format!("Invalid directory: {}", e))?;
    *state.receive_dir.write().await = pb.clone();
    Ok(pb.to_string_lossy().to_string())
}

#[tauri::command]
async fn set_pin_required(
    state: State<'_, Arc<AppState>>,
    required: bool,
) -> Result<ServerStatus, String> {
    *state.pin_required.write().await = required;
    build_server_status(&state).await
}

#[tauri::command]
async fn regenerate_pin(state: State<'_, Arc<AppState>>) -> Result<ServerStatus, String> {
    *state.pin.write().await = generate_pin();
    *state.token.write().await = generate_token();
    build_server_status(&state).await
}

#[tauri::command]
async fn set_shared_text(
    state: State<'_, Arc<AppState>>,
    text: Option<String>,
) -> Result<(), String> {
    *state.shared_text.write().await = text.filter(|t| !t.trim().is_empty());
    Ok(())
}

#[tauri::command]
async fn add_shared_paths(
    state: State<'_, Arc<AppState>>,
    paths: Vec<String>,
) -> Result<Vec<FileEntry>, String> {
    let mut entries = state.shared_files.write().await;

    for raw in paths {
        let p = PathBuf::from(&raw);
        if !p.exists() {
            continue;
        }
        if p.is_file() {
            if let Ok(meta) = std::fs::metadata(&p) {
                let name = p
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_else(|| "file".to_string());
                let mime = mime_guess::from_path(&p)
                    .first_or_octet_stream()
                    .to_string();
                if !entries.iter().any(|e| e.abs_path == p) {
                    entries.push(FileEntry {
                        rel_path: name.clone(),
                        name,
                        size: meta.len(),
                        mime_type: mime,
                        abs_path: p,
                    });
                }
            }
        } else if p.is_dir() {
            let root_name = p
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_else(|| "folder".to_string());
            for item in WalkDir::new(&p).into_iter().filter_map(|e| e.ok()) {
                if item.file_type().is_file() {
                    let abs = item.path().to_path_buf();
                    if entries.iter().any(|e| e.abs_path == abs) {
                        continue;
                    }
                    let rel = item
                        .path()
                        .strip_prefix(&p)
                        .map(|r| {
                            format!(
                                "{}/{}",
                                root_name,
                                r.to_string_lossy().replace('\\', "/")
                            )
                        })
                        .unwrap_or_else(|_| item.file_name().to_string_lossy().to_string());
                    let size = item.metadata().map(|m| m.len()).unwrap_or(0);
                    let mime = mime_guess::from_path(&abs)
                        .first_or_octet_stream()
                        .to_string();
                    entries.push(FileEntry {
                        rel_path: rel,
                        name: item.file_name().to_string_lossy().to_string(),
                        size,
                        mime_type: mime,
                        abs_path: abs,
                    });
                }
            }
        }
    }

    Ok(entries.clone())
}

#[tauri::command]
async fn remove_shared_file(
    state: State<'_, Arc<AppState>>,
    rel_path: String,
) -> Result<Vec<FileEntry>, String> {
    let mut entries = state.shared_files.write().await;
    entries.retain(|e| e.rel_path != rel_path);
    Ok(entries.clone())
}

#[tauri::command]
async fn clear_shared_files(state: State<'_, Arc<AppState>>) -> Result<(), String> {
    state.shared_files.write().await.clear();
    Ok(())
}

#[tauri::command]
async fn get_shared_files(state: State<'_, Arc<AppState>>) -> Result<Vec<FileEntry>, String> {
    Ok(state.shared_files.read().await.clone())
}

#[tauri::command]
async fn get_server_status(state: State<'_, Arc<AppState>>) -> Result<ServerStatus, String> {
    build_server_status(&state).await
}

#[tauri::command]
async fn start_sharing(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ServerStatus, String> {
    let ip = {
        let hs = state.hotspot.read().await;
        if hs.active && hs.ip_address.is_some() {
            hs.ip_address.clone()
        } else {
            network::detect_active_ip()
        }
    };
    *state.active_ip.write().await = ip.clone();

    if !*state.server_running.read().await {
        let shutdown_tx = server::start_http_server(app.clone(), state.inner().clone()).await?;
        *state.server_shutdown.write().await = Some(shutdown_tx);
        *state.server_running.write().await = true;
    }

    // Acquire keep-awake during active sharing
    if state.keep_awake_guard.read().await.is_none() {
        *state.keep_awake_guard.write().await = Some(keep_awake::KeepAwakeGuard::acquire());
    }

    // Advertise over mDNS + legacy UDP 50050
    if let Some(active_ip) = ip {
        restart_discovery(&app, state.inner().clone(), active_ip, true).await;
    }

    build_server_status(&state).await
}

#[tauri::command]
async fn stop_sharing(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<ServerStatus, String> {
    if let Some(tx) = state.server_shutdown.write().await.take() {
        let _ = tx.send(());
    }
    *state.server_running.write().await = false;
    *state.keep_awake_guard.write().await = None;

    // Keep mDNS browsing alive (without UDP broadcast) so Radar still works
    if let Some(ip) = state.active_ip.read().await.clone() {
        restart_discovery(&app, state.inner().clone(), ip, false).await;
    }

    build_server_status(&state).await
}

#[tauri::command]
async fn get_nearby_devices(state: State<'_, Arc<AppState>>) -> Result<Vec<NearbyDevice>, String> {
    Ok(state
        .nearby_devices
        .read()
        .await
        .values()
        .cloned()
        .collect())
}

#[tauri::command]
async fn push_offer_to_device(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    device_ip: String,
    device_port: u16,
) -> Result<bool, String> {
    // Ensure our HTTP server is running so the receiver can pull the accepted files
    if !*state.server_running.read().await {
        let shutdown_tx = server::start_http_server(app.clone(), state.inner().clone()).await?;
        *state.server_shutdown.write().await = Some(shutdown_tx);
        *state.server_running.write().await = true;
    }

    let own_ip = network::detect_active_ip()
        .ok_or_else(|| "Could not determine your local IP address.".to_string())?;
    let sender_url = format!("http://{}:{}", own_ip, state.port);
    let sender_name = state.device_name.read().await.clone();
    let files = state.shared_files.read().await.clone();

    if files.is_empty() {
        return Err("Add at least one file before pushing to a device.".to_string());
    }

    let total_size: u64 = files.iter().map(|f| f.size).sum();
    let meta_files: Vec<OfferFileMeta> = files
        .into_iter()
        .map(|f| OfferFileMeta {
            name: f.name,
            rel_path: f.rel_path,
            size: f.size,
            mime_type: f.mime_type,
            thumbnail_base64: None,
        })
        .collect();

    let token = if *state.pin_required.read().await {
        Some(state.token.read().await.clone())
    } else {
        None
    };

    let payload = IncomingOfferPayload {
        transfer_id: Some(uuid::Uuid::new_v4().to_string()),
        sender_name,
        sender_os: types::current_os_name().to_string(),
        sender_url: Some(sender_url),
        total_size,
        files: meta_files,
        pin_token: token,
    };

    let target_url = format!("http://{}:{}/offer", device_ip, device_port);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(95))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let resp = client
        .post(&target_url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Could not reach {}: {}", device_ip, e))?;

    if !resp.status().is_success() {
        return Err(format!("Target device returned HTTP {}", resp.status()));
    }

    let json: serde_json::Value = resp
        .json()
        .await
        .map_err(|e| format!("Invalid response from receiver: {}", e))?;
    Ok(json.get("accepted").and_then(|v| v.as_bool()).unwrap_or(false))
}

#[tauri::command]
async fn respond_to_offer(
    state: State<'_, Arc<AppState>>,
    transfer_id: String,
    accepted: bool,
) -> Result<(), String> {
    let pending = state.pending_offers.write().await.remove(&transfer_id);
    if let Some(offer) = pending {
        let _ = offer.responder.send(accepted);
        Ok(())
    } else {
        Err("Offer not found or already expired.".to_string())
    }
}

#[tauri::command]
async fn push_text_to_device(
    state: State<'_, Arc<AppState>>,
    device_ip: String,
    device_port: u16,
    content: String,
) -> Result<(), String> {
    let sender_name = state.device_name.read().await.clone();
    let trimmed = content.trim().to_string();
    if trimmed.is_empty() {
        return Err("Text content cannot be empty.".to_string());
    }
    let is_url = trimmed.starts_with("http://") || trimmed.starts_with("https://");
    let payload = IncomingTextPayload {
        sender_name,
        content: trimmed,
        is_url,
    };

    let target_url = format!("http://{}:{}/text", device_ip, device_port);
    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|e| format!("HTTP client error: {}", e))?;

    let resp = client
        .post(&target_url)
        .json(&payload)
        .send()
        .await
        .map_err(|e| format!("Could not reach {}: {}", device_ip, e))?;

    if !resp.status().is_success() {
        return Err(format!("Target device returned HTTP {}", resp.status()));
    }
    Ok(())
}

#[tauri::command]
async fn auto_discover_and_download(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    pin: Option<String>,
) -> Result<(String, usize), String> {
    let url = discovery::listen_for_legacy_udp(12).await?;
    let count = server::download_from_url_impl(app, state.inner().clone(), url.clone(), pin).await?;
    Ok((url, count))
}

#[tauri::command]
async fn download_from_url(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    url: String,
    pin: Option<String>,
) -> Result<usize, String> {
    server::download_from_url_impl(app, state.inner().clone(), url, pin).await
}

#[tauri::command]
async fn start_hotspot(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
    ssid: Option<String>,
    password: Option<String>,
) -> Result<HotspotStatus, String> {
    let status = hotspot::start_hotspot_impl(ssid, password).await;
    *state.hotspot.write().await = status.clone();

    if let Some(ip) = status.ip_address.clone() {
        *state.active_ip.write().await = Some(ip.clone());
        let running = *state.server_running.read().await;
        restart_discovery(&app, state.inner().clone(), ip, running).await;
    }

    Ok(status)
}

#[tauri::command]
async fn stop_hotspot(
    app: AppHandle,
    state: State<'_, Arc<AppState>>,
) -> Result<HotspotStatus, String> {
    let current = state.hotspot.read().await.clone();
    let status = hotspot::stop_hotspot_impl(&current).await;
    *state.hotspot.write().await = status.clone();

    if let Some(ip) = status.ip_address.clone() {
        *state.active_ip.write().await = Some(ip.clone());
        let running = *state.server_running.read().await;
        restart_discovery(&app, state.inner().clone(), ip, running).await;
    }

    Ok(status)
}

#[tauri::command]
async fn get_hotspot_status(state: State<'_, Arc<AppState>>) -> Result<HotspotStatus, String> {
    let mut hs = state.hotspot.read().await.clone();
    // Auto-detect guided hotspots (macOS bridge100, iOS 172.20.10.1, Android 192.168.43.1, etc.)
    if hs.mode == "guided" {
        if let Some(ip) = network::detect_hotspot_ip() {
            hs.active = true;
            hs.ip_address = Some(ip.clone());
            hs.message = format!("Hotspot detected and active on {}.", ip);
            *state.hotspot.write().await = hs.clone();
            *state.active_ip.write().await = Some(ip);
        } else {
            hs.active = false;
            hs.ip_address = network::detect_active_ip();
            *state.hotspot.write().await = hs.clone();
        }
    }
    Ok(hs)
}

#[tauri::command]
fn open_macos_sharing_settings() -> Result<(), String> {
    hotspot::open_macos_sharing_settings_impl()
}

async fn restart_discovery(
    app: &AppHandle,
    state: Arc<AppState>,
    advertise_ip: String,
    broadcast_udp: bool,
) {
    if let Some(handle) = state.discovery_handle.write().await.take() {
        handle.stop();
    }
    let handle = discovery::start_discovery(app.clone(), state.clone(), advertise_ip, broadcast_udp).await;
    *state.discovery_handle.write().await = Some(handle);
}

async fn build_server_status(state: &AppState) -> Result<ServerStatus, String> {
    let running = *state.server_running.read().await;
    let ip = state
        .active_ip
        .read()
        .await
        .clone()
        .or_else(network::detect_active_ip);
    let pin = state.pin.read().await.clone();
    let token = state.token.read().await.clone();
    let pin_required = *state.pin_required.read().await;
    let files = state.shared_files.read().await;
    let file_count = files.len();
    let total_size: u64 = files.iter().map(|f| f.size).sum();

    let url = ip.as_ref().map(|addr| format!("http://{}:{}", addr, state.port));
    let qr_url = url.as_ref().map(|u| {
        if pin_required {
            format!("{}/?token={}", u, token)
        } else {
            u.clone()
        }
    });

    Ok(ServerStatus {
        running,
        ip_address: ip,
        port: state.port,
        url,
        qr_url,
        pin,
        pin_required,
        token,
        file_count,
        total_size,
    })
}

async fn cleanup_on_exit(state: Arc<AppState>) {
    if let Some(tx) = state.server_shutdown.write().await.take() {
        let _ = tx.send(());
    }
    *state.server_running.write().await = false;

    if let Some(handle) = state.discovery_handle.write().await.take() {
        handle.stop();
    }

    let hs = state.hotspot.read().await.clone();
    if hs.active {
        let _ = hotspot::stop_hotspot_impl(&hs).await;
    }

    *state.keep_awake_guard.write().await = None;
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_notification::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .setup(|app| {
            let handle = app.handle().clone();
            let data_dir = storage::resolve_data_dir(&handle);
            let receive_dir = storage::resolve_default_receive_dir(&handle);
            let device_name = storage::get_default_device_name();
            let state = AppState::new(device_name, receive_dir, data_dir);

            app.manage(state.clone());

            // Start mDNS Radar discovery immediately so nearby devices appear right away
            let app_setup = handle.clone();
            let state_setup = state.clone();
            tauri::async_runtime::spawn(async move {
                if let Some(ip) = network::detect_active_ip() {
                    let disc = discovery::start_discovery(app_setup, state_setup.clone(), ip, false).await;
                    *state_setup.discovery_handle.write().await = Some(disc);
                }
            });

            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { .. } | WindowEvent::Destroyed => {
                let state = window.state::<Arc<AppState>>().inner().clone();
                tauri::async_runtime::block_on(async move {
                    cleanup_on_exit(state).await;
                });
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            get_app_info,
            set_device_name,
            set_receive_dir,
            set_pin_required,
            regenerate_pin,
            set_shared_text,
            add_shared_paths,
            remove_shared_file,
            clear_shared_files,
            get_shared_files,
            get_server_status,
            start_sharing,
            stop_sharing,
            get_nearby_devices,
            push_offer_to_device,
            respond_to_offer,
            push_text_to_device,
            auto_discover_and_download,
            download_from_url,
            start_hotspot,
            stop_hotspot,
            get_hotspot_status,
            open_macos_sharing_settings,
        ])
        .run(tauri::generate_context!())
        .expect("error while running Wifi File Frog");
}
