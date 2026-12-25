use crate::types::{AppState, NearbyDevice};
use mdns_sd::{ServiceDaemon, ServiceEvent, ServiceInfo};
use std::net::SocketAddr;
use std::sync::Arc;
use tauri::{AppHandle, Emitter};
use tokio::net::UdpSocket;
use tokio::sync::watch;

pub const MDNS_SERVICE_TYPE: &str = "_wififilefrog._tcp.local.";
pub const UDP_DISCOVERY_PORT: u16 = 50050;
pub const UDP_PAYLOAD_PREFIX: &str = "WIFI_BEAMER_URL:";

pub struct DiscoveryHandle {
    stop_tx: watch::Sender<bool>,
    mdns_daemon: Option<ServiceDaemon>,
    service_fullname: Option<String>,
}

impl DiscoveryHandle {
    pub fn stop(mut self) {
        let _ = self.stop_tx.send(true);
        if let Some(daemon) = self.mdns_daemon.take() {
            if let Some(fullname) = self.service_fullname.take() {
                let _ = daemon.unregister(&fullname);
            }
            let _ = daemon.shutdown();
        }
    }
}

/// Start mDNS broadcaster + browser AND legacy UDP broadcaster on port 50050.
pub async fn start_discovery(
    app: AppHandle,
    state: Arc<AppState>,
    advertise_ip: String,
    broadcast_udp: bool,
) -> DiscoveryHandle {
    let (stop_tx, stop_rx) = watch::channel(false);
    let device_name = state.device_name.read().await.clone();
    let os_name = crate::types::current_os_name().to_string();
    let port = state.port;
    let version = env!("CARGO_PKG_VERSION").to_string();
    let self_id = format!("{}-{}", device_name, port);

    // 1. mDNS Broadcast & Browse
    let mut mdns_daemon_opt = None;
    let mut service_fullname_opt = None;

    if let Ok(mdns) = ServiceDaemon::new() {
        let instance_name = sanitize_mdns_instance(&device_name);
        let host_name = format!("{}.local.", sanitize_mdns_host(&device_name));
        let properties = [
            ("device_name", device_name.as_str()),
            ("os", os_name.as_str()),
            ("port", "8080"),
            ("version", version.as_str()),
        ];

        if let Ok(info) = ServiceInfo::new(
            MDNS_SERVICE_TYPE,
            &instance_name,
            &host_name,
            &advertise_ip,
            port,
            &properties[..],
        ) {
            let fullname = info.get_fullname().to_string();
            if mdns.register(info).is_ok() {
                service_fullname_opt = Some(fullname);
            }
        }

        if let Ok(receiver) = mdns.browse(MDNS_SERVICE_TYPE) {
            let app_clone = app.clone();
            let state_clone = state.clone();
            let mut stop_browse = stop_rx.clone();
            let own_ip = advertise_ip.clone();
            let own_id = self_id.clone();

            tokio::spawn(async move {
                loop {
                    if *stop_browse.borrow() {
                        break;
                    }
                    match tokio::time::timeout(
                        std::time::Duration::from_millis(500),
                        tokio::task::spawn_blocking({
                            let rx = receiver.clone();
                            move || rx.recv_timeout(std::time::Duration::from_millis(400))
                        }),
                    )
                    .await
                    {
                        Ok(Ok(Ok(event))) => match event {
                            ServiceEvent::ServiceResolved(info) => {
                                let dev_name = info
                                    .get_property_val_str("device_name")
                                    .unwrap_or_else(|| info.get_fullname())
                                    .to_string();
                                let os = info
                                    .get_property_val_str("os")
                                    .unwrap_or("unknown")
                                    .to_string();
                                let ver = info
                                    .get_property_val_str("version")
                                    .unwrap_or("1.0.0")
                                    .to_string();
                                let p: u16 = info
                                    .get_property_val_str("port")
                                    .and_then(|s| s.parse().ok())
                                    .unwrap_or(info.get_port());
                                let ip = info
                                    .get_addresses_v4()
                                    .into_iter()
                                    .next()
                                    .map(|a| a.to_string())
                                    .unwrap_or_default();

                                if ip.is_empty() {
                                    continue;
                                }
                                let id = info.get_fullname().to_string();
                                let is_self = ip == own_ip && p == 8080 && dev_name == own_id.split('-').next().unwrap_or("");
                                if is_self {
                                    continue;
                                }

                                let device = NearbyDevice {
                                    id: id.clone(),
                                    device_name: dev_name,
                                    os,
                                    ip,
                                    port: p,
                                    version: ver,
                                    last_seen_ms: chrono::Utc::now().timestamp_millis(),
                                };
                                {
                                    let mut map = state_clone.nearby_devices.write().await;
                                    map.insert(id, device);
                                }
                                emit_nearby(&app_clone, &state_clone).await;
                            }
                            ServiceEvent::ServiceRemoved(_, fullname) => {
                                let removed = {
                                    let mut map = state_clone.nearby_devices.write().await;
                                    map.remove(&fullname).is_some()
                                };
                                if removed {
                                    emit_nearby(&app_clone, &state_clone).await;
                                }
                            }
                            _ => {}
                        },
                        _ => {
                            if stop_browse.has_changed().unwrap_or(false) && *stop_browse.borrow_and_update() {
                                break;
                            }
                        }
                    }
                }
            });
        }

        mdns_daemon_opt = Some(mdns);
    }

    // 2. Legacy UDP Broadcast (only while actively sharing)
    if broadcast_udp {
        let mut stop_udp = stop_rx.clone();
        let url_payload = format!("{}http://{}:{}", UDP_PAYLOAD_PREFIX, advertise_ip, port);

        tokio::spawn(async move {
            let bind_addr: SocketAddr = "0.0.0.0:0".parse().unwrap();
            let socket = match UdpSocket::bind(bind_addr).await {
                Ok(s) => s,
                Err(_) => return,
            };
            let _ = socket.set_broadcast(true);
            let target: SocketAddr = format!("255.255.255.255:{}", UDP_DISCOVERY_PORT)
                .parse()
                .unwrap();

            loop {
                if *stop_udp.borrow() {
                    break;
                }
                let _ = socket.send_to(url_payload.as_bytes(), target).await;
                tokio::select! {
                    _ = tokio::time::sleep(std::time::Duration::from_secs(2)) => {}
                    _ = stop_udp.changed() => {
                        if *stop_udp.borrow() {
                            break;
                        }
                    }
                }
            }
        });
    }

    DiscoveryHandle {
        stop_tx,
        mdns_daemon: mdns_daemon_opt,
        service_fullname: service_fullname_opt,
    }
}

