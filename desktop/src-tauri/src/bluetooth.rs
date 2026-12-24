use crate::state::BridgeState;
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BluetoothAudioDevice {
    pub id: String,
    pub name: String,
    pub connected: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BluetoothSinkStatus {
    pub supported: bool,
    pub platform_note: String,
    pub active_device_id: Option<String>,
    pub active_device_name: Option<String>,
    pub devices: Vec<BluetoothAudioDevice>,
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use parking_lot::Mutex;
    use windows::core::HSTRING;
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Media::Audio::{
        AudioPlaybackConnection, AudioPlaybackConnectionOpenResultStatus,
    };

    pub struct BluetoothSinkManager {
        active: Mutex<Option<(String, String, AudioPlaybackConnection)>>,
    }

    // WinRT Agile COM objects (AudioPlaybackConnection) are safe to hold behind a Mutex
    unsafe impl Send for BluetoothSinkManager {}
    unsafe impl Sync for BluetoothSinkManager {}

    impl BluetoothSinkManager {
        pub fn new() -> Self {
            Self {
                active: Mutex::new(None),
            }
        }

        pub fn list_status(&self) -> BluetoothSinkStatus {
            let (active_id, active_name) = {
                let guard = self.active.lock();
                match guard.as_ref() {
                    Some((id, name, _)) => (Some(id.clone()), Some(name.clone())),
                    None => (None, None),
                }
            };

            let mut devices = Vec::new();
            let enum_result: windows::core::Result<()> = (|| {
                let selector = AudioPlaybackConnection::GetDeviceSelector()?;
                let found = DeviceInformation::FindAllAsyncAqsFilter(&selector)?.get()?;
                let count = found.Size()?;
                for i in 0..count {
                    if let Ok(info) = found.GetAt(i) {
                        let id = info.Id().map(|s| s.to_string()).unwrap_or_default();
                        let name = info
                            .Name()
                            .map(|s| s.to_string())
                            .unwrap_or_else(|_| "Paired Phone".to_string());
                        if !id.is_empty() {
                            devices.push(BluetoothAudioDevice {
                                connected: active_id.as_deref() == Some(id.as_str()),
                                id,
                                name,
                            });
                        }
                    }
                }
                Ok(())
            })();

            let platform_note = match enum_result {
                Ok(()) => {
                    if devices.is_empty() {
                        "Windows WinRT A2DP Sink ready. Pair your Android or iPhone in Windows Bluetooth settings to route phone audio directly into your PC headset.".to_string()
                    } else {
                        "Windows WinRT A2DP Sink active. Click Connect on a paired phone to route its audio directly to your PC headset.".to_string()
                    }
                }
                Err(e) => format!("WinRT Bluetooth query notice: {}", e),
            };

            BluetoothSinkStatus {
                supported: true,
                platform_note,
                active_device_id: active_id,
                active_device_name: active_name,
                devices,
            }
        }

        pub fn connect(
            &self,
            state: &Arc<BridgeState>,
            device_id: &str,
            device_name: &str,
        ) -> Result<String, String> {
            self.disconnect(state);

            let h_id = HSTRING::from(device_id);
            let conn = AudioPlaybackConnection::TryCreateFromId(&h_id)
                .map_err(|e| format!("TryCreateFromId failed: {}", e))?;

            conn.StartAsync()
                .map_err(|e| format!("StartAsync call failed: {}", e))?
                .get()
                .map_err(|e| format!("StartAsync failed: {}", e))?;

            let open_res = conn
                .OpenAsync()
                .map_err(|e| format!("OpenAsync call failed: {}", e))?
                .get()
                .map_err(|e| format!("OpenAsync failed: {}", e))?;

            let status = open_res
                .Status()
                .map_err(|e| format!("Failed reading open status: {}", e))?;

            if status == AudioPlaybackConnectionOpenResultStatus::Success {
                *self.active.lock() =
                    Some((device_id.to_string(), device_name.to_string(), conn));
                state
                    .bt_echo_guard_active
                    .store(true, std::sync::atomic::Ordering::Relaxed);
                {
                    let mut cfg = state.config.write();
                    if cfg.mic_noise_gate < crate::state::DEFAULT_NOISE_GATE {
                        cfg.mic_noise_gate = crate::state::DEFAULT_NOISE_GATE;
                        state.push_log(
                            "info",
                            "bluetooth",
                            "BT Audio Guard: raised PC mic noise gate to 120 to prevent voice breakdown",
                        );
                    }
                }
                let msg = format!(
                    "Windows Bluetooth A2DP Sink connected to {} — phone audio now routes to PC headset",
                    device_name
                );
                state.push_log("info", "bluetooth", msg.clone());
                Ok(msg)
            } else {
                let _ = conn.Close();
                Err(format!(
                    "Bluetooth Audio Sink rejected connection (status: {:?}). Ensure {} is awake and Bluetooth is on.",
                    status, device_name
                ))
            }
        }

        pub fn disconnect(&self, state: &Arc<BridgeState>) {
            state
                .bt_echo_guard_active
                .store(false, std::sync::atomic::Ordering::Relaxed);
            if let Some((_, name, conn)) = self.active.lock().take() {
                let _ = conn.Close();
                state.push_log(
                    "info",
                    "bluetooth",
                    format!("Disconnected Windows Bluetooth A2DP Sink from {}", name),
                );
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::*;

    pub struct BluetoothSinkManager;

    impl BluetoothSinkManager {
        pub fn new() -> Self {
            Self
        }

        pub fn list_status(&self) -> BluetoothSinkStatus {
            BluetoothSinkStatus {
                supported: false,
                platform_note: "macOS does not expose a native A2DP/HFP sink API to user apps. Use MirrorBridge's built-in low-latency LAN/USB WebSocket Audio Bridge (Android AudioPlaybackCapture / iOS ReplayKit) instead.".to_string(),
                active_device_id: None,
                active_device_name: None,
                devices: vec![],
            }
        }

        pub fn connect(
            &self,
            _state: &Arc<BridgeState>,
            _device_id: &str,
            _device_name: &str,
        ) -> Result<String, String> {
            Err("Native Bluetooth A2DP Sink is Windows 10/11 only; use LAN/USB Audio Bridge on macOS.".to_string())
        }

        pub fn disconnect(&self, _state: &Arc<BridgeState>) {}
    }
}

pub use platform::BluetoothSinkManager;
