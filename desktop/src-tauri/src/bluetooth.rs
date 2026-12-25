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
    pub volume: f32, // 0.0..=1.0
    pub muted: bool,
    pub devices: Vec<BluetoothAudioDevice>,
}

/// Pure helper checking whether a Windows WASAPI audio session identifier/name
/// explicitly belongs to the connected Bluetooth A2DP sink stream.
pub fn is_bluetooth_session_match(
    session_id: &str,
    instance_id: &str,
    display_name: &str,
    bt_device_name: &str,
) -> bool {
    let hay = format!(
        "{} {} {}",
        session_id.to_lowercase(),
        instance_id.to_lowercase(),
        display_name.to_lowercase()
    );
    if hay.contains("bthenum")
        || hay.contains("0000110a")
        || hay.contains("a2dp")
        || hay.contains("audioplayback")
    {
        return true;
    }
    let clean_name = bt_device_name.trim().to_lowercase();
    !clean_name.is_empty() && hay.contains(&clean_name)
}

#[cfg(target_os = "windows")]
mod platform {
    use super::*;
    use parking_lot::Mutex;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
    use std::time::Duration;
    use windows::core::{Interface, HSTRING, PWSTR};
    use windows::Devices::Enumeration::DeviceInformation;
    use windows::Media::Audio::{
        AudioPlaybackConnection, AudioPlaybackConnectionOpenResultStatus, AudioPlaybackConnectionState,
    };
    use windows::Win32::Foundation::BOOL;
    use windows::Win32::Media::Audio::{
        eRender, IAudioSessionControl2, IAudioSessionManager2, IMMDeviceEnumerator,
        ISimpleAudioVolume, MMDeviceEnumerator, DEVICE_STATE_ACTIVE,
    };
    use windows::Win32::System::Com::{
        CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_ALL,
        COINIT_MULTITHREADED,
    };

    struct ActiveConnection {
        device_id: String,
        device_name: String,
        conn: AudioPlaybackConnection,
        stop_watcher: Arc<AtomicBool>,
    }

    pub struct BluetoothSinkManager {
        active: Mutex<Option<ActiveConnection>>,
        volume_bits: AtomicU32,
        muted: AtomicBool,
    }

    // WinRT Agile COM objects (AudioPlaybackConnection) are safe to hold behind a Mutex
    unsafe impl Send for BluetoothSinkManager {}
    unsafe impl Sync for BluetoothSinkManager {}

    impl BluetoothSinkManager {
        pub fn new() -> Self {
            Self {
                active: Mutex::new(None),
                volume_bits: AtomicU32::new(1.0f32.to_bits()),
                muted: AtomicBool::new(false),
            }
        }

        pub fn volume(&self) -> f32 {
            f32::from_bits(self.volume_bits.load(Ordering::Relaxed)).clamp(0.0, 1.0)
        }

        pub fn is_muted(&self) -> bool {
            self.muted.load(Ordering::Relaxed)
        }

        pub fn list_status(&self) -> BluetoothSinkStatus {
            let (active_id, active_name) = {
                let guard = self.active.lock();
                match guard.as_ref() {
                    Some(a) => (Some(a.device_id.clone()), Some(a.device_name.clone())),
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
                        "Windows WinRT A2DP Sink active. Click Connect on a paired phone to route its audio to your PC headset with independent volume & mute.".to_string()
                    }
                }
                Err(e) => format!("WinRT Bluetooth query notice: {}", e),
            };

            BluetoothSinkStatus {
                supported: true,
                platform_note,
                active_device_id: active_id,
                active_device_name: active_name,
                volume: self.volume(),
                muted: self.is_muted(),
                devices,
            }
        }

