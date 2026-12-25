use std::path::{Path, PathBuf};
#[cfg(any(target_os = "android", target_os = "ios"))]
use tauri::Manager;

/// Zero-install portable storage resolver.
/// On desktop (Windows, macOS, Linux), all runtime data lives in `./wififilefrog_data`
/// next to `std::env::current_exe()` — never in AppData, Library, or ~/.config.
/// On mobile (Android, iOS), uses Tauri's `app.path().app_cache_dir()`.
pub fn resolve_data_dir(app: &tauri::AppHandle) -> PathBuf {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = app;
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(parent) = exe_path.parent() {
                let candidate = parent.join("wififilefrog_data");
                if ensure_writable_dir(&candidate) {
                    return candidate;
                }
            }
        }
        // Fallback to current working directory
        let cwd_candidate = PathBuf::from(".").join("wififilefrog_data");
        let _ = std::fs::create_dir_all(&cwd_candidate);
        cwd_candidate
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        if let Ok(cache) = app.path().app_cache_dir() {
            let dir = cache.join("wififilefrog_data");
            let _ = std::fs::create_dir_all(&dir);
            return dir;
        }
        PathBuf::from(".").join("wififilefrog_data")
    }
}

/// Resolves the default receive (Downloads) directory.
/// On desktop: user's Downloads (or Desktop), falling back to `./Downloads` next to the exe
/// when running from removable/portable media.
/// On mobile: Tauri's `app.path().download_dir()` falling back to `app_cache_dir()`.
pub fn resolve_default_receive_dir(app: &tauri::AppHandle) -> PathBuf {
    #[cfg(not(any(target_os = "android", target_os = "ios")))]
    {
        let _ = app;
        // If running from a removable/portable drive on Windows where a local Downloads exists or exe isn't in Program Files
        if let Some(dl) = dirs::download_dir() {
            if dl.exists() && ensure_writable_dir(&dl) {
                return dl;
            }
        }
        if let Some(desk) = dirs::desktop_dir() {
            if desk.exists() && ensure_writable_dir(&desk) {
                return desk;
            }
        }
        if let Ok(exe_path) = std::env::current_exe() {
            if let Some(parent) = exe_path.parent() {
                let portable_dl = parent.join("Downloads");
                let _ = std::fs::create_dir_all(&portable_dl);
                return portable_dl;
            }
        }
        let fallback = PathBuf::from(".").join("Downloads");
        let _ = std::fs::create_dir_all(&fallback);
        fallback
    }

    #[cfg(any(target_os = "android", target_os = "ios"))]
    {
        if let Ok(dl) = app.path().download_dir() {
            let _ = std::fs::create_dir_all(&dl);
            return dl;
        }
        if let Ok(cache) = app.path().app_cache_dir() {
            let dl = cache.join("Downloads");
            let _ = std::fs::create_dir_all(&dl);
            return dl;
        }
        PathBuf::from("Downloads")
    }
}

pub fn ensure_writable_dir(dir: &Path) -> bool {
    if std::fs::create_dir_all(dir).is_err() {
        return false;
    }
    let test_file = dir.join(".wff_write_test");
    match std::fs::write(&test_file, b"ok") {
        Ok(_) => {
            let _ = std::fs::remove_file(&test_file);
            true
        }
        Err(_) => false,
    }
}

pub fn is_portable_mode() -> bool {
    !cfg!(any(target_os = "android", target_os = "ios"))
}

pub fn get_default_device_name() -> String {
    hostname::get()
        .ok()
        .and_then(|h| h.into_string().ok())
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| format!("Frog-{}", crate::types::current_os_name()))
}
