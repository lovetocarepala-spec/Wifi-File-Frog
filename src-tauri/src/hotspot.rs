use crate::types::HotspotStatus;
use rand::Rng;

pub fn generate_hotspot_credentials() -> (String, String) {
    let mut rng = rand::thread_rng();
    let suffix: String = (0..4)
        .map(|_| {
            const CHARS: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
            CHARS[rng.gen_range(0..CHARS.len())] as char
        })
        .collect();
    let password: String = (0..8)
        .map(|_| {
            const CHARS: &[u8] = b"abcdefghjkmnpqrstuvwxyz23456789";
            CHARS[rng.gen_range(0..CHARS.len())] as char
        })
        .collect();
    (format!("WifiFileFrog-{}", suffix), password)
}

pub fn initial_hotspot_status(active_ip: Option<String>) -> HotspotStatus {
    let (ssid, password) = generate_hotspot_credentials();
    let mode = if cfg!(any(target_os = "windows", target_os = "linux")) {
        "native"
    } else if cfg!(any(target_os = "macos", target_os = "android", target_os = "ios")) {
        "guided"
    } else {
        "unsupported"
    };

    let message = match mode {
        "native" => "Ready to create an on-demand Personal Hotspot.".to_string(),
        "guided" if cfg!(target_os = "macos") => {
            "Enable Internet Sharing in System Settings; Wifi File Frog will auto-detect bridge100."
                .to_string()
        }
        "guided" => {
            "Enable your device's built-in Personal Hotspot in Settings; Wifi File Frog will auto-detect it."
                .to_string()
        }
        _ => "Personal Hotspot is not supported on this platform.".to_string(),
    };

    HotspotStatus {
        active: false,
        ssid,
        password,
        ip_address: active_ip,
        mode: mode.to_string(),
        message,
    }
}

pub async fn start_hotspot_impl(
    ssid: Option<String>,
    password: Option<String>,
) -> HotspotStatus {
    let (default_ssid, default_pw) = generate_hotspot_credentials();
    let target_ssid = ssid
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or(default_ssid);
    let target_pw = password
        .map(|s| s.trim().to_string())
        .filter(|s| s.len() >= 8)
        .unwrap_or(default_pw);

    #[cfg(target_os = "windows")]
    {
        return windows_start_hotspot(target_ssid, target_pw).await;
    }

    #[cfg(target_os = "linux")]
    {
        return linux_start_hotspot(target_ssid, target_pw).await;
    }

    #[cfg(target_os = "macos")]
    {
        let ip = crate::network::detect_hotspot_ip();
        let active = ip.is_some();
        return HotspotStatus {
            active,
            ssid: target_ssid,
            password: target_pw,
            ip_address: ip.or_else(crate::network::detect_active_ip),
            mode: "guided".to_string(),
            message: if active {
                "macOS Internet Sharing detected (bridge100 active).".to_string()
            } else {
                "Click 'Open Internet Sharing Settings', enable Internet Sharing over Wi-Fi, and Wifi File Frog will auto-detect bridge100.".to_string()
            },
        };
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        let ip = crate::network::detect_hotspot_ip();
        let active = ip.is_some();
        return HotspotStatus {
            active,
            ssid: target_ssid,
            password: target_pw,
            ip_address: ip.or_else(crate::network::detect_active_ip),
            mode: "guided".to_string(),
            message: if active {
                "Personal Hotspot subnet detected and ready.".to_string()
            } else {
                "Open your device Settings and turn on Personal Hotspot. Wifi File Frog will automatically detect the hotspot IP once enabled.".to_string()
            },
        };
    }

    #[cfg(not(any(
        target_os = "windows",
        target_os = "linux",
        target_os = "macos",
        target_os = "android",
        target_os = "ios"
    )))]
    {
        HotspotStatus {
            active: false,
            ssid: target_ssid,
            password: target_pw,
            ip_address: crate::network::detect_active_ip(),
            mode: "unsupported".to_string(),
            message: "Personal Hotspot is not supported on this OS.".to_string(),
        }
    }
}