        pub fn connect(
            self: &Arc<Self>,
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
                let stop_watcher = Arc::new(AtomicBool::new(false));
                *self.active.lock() = Some(ActiveConnection {
                    device_id: device_id.to_string(),
                    device_name: device_name.to_string(),
                    conn,
                    stop_watcher: stop_watcher.clone(),
                });

                state.bt_echo_guard_active.store(true, Ordering::Relaxed);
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

                // Immediately apply current volume/mute & spawn lightweight session sync watcher
                // (Windows creates the WASAPI A2DP session lazily once audio begins streaming)
                let mgr = self.clone();
                let bridge = state.clone();
                let watched_name = device_name.to_string();
                let _ = apply_wasapi_bt_volume(&watched_name, mgr.volume(), mgr.is_muted());
                std::thread::Builder::new()
                    .name("mirrorbridge-bt-vol".into())
                    .spawn(move || {
                        let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).is_ok() };
                        while !stop_watcher.load(Ordering::Relaxed) {
                            {
                                let mut active = mgr.active.lock();
                                let Some(current) = active.as_ref() else { break };
                                if !Arc::ptr_eq(&current.stop_watcher, &stop_watcher) {
                                    break;
                                }
                                if matches!(current.conn.State(), Ok(AudioPlaybackConnectionState::Closed)) {
                                    active.take();
                                    bridge.bt_echo_guard_active.store(false, Ordering::Relaxed);
                                    drop(active);
                                    if initialized {
                                        unsafe {
                                            let _ = apply_wasapi_bt_volume_inner(
                                                &watched_name,
                                                1.0,
                                                false,
                                            );
                                        }
                                    }
                                    bridge.push_log("info", "bluetooth", "Bluetooth audio connection closed");
                                    break;
                                }
                            }
                            if initialized {
                                unsafe {
                                    let _ = apply_wasapi_bt_volume_inner(
                                        &watched_name,
                                        mgr.volume(),
                                        mgr.is_muted(),
                                    );
                                }
                            }
                            std::thread::sleep(Duration::from_millis(1200));
                        }
                        if initialized {
                            unsafe { CoUninitialize() };
                        }
                    })
                    .ok();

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

        pub fn set_volume(&self, state: &Arc<BridgeState>, volume: f32) -> BluetoothSinkStatus {
            let clamped = volume.clamp(0.0, 1.0);
            self.volume_bits.store(clamped.to_bits(), Ordering::Relaxed);
            let active_name = self
                .active
                .lock()
                .as_ref()
                .map(|a| a.device_name.clone())
                .unwrap_or_default();
            if !active_name.is_empty() {
                let _ = apply_wasapi_bt_volume(&active_name, clamped, self.is_muted());
            }
            state.push_log(
                "info",
                "bluetooth",
                format!("Bluetooth audio sink volume set to {}%", (clamped * 100.0).round() as u32),
            );
            self.list_status()
        }

        pub fn set_muted(&self, state: &Arc<BridgeState>, muted: bool) -> BluetoothSinkStatus {
            self.muted.store(muted, Ordering::Relaxed);
            let active_name = self
                .active
                .lock()
                .as_ref()
                .map(|a| a.device_name.clone())
                .unwrap_or_default();
            if !active_name.is_empty() {
                let _ = apply_wasapi_bt_volume(&active_name, self.volume(), muted);
            }
            state.push_log(
                "info",
                "bluetooth",
                if muted {
                    "Bluetooth audio sink MUTED (other PC audio unaffected)"
                } else {
                    "Bluetooth audio sink UNMUTED"
                },
            );
            self.list_status()
        }

        pub fn disconnect(&self, state: &Arc<BridgeState>) {
            state.bt_echo_guard_active.store(false, Ordering::Relaxed);
            if let Some(active) = self.active.lock().take() {
                active.stop_watcher.store(true, Ordering::Relaxed);
                // Restore MirrorBridge's own session unmuted so Wi-Fi/USB audio bridge stays audible
                let _ = apply_wasapi_bt_volume(&active.device_name, 1.0, false);
                let _ = active.conn.Close();
                state.push_log(
                    "info",
                    "bluetooth",
                    format!(
                        "Disconnected Windows Bluetooth A2DP Sink from {}",
                        active.device_name
                    ),
                );
            }
        }
    }

    fn pwstr_to_string_and_free(ptr: PWSTR) -> String {
        if ptr.is_null() {
            return String::new();
        }
        unsafe {
            let s = ptr.to_string().unwrap_or_default();
            CoTaskMemFree(Some(ptr.0 as *const _));
            s
        }
    }

    /// Locates the Windows WASAPI audio session(s) hosting the connected Bluetooth A2DP Sink
    /// across all active render endpoints and applies per-session volume & mute via `ISimpleAudioVolume`.
    /// Never modifies master PC volume or other applications' audio sessions.
    fn apply_wasapi_bt_volume(bt_device_name: &str, volume: f32, muted: bool) -> usize {
        unsafe {
            let com_inited = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let result = apply_wasapi_bt_volume_inner(bt_device_name, volume, muted);
            if com_inited {
                CoUninitialize();
            }
            result.unwrap_or(0)
        }
    }

    unsafe fn apply_wasapi_bt_volume_inner(
        bt_device_name: &str,
        volume: f32,
        muted: bool,
    ) -> windows::core::Result<usize> {
        let enumerator: IMMDeviceEnumerator =
            CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let endpoints = enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE)?;
        let ep_count = endpoints.GetCount()?;
        let self_pid = std::process::id();
        let vol = volume.clamp(0.0, 1.0);
        let mute_flag = BOOL::from(muted);

        let mut explicit_bt_sessions: Vec<ISimpleAudioVolume> = Vec::new();
        let mut self_pid_sessions: Vec<ISimpleAudioVolume> = Vec::new();

        for i in 0..ep_count {
            let Ok(device) = endpoints.Item(i) else {
                continue;
            };
            let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) else {
                continue;
            };
            let Ok(session_enum) = mgr.GetSessionEnumerator() else {
                continue;
            };
            let Ok(sess_count) = session_enum.GetCount() else {
                continue;
            };

            for j in 0..sess_count {
                let Ok(ctrl) = session_enum.GetSession(j) else {
                    continue;
                };
                let Ok(ctrl2) = ctrl.cast::<IAudioSessionControl2>() else {
                    continue;
                };
                let Ok(simple_vol) = ctrl.cast::<ISimpleAudioVolume>() else {
                    continue;
                };

                let pid = ctrl2.GetProcessId().unwrap_or(0);
                let sess_id = ctrl2
                    .GetSessionIdentifier()
                    .map(pwstr_to_string_and_free)
                    .unwrap_or_default();
                let inst_id = ctrl2
                    .GetSessionInstanceIdentifier()
                    .map(pwstr_to_string_and_free)
                    .unwrap_or_default();
                let disp_name = ctrl2
                    .GetDisplayName()
                    .map(pwstr_to_string_and_free)
                    .unwrap_or_default();

                if is_bluetooth_session_match(&sess_id, &inst_id, &disp_name, bt_device_name) {
                    explicit_bt_sessions.push(simple_vol);
                } else if pid == self_pid {
                    self_pid_sessions.push(simple_vol);
                }
            }
        }

        // Apply to explicit BT A2DP sessions if Windows separated them, PLUS MirrorBridge's own session
        // (on Windows 11, WinRT AudioPlaybackConnection renders directly under the hosting process's PID).
        let mut updated = 0usize;
        for sv in explicit_bt_sessions.iter().chain(self_pid_sessions.iter()) {
            let _ = sv.SetMasterVolume(vol, std::ptr::null());
            let _ = sv.SetMute(mute_flag, std::ptr::null());
            updated += 1;
        }
        Ok(updated)
    }
}