pub async fn emit_nearby(app: &AppHandle, state: &AppState) {
    let devices: Vec<NearbyDevice> = state
        .nearby_devices
        .read()
        .await
        .values()
        .cloned()
        .collect();
    let _ = app.emit("nearby-devices-updated", devices);
}

/// Listen on UDP port 50050 for legacy `WIFI_BEAMER_URL:<url>` packets.
pub async fn listen_for_legacy_udp(timeout_secs: u64) -> Result<String, String> {
    let socket = socket2::Socket::new(
        socket2::Domain::IPV4,
        socket2::Type::DGRAM,
        Some(socket2::Protocol::UDP),
    )
    .map_err(|e| format!("UDP socket error: {}", e))?;
    let _ = socket.set_reuse_address(true);
    let addr: SocketAddr = format!("0.0.0.0:{}", UDP_DISCOVERY_PORT)
        .parse()
        .unwrap();
    socket
        .bind(&addr.into())
        .map_err(|e| format!("Could not bind UDP port {}: {}", UDP_DISCOVERY_PORT, e))?;
    socket
        .set_nonblocking(true)
        .map_err(|e| format!("Failed to set nonblocking: {}", e))?;

    let std_sock: std::net::UdpSocket = socket.into();
    let async_sock = UdpSocket::from_std(std_sock)
        .map_err(|e| format!("Tokio UDP socket error: {}", e))?;

    let mut buf = [0u8; 2048];
    let deadline = tokio::time::Instant::now() + std::time::Duration::from_secs(timeout_secs);

    loop {
        let now = tokio::time::Instant::now();
        if now >= deadline {
            return Err(format!(
                "No Wifi File Frog broadcast found on UDP port {} within {}s.",
                UDP_DISCOVERY_PORT, timeout_secs
            ));
        }
        let remain = deadline - now;
        match tokio::time::timeout(remain, async_sock.recv_from(&mut buf)).await {
            Ok(Ok((len, _peer))) => {
                let text = String::from_utf8_lossy(&buf[..len]).trim().to_string();
                if let Some(url) = text.strip_prefix(UDP_PAYLOAD_PREFIX) {
                    return Ok(url.trim().to_string());
                }
            }
            Ok(Err(e)) => return Err(format!("UDP receive error: {}", e)),
            Err(_) => {
                return Err(format!(
                    "No Wifi File Frog broadcast found within {}s.",
                    timeout_secs
                ));
            }
        }
    }
}

fn sanitize_mdns_instance(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_' || *c == ' ')
        .take(40)
        .collect();
    if cleaned.trim().is_empty() {
        "WifiFileFrog".to_string()
    } else {
        cleaned.trim().to_string()
    }
}

fn sanitize_mdns_host(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .take(32)
        .collect();
    if cleaned.is_empty() {
        "wififilefrog".to_string()
    } else {
        cleaned.to_lowercase()
    }
}
