use crate::state::BridgeState;
use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::process::Command;
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdbDevice {
    pub serial: String,
    pub state: String,
    pub model: String,
    pub product: String,
    pub reverse_active: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdbStatus {
    pub adb_available: bool,
    pub adb_path: Option<String>,
    pub devices: Vec<AdbDevice>,
    pub virtual_display_active: bool,
    pub virtual_display_id: Option<u32>,
}

/// Locates the Android `adb` binary across Windows, macOS, and PATH.
pub fn find_adb_binary() -> Option<PathBuf> {
    // 1. Try PATH directly
    let probe = if cfg!(target_os = "windows") {
        "adb.exe"
    } else {
        "adb"
    };
    if Command::new(probe).arg("version").output().is_ok() {
        return Some(PathBuf::from(probe));
    }

    // 2. Check environment variables
    for env_var in ["ANDROID_HOME", "ANDROID_SDK_ROOT"] {
        if let Ok(root) = std::env::var(env_var) {
            let candidate = PathBuf::from(root).join("platform-tools").join(probe);
            if candidate.exists() {
                return Some(candidate);
            }
        }
    }

    // 3. Check standard OS default SDK locations
    #[cfg(target_os = "windows")]
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA") {
        let candidate = PathBuf::from(local_app_data)
            .join("Android")
            .join("Sdk")
            .join("platform-tools")
            .join("adb.exe");
        if candidate.exists() {
            return Some(candidate);
        }
    }

    #[cfg(target_os = "macos")]
    {
        if let Ok(home) = std::env::var("HOME") {
            let mac_sdk = PathBuf::from(&home)
                .join("Library")
                .join("Android")
                .join("sdk")
                .join("platform-tools")
                .join("adb");
            if mac_sdk.exists() {
                return Some(mac_sdk);
            }
        }
        for brew in ["/opt/homebrew/bin/adb", "/usr/local/bin/adb"] {
            let p = PathBuf::from(brew);
            if p.exists() {
                return Some(p);
            }
        }
    }

    None
}

