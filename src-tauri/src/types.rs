use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::{oneshot, RwLock};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct FileEntry {
    /// Relative path exposed over HTTP (uses forward slashes)
    pub rel_path: String,
    /// Display name
    pub name: String,
    /// File size in bytes
    pub size: u64,
    /// MIME type
    pub mime_type: String,
    /// Absolute path on sender's filesystem (never exposed over HTTP)
    #[serde(skip_serializing)]
    pub abs_path: PathBuf,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestResponse {
    pub device_name: String,
    pub os: String,
    pub version: String,
    pub total_size: u64,
    pub file_count: usize,
    pub files: Vec<ManifestFile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub shared_text: Option<String>,
    pub pin_required: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestFile {
    pub rel_path: String,
    pub name: String,
    pub size: u64,
    pub mime_type: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct NearbyDevice {
    pub id: String,
    pub device_name: String,
    pub os: String,
    pub ip: String,
    pub port: u16,
    pub version: String,
    pub last_seen_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HotspotStatus {
    pub active: bool,
    pub ssid: String,
    pub password: String,
    pub ip_address: Option<String>,
    /// "native" | "guided" | "unsupported"
    pub mode: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransferProgress {
    pub transfer_id: String,
    /// "send" | "receive"
    pub direction: String,
    pub file_name: String,
    pub bytes_transferred: u64,
    pub total_bytes: u64,
    pub percent: f64,
    pub speed_mb_s: f64,
    pub done: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OfferFileMeta {
    pub name: String,
    pub rel_path: String,
    pub size: u64,
    pub mime_type: String,
    #[serde(default)]
    pub thumbnail_base64: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomingOfferPayload {
    pub transfer_id: Option<String>,
    pub sender_name: String,
    pub sender_os: String,
    pub sender_url: Option<String>,
    pub total_size: u64,
    pub files: Vec<OfferFileMeta>,
    #[serde(default)]
    pub pin_token: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomingOfferEvent {
    pub transfer_id: String,
    pub sender_name: String,
    pub sender_os: String,
    pub sender_url: Option<String>,
    pub total_size: u64,
    pub files: Vec<OfferFileMeta>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IncomingTextPayload {
    pub sender_name: String,
    pub content: String,
    #[serde(default)]
    pub is_url: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ServerStatus {
    pub running: bool,
    pub ip_address: Option<String>,
    pub port: u16,
    pub url: Option<String>,
    pub qr_url: Option<String>,
    pub pin: String,
    pub pin_required: bool,
    pub token: String,
    pub file_count: usize,
    pub total_size: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AppInfo {
    pub device_name: String,
    pub os: String,
    pub version: String,
    pub active_ip: Option<String>,
    pub receive_dir: String,
    pub data_dir: String,
    pub portable_mode: bool,
}

pub struct PendingOffer {
    pub responder: oneshot::Sender<bool>,
    pub payload: IncomingOfferEvent,
}

pub struct AppState {
    pub device_name: RwLock<String>,
    pub receive_dir: RwLock<PathBuf>,
    pub data_dir: PathBuf,
    pub shared_files: RwLock<Vec<FileEntry>>,
    pub shared_text: RwLock<Option<String>>,
    pub pin: RwLock<String>,
    pub token: RwLock<String>,
    pub pin_required: RwLock<bool>,
    pub server_running: RwLock<bool>,
    pub server_shutdown: RwLock<Option<oneshot::Sender<()>>>,
    pub active_ip: RwLock<Option<String>>,
    pub port: u16,
    pub nearby_devices: RwLock<HashMap<String, NearbyDevice>>,
    pub pending_offers: RwLock<HashMap<String, PendingOffer>>,
    pub hotspot: RwLock<HotspotStatus>,
    pub discovery_handle: RwLock<Option<crate::discovery::DiscoveryHandle>>,
    pub keep_awake_guard: RwLock<Option<crate::keep_awake::KeepAwakeGuard>>,
}

impl AppState {
    pub fn new(device_name: String, receive_dir: PathBuf, data_dir: PathBuf) -> Arc<Self> {
        let initial_ip = crate::network::detect_active_ip();
        Arc::new(Self {
            device_name: RwLock::new(device_name),
            receive_dir: RwLock::new(receive_dir),
            data_dir,
            shared_files: RwLock::new(Vec::new()),
            shared_text: RwLock::new(None),
            pin: RwLock::new(generate_pin()),
            token: RwLock::new(generate_token()),
            pin_required: RwLock::new(false),
            server_running: RwLock::new(false),
            server_shutdown: RwLock::new(None),
            active_ip: RwLock::new(initial_ip.clone()),
            port: 8080,
            nearby_devices: RwLock::new(HashMap::new()),
            pending_offers: RwLock::new(HashMap::new()),
            hotspot: RwLock::new(crate::hotspot::initial_hotspot_status(initial_ip)),
            discovery_handle: RwLock::new(None),
            keep_awake_guard: RwLock::new(None),
        })
    }
}

pub fn generate_pin() -> String {
    use rand::Rng;
    let mut rng = rand::thread_rng();
    format!("{:04}", rng.gen_range(0..10000))
}

pub fn generate_token() -> String {
    uuid::Uuid::new_v4().simple().to_string()[..16].to_string()
}

pub fn current_os_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "windows"
    } else if cfg!(target_os = "macos") {
        "macos"
    } else if cfg!(target_os = "linux") {
        "linux"
    } else if cfg!(target_os = "android") {
        "android"
    } else if cfg!(target_os = "ios") {
        "ios"
    } else {
        "unknown"
    }
}