pub async fn stop_hotspot_impl(current: &HotspotStatus) -> HotspotStatus {
    #[cfg(target_os = "windows")]
    {
        let _ = windows_stop_hotspot().await;
    }

    #[cfg(target_os = "linux")]
    {
        let _ = linux_stop_hotspot().await;
    }

    HotspotStatus {
        active: false,
        ssid: current.ssid.clone(),
        password: current.password.clone(),
        ip_address: crate::network::detect_active_ip(),
        mode: current.mode.clone(),
        message: "Personal Hotspot stopped.".to_string(),
    }
}

#[cfg(target_os = "macos")]
pub fn open_macos_sharing_settings_impl() -> Result<(), String> {
    std::process::Command::new("open")
        .arg("x-apple.systempreferences:com.apple.Sharing-Settings.extension")
        .spawn()
        .map_err(|e| format!("Failed to open Sharing Settings: {}", e))?;
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn open_macos_sharing_settings_impl() -> Result<(), String> {
    Err("Only available on macOS.".to_string())
}

// ---------------------------------------------------------------------------
// Windows Implementation (WinRT NetworkOperatorTetheringManager)
// ---------------------------------------------------------------------------
#[cfg(target_os = "windows")]
async fn windows_start_hotspot(ssid: String, password: String) -> HotspotStatus {
    let ssid_clone = ssid.clone();
    let pw_clone = password.clone();

    let result = tokio::task::spawn_blocking(move || -> Result<(), String> {
        use windows::core::HSTRING;
        use windows::Networking::Connectivity::NetworkInformation;
        use windows::Networking::NetworkOperators::{
            NetworkOperatorTetheringAccessPointConfiguration,
            NetworkOperatorTetheringManager,
            TetheringOperationalState,
        };

        let profile = NetworkInformation::GetInternetConnectionProfile()
            .map_err(|e| format!("No active network profile for tethering: {}", e))?;

        let manager = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)
            .map_err(|e| format!("Cannot create tethering manager: {}", e))?;

        let config = NetworkOperatorTetheringAccessPointConfiguration::new()
            .map_err(|e| format!("Cannot create AP config: {}", e))?;
        config
            .SetSsid(&HSTRING::from(ssid_clone))
            .map_err(|e| format!("Failed to set SSID: {}", e))?;
        config
            .SetPassphrase(&HSTRING::from(pw_clone))
            .map_err(|e| format!("Failed to set passphrase: {}", e))?;

        let _ = manager
            .ConfigureAccessPointAsync(&config)
            .and_then(|op| op.get());

        if manager.TetheringOperationalState().ok() != Some(TetheringOperationalState::On) {
            let start_result = manager
                .StartTetheringAsync()
                .map_err(|e| format!("StartTetheringAsync failed: {}", e))?
                .get()
                .map_err(|e| format!("Failed to start tethering: {}", e))?;

            let status = start_result
                .Status()
                .map_err(|e| format!("Unable to read tethering status: {}", e))?;
            if status != windows::Networking::NetworkOperators::TetheringOperationStatus::Success {
                let extra = start_result
                    .AdditionalErrorMessage()
                    .map(|h| h.to_string())
                    .unwrap_or_default();
                return Err(format!("Tethering returned {:?}: {}", status, extra));
            }
        }
        Ok(())
    })
    .await
    .map_err(|e| format!("Hotspot task panicked: {}", e))
    .and_then(|r| r);

    match result {
        Ok(()) => {
            // Give Windows a brief moment to assign 192.168.137.1
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            let ip = crate::network::detect_hotspot_ip()
                .or_else(|| Some("192.168.137.1".to_string()));
            HotspotStatus {
                active: true,
                ssid,
                password,
                ip_address: ip,
                mode: "native".to_string(),
                message: "Windows Mobile Hotspot is active.".to_string(),
            }
        }
        Err(err) => {
            // Fallback check: try WiFiDirectAdvertisementPublisher availability note
            let fallback_ip = crate::network::detect_hotspot_ip();
            if let Some(ip) = fallback_ip {
                return HotspotStatus {
                    active: true,
                    ssid,
                    password,
                    ip_address: Some(ip),
                    mode: "native".to_string(),
                    message: "Detected existing Windows hotspot gateway.".to_string(),
                };
            }
            HotspotStatus {
                active: false,
                ssid,
                password,
                ip_address: crate::network::detect_active_ip(),
                mode: "guided".to_string(),
                message: format!(
                    "Could not auto-start Mobile Hotspot ({}). You can enable 'Mobile hotspot' in Windows Settings and Wifi File Frog will auto-detect 192.168.137.1.",
                    err
                ),
            }
        }
    }
}

