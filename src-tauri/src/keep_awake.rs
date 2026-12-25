/// Cross-platform sleep prevention during active transfers.
pub struct KeepAwakeGuard {
    #[cfg(target_os = "macos")]
    child: Option<std::process::Child>,
    #[cfg(target_os = "linux")]
    child: Option<std::process::Child>,
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    _marker: (),
}

impl KeepAwakeGuard {
    pub fn acquire() -> Self {
        #[cfg(target_os = "windows")]
        {
            use windows::Win32::System::Power::{
                SetThreadExecutionState, ES_CONTINUOUS, ES_SYSTEM_REQUIRED,
            };
            unsafe {
                let _ = SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED);
            }
            Self { _marker: () }
        }

        #[cfg(target_os = "macos")]
        {
            let child = std::process::Command::new("caffeinate")
                .args(["-i", "-s"])
                .spawn()
                .ok();
            Self { child }
        }

        #[cfg(target_os = "linux")]
        {
            let child = std::process::Command::new("systemd-inhibit")
                .args([
                    "--what=idle:sleep",
                    "--who=WifiFileFrog",
                    "--why=Active Wi-Fi file transfer",
                    "sleep",
                    "86400",
                ])
                .spawn()
                .ok();
            Self { child }
        }

        #[cfg(any(target_os = "android", target_os = "ios"))]
        {
            Self { _marker: () }
        }
    }
}

impl Drop for KeepAwakeGuard {
    fn drop(&mut self) {
        #[cfg(target_os = "windows")]
        {
            use windows::Win32::System::Power::{SetThreadExecutionState, ES_CONTINUOUS};
            unsafe {
                let _ = SetThreadExecutionState(ES_CONTINUOUS);
            }
        }

        #[cfg(any(target_os = "macos", target_os = "linux"))]
        {
            if let Some(mut c) = self.child.take() {
                let _ = c.kill();
                let _ = c.wait();
            }
        }
    }
}