#[cfg(not(target_os = "windows"))]
mod platform {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

    pub struct BluetoothSinkManager {
        volume_bits: AtomicU32,
        muted: AtomicBool,
    }

    impl BluetoothSinkManager {
        pub fn new() -> Self {
            Self {
                volume_bits: AtomicU32::new(1.0f32.to_bits()),
                muted: AtomicBool::new(false),
            }
        }

        pub fn is_muted(&self) -> bool {
            self.muted.load(Ordering::Relaxed)
        }

        pub fn list_status(&self) -> BluetoothSinkStatus {
            BluetoothSinkStatus {
                supported: false,
                platform_note: "macOS cannot act as a Bluetooth speaker for a phone, and Apple offers no API for it, so phone audio reaches this Mac over Wi-Fi instead.".to_string(),
                active_device_id: None,
                active_device_name: None,
                volume: f32::from_bits(self.volume_bits.load(Ordering::Relaxed)),
                muted: self.muted.load(Ordering::Relaxed),
                devices: vec![],
            }
        }

        pub fn connect(
            self: &Arc<Self>,
            _state: &Arc<BridgeState>,
            _device_id: &str,
            _device_name: &str,
        ) -> Result<String, String> {
            Err("macOS cannot receive phone audio over Bluetooth. Use AirPlay or the MirrorBridge phone app instead.".to_string())
        }

        pub fn set_volume(&self, _state: &Arc<BridgeState>, volume: f32) -> BluetoothSinkStatus {
            self.volume_bits
                .store(volume.clamp(0.0, 1.0).to_bits(), Ordering::Relaxed);
            self.list_status()
        }

        pub fn set_muted(&self, _state: &Arc<BridgeState>, muted: bool) -> BluetoothSinkStatus {
            self.muted.store(muted, Ordering::Relaxed);
            self.list_status()
        }

        pub fn disconnect(&self, _state: &Arc<BridgeState>) {}
    }
}

pub use platform::BluetoothSinkManager;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_bluetooth_a2dp_sessions_without_matching_other_apps() {
        assert!(is_bluetooth_session_match(
            r"\\?\BTHENUM#{0000110a-0000-1000-8000-00805f9b34fb}",
            "",
            "",
            "S25 Ultra"
        ));
        assert!(is_bluetooth_session_match(
            "",
            "",
            "Aarya's S25 Ultra",
            "Aarya's S25 Ultra"
        ));
        assert!(!is_bluetooth_session_match(
            r"\Device\HarddiskVolume3\Program Files\Google\Chrome\Application\chrome.exe",
            "chrome",
            "Google Chrome",
            "Aarya's S25 Ultra"
        ));
    }
}