#[cfg(target_os = "windows")]
async fn windows_stop_hotspot() -> Result<(), String> {
    tokio::task::spawn_blocking(|| -> Result<(), String> {
        use windows::Networking::Connectivity::NetworkInformation;
        use windows::Networking::NetworkOperators::{
            NetworkOperatorTetheringManager, TetheringOperationalState,
        };

        let profile = NetworkInformation::GetInternetConnectionProfile()
            .map_err(|e| e.to_string())?;
        let manager = NetworkOperatorTetheringManager::CreateFromConnectionProfile(&profile)
            .map_err(|e| e.to_string())?;

        if manager.TetheringOperationalState().ok() == Some(TetheringOperationalState::On) {
            let _ = manager.StopTetheringAsync().and_then(|op| op.get());
        }
        Ok(())
    })
    .await
    .map_err(|e| e.to_string())?
}

// ---------------------------------------------------------------------------
// Linux Implementation (nmcli)
// ---------------------------------------------------------------------------
#[cfg(target_os = "linux")]
async fn linux_start_hotspot(ssid: String, password: String) -> HotspotStatus {
    let iface = tokio::task::spawn_blocking(|| {
        let out = std::process::Command::new("nmcli")
            .args(["-t", "-f", "DEVICE,TYPE", "device", "status"])
            .output()
            .ok()?;
        let stdout = String::from_utf8_lossy(&out.stdout);
        for line in stdout.lines() {
            let parts: Vec<&str> = line.split(':').collect();
            if parts.len() >= 2 && parts[1] == "wifi" {
                return Some(parts[0].to_string());
            }
        }
        None
    })
    .await
    .ok()
    .flatten();

    let Some(ifname) = iface else {
        return HotspotStatus {
            active: false,
            ssid,
            password,
            ip_address: crate::network::detect_active_ip(),
            mode: "native".to_string(),
            message: "No Wi-Fi interface found via nmcli (is NetworkManager installed?).".to_string(),
        };
    };

    let s = ssid.clone();
    let p = password.clone();
    let res = tokio::task::spawn_blocking(move || {
        std::process::Command::new("nmcli")
            .args([
                "device",
                "wifi",
                "hotspot",
                "ifname",
                &ifname,
                "ssid",
                &s,
                "password",
                &p,
            ])
            .output()
    })
    .await;

    match res {
        Ok(Ok(out)) if out.status.success() => {
            tokio::time::sleep(std::time::Duration::from_millis(800)).await;
            let ip = crate::network::detect_hotspot_ip()
                .or_else(|| Some("10.42.0.1".to_string()));
            HotspotStatus {
                active: true,
                ssid,
                password,
                ip_address: ip,
                mode: "native".to_string(),
                message: "Linux NetworkManager Hotspot is active (10.42.0.1).".to_string(),
            }
        }
        Ok(Ok(out)) => {
            let err = String::from_utf8_lossy(&out.stderr).trim().to_string();
            HotspotStatus {
                active: false,
                ssid,
                password,
                ip_address: crate::network::detect_active_ip(),
                mode: "native".to_string(),
                message: format!("nmcli hotspot failed: {}", err),
            }
        }
        _ => HotspotStatus {
            active: false,
            ssid,
            password,
            ip_address: crate::network::detect_active_ip(),
            mode: "native".to_string(),
            message: "Failed to run nmcli. Ensure NetworkManager is installed and permitted.".to_string(),
        },
    }
}

#[cfg(target_os = "linux")]
async fn linux_stop_hotspot() -> Result<(), String> {
    let _ = tokio::task::spawn_blocking(|| {
        std::process::Command::new("nmcli")
            .args(["connection", "down", "Hotspot"])
            .output()
    })
    .await;
    Ok(())
}