fn run_adb(adb: &PathBuf, serial: Option<&str>, args: &[&str]) -> Result<String, String> {
    let mut cmd = Command::new(adb);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x08000000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    if let Some(s) = serial {
        cmd.arg("-s").arg(s);
    }
    cmd.args(args);

    let output = cmd
        .output()
        .map_err(|e| format!("Failed to execute adb: {}", e))?;
    let stdout = String::from_utf8_lossy(&output.stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if output.status.success() {
        Ok(stdout)
    } else {
        Err(if stderr.is_empty() { stdout } else { stderr })
    }
}

pub fn get_adb_status(port: u16) -> AdbStatus {
    let Some(adb) = find_adb_binary() else {
        return AdbStatus {
            adb_available: false,
            adb_path: None,
            devices: vec![],
            virtual_display_active: false,
            virtual_display_id: None,
        };
    };

    let mut devices = Vec::new();
    let mut virtual_display_active = false;
    let mut virtual_display_id = None;

    if let Ok(out) = run_adb(&adb, None, &["devices", "-l"]) {
        for line in out.lines().skip(1) {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            let parts: Vec<&str> = trimmed.split_whitespace().collect();
            if parts.len() < 2 {
                continue;
            }
            let serial = parts[0].to_string();
            let state = parts[1].to_string();
            let mut model = String::new();
            let mut product = String::new();
            for token in &parts[2..] {
                if let Some(v) = token.strip_prefix("model:") {
                    model = v.replace('_', " ");
                } else if let Some(v) = token.strip_prefix("product:") {
                    product = v.to_string();
                }
            }

            let reverse_active = if state == "device" {
                run_adb(&adb, Some(&serial), &["reverse", "--list"])
                    .map(|r| r.contains(&format!("tcp:{}", port)))
                    .unwrap_or(false)
            } else {
                false
            };

            if state == "device" && !virtual_display_active {
                if let Ok(overlay) = run_adb(
                    &adb,
                    Some(&serial),
                    &["shell", "settings", "get", "global", "overlay_display_devices"],
                ) {
                    if !overlay.is_empty() && overlay != "null" && overlay != "none" {
                        virtual_display_active = true;
                        virtual_display_id = detect_secondary_display_id(&adb, &serial);
                    }
                }
            }

            devices.push(AdbDevice {
                serial,
                state,
                model: if model.is_empty() {
                    "Android Device".to_string()
                } else {
                    model
                },
                product,
                reverse_active,
            });
        }
    }

    AdbStatus {
        adb_available: true,
        adb_path: Some(adb.to_string_lossy().to_string()),
        devices,
        virtual_display_active,
        virtual_display_id,
    }
}

pub fn enable_usb_reverse(
    state: &Arc<BridgeState>,
    serial: Option<&str>,
) -> Result<String, String> {
    let adb = find_adb_binary().ok_or_else(|| "ADB not found on this machine".to_string())?;
    let port_spec = format!("tcp:{}", state.port);
    run_adb(&adb, serial, &["reverse", &port_spec, &port_spec])?;
    let msg = format!(
        "USB tunnel active: phone 127.0.0.1:{} -> PC localhost:{}",
        state.port, state.port
    );
    state.push_log("info", "adb", msg.clone());
    Ok(msg)
}

fn detect_secondary_display_id(adb: &PathBuf, serial: &str) -> Option<u32> {
    let out = run_adb(adb, Some(serial), &["shell", "dumpsys", "display"]).ok()?;
    for line in out.lines() {
        let trimmed = line.trim();
        if let Some(rest) = trimmed.strip_prefix("Display Id=") {
            if let Ok(id) = rest.trim().parse::<u32>() {
                if id > 0 {
                    return Some(id);
                }
            }
        }
        if trimmed.contains("mDisplayId=") {
            if let Some(after) = trimmed.split("mDisplayId=").nth(1) {
                let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
                if let Ok(id) = digits.parse::<u32>() {
                    if id > 0 {
                        return Some(id);
                    }
                }
            }
        }
    }
    None
}

/// Spawns a secondary Android virtual display so MirrorBridge + Gemini/ChatGPT can run off-screen
/// while the physical phone display remains free for YouTube or other apps.
pub fn spawn_background_virtual_display(
    state: &Arc<BridgeState>,
    serial: &str,
    target_app: &str,
) -> Result<String, String> {
    let adb = find_adb_binary().ok_or_else(|| "ADB not found on this machine".to_string())?;

    // Ensure USB reverse tunnel is up first
    let port_spec = format!("tcp:{}", state.port);
    let _ = run_adb(&adb, Some(serial), &["reverse", &port_spec, &port_spec]);

    // Enable an isolated 1280x720 virtual overlay display (works on stock unrooted Android via ADB!)
    run_adb(
        &adb,
        Some(serial),
        &[
            "shell",
            "settings",
            "put",
            "global",
            "overlay_display_devices",
            "1280x720/240",
        ],
    )?;

    std::thread::sleep(std::time::Duration::from_millis(650));

    let display_id = detect_secondary_display_id(&adb, serial).unwrap_or(1);

    // Launch MirrorBridge Android Companion directly onto the secondary virtual display
    let display_str = display_id.to_string();
    let _ = run_adb(
        &adb,
        Some(serial),
        &[
            "shell",
            "am",
            "start",
            "--display",
            &display_str,
            "-n",
            "com.mirrorbridge.android/.ui.MainActivity",
            "--es",
            "auto_usb_pin",
            &state.pin.read().clone(),
        ],
    );

    // Also launch the requested AI app if requested
    let ai_pkg = match target_app {
        "gemini" => Some("com.google.android.apps.bard"),
        "chatgpt" => Some("com.openai.chatgpt"),
        _ => None,
    };
    if let Some(pkg) = ai_pkg {
        let _ = run_adb(
            &adb,
            Some(serial),
            &[
                "shell",
                "monkey",
                "-p",
                pkg,
                "-c",
                "android.intent.category.LAUNCHER",
                "1",
            ],
        );
    }

    let msg = format!(
        "Virtual Display #{} (1280x720) spawned on {} — main phone screen stays free for YouTube",
        display_id, serial
    );
    state.push_log("info", "adb", msg.clone());
    Ok(msg)
}

pub fn stop_background_virtual_display(
    state: &Arc<BridgeState>,
    serial: &str,
) -> Result<String, String> {
    let adb = find_adb_binary().ok_or_else(|| "ADB not found on this machine".to_string())?;
    run_adb(
        &adb,
        Some(serial),
        &[
            "shell",
            "settings",
            "put",
            "global",
            "overlay_display_devices",
            "none",
        ],
    )?;
    let msg = format!("Virtual Display removed on {}", serial);
    state.push_log("info", "adb", msg.clone());
    Ok(msg)
}
