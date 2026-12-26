pub mod adb;
pub mod audio;
pub mod bluetooth;
pub mod captions;
pub mod capture;
pub mod direct_live;
#[cfg(target_os = "macos")]
pub mod macos;
pub mod pointer;
pub mod protocol;
pub mod server;
pub mod state;

use adb::{
    enable_usb_reverse, get_adb_status, spawn_background_virtual_display,
    stop_background_virtual_display, AdbStatus,
};
use audio::{list_audio_devices, AudioController, AudioDevicesResponse};
use base64::{engine::general_purpose::STANDARD as BASE64, Engine as _};
use bluetooth::{BluetoothSinkManager, BluetoothSinkStatus};
use captions::set_overlay_visibility;
use capture::{list_monitors, list_windows, spawn_capture_loop, MonitorInfo, WindowInfo};
use direct_live::{DirectLiveController, DirectLiveStartRequest};
use pointer::{spawn_silent_mic_instruction_injection, sync_pointer_overlay, POINTER_WINDOW_LABEL};
use serde::{Deserialize, Serialize};
use server::{build_pairing_info, spawn_bridge_server, start_mdns_service, PairingInfo};
use state::{
    BridgeConfig, BridgeState, CaptionOverlaySettings, CaptionSnapshot, LogEntry, PointerSettings,
    PointerSnapshot, TelemetrySnapshot, DEFAULT_BRIDGE_PORT,
};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::{AppHandle, Manager, State};

pub struct ManagedApp {
    pub bridge: Arc<BridgeState>,
    pub audio: AudioController,
    pub bluetooth: Arc<BluetoothSinkManager>,
    pub direct_live: DirectLiveController,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewFrameResponse {
    pub data_url: String,
    pub width: u32,
    pub height: u32,
    pub timestamp_ms: u64,
    pub unchanged: bool,
}

#[tauri::command]
fn get_telemetry(app: State<'_, ManagedApp>) -> TelemetrySnapshot {
    app.bridge.snapshot()
}

#[tauri::command]
fn get_pairing_info(app: State<'_, ManagedApp>) -> PairingInfo {
    build_pairing_info(&app.bridge)
}

#[tauri::command]
fn regenerate_pin(app: State<'_, ManagedApp>) -> PairingInfo {
    app.bridge.regenerate_pin();
    build_pairing_info(&app.bridge)
}

#[tauri::command]
async fn get_latest_frame(
    app: State<'_, ManagedApp>,
    since_ms: Option<u64>,
) -> Result<Option<PreviewFrameResponse>, String> {
    let bridge = app.bridge.clone();
    tokio::task::spawn_blocking(move || {
        let guard = bridge.latest_frame.read();
        guard.as_ref().map(|f| {
            let unchanged = since_ms == Some(f.timestamp_ms);
            PreviewFrameResponse {
                data_url: if unchanged {
                    String::new()
                } else {
                    format!("data:image/jpeg;base64,{}", BASE64.encode(&f.jpeg))
                },
                width: f.width,
                height: f.height,
                timestamp_ms: f.timestamp_ms,
                unchanged,
            }
        })
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
async fn get_windows() -> Result<Vec<WindowInfo>, String> {
    tokio::task::spawn_blocking(list_windows)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_monitors() -> Result<Vec<MonitorInfo>, String> {
    tokio::task::spawn_blocking(list_monitors)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_audio_devices() -> Result<AudioDevicesResponse, String> {
    tokio::task::spawn_blocking(list_audio_devices)
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn update_config(
    app_handle: AppHandle,
    app: State<'_, ManagedApp>,
    config: BridgeConfig,
) -> Result<TelemetrySnapshot, String> {
    let audio_changed = {
        let prev = app.bridge.config.read();
        prev.audio_input_device != config.audio_input_device
            || prev.audio_output_device != config.audio_output_device
            || prev.mic_passthrough_device != config.mic_passthrough_device
    };
    let monitor_changed = app.bridge.config.read().monitor_id != config.monitor_id;
    let shutter_changed = {
        let prev = app.bridge.config.read();
        prev.shutter_active != config.shutter_active
    };

    let shutter_now = config.shutter_active;
    *app.bridge.config.write() = config;

    if shutter_changed {
        app.bridge.broadcast_shutter(shutter_now);
        app.bridge.push_log(
            "info",
            "privacy",
            if shutter_now {
                "Privacy Shutter ENGAGED — mobile viewer blanked"
            } else {
                "Privacy Shutter disengaged — live screen resumed"
            },
        );
    }
    app.bridge.broadcast_config();

    if audio_changed {
        app.audio.reconfigure();
    }
    if monitor_changed && app.bridge.pointer_settings.read().enabled {
        let _ = sync_pointer_overlay(&app_handle, &app.bridge);
    }

    Ok(app.bridge.snapshot())
}

#[tauri::command]
fn set_streaming_active(app: State<'_, ManagedApp>, active: bool) -> TelemetrySnapshot {
    app.bridge.streaming_active.store(active, Ordering::Relaxed);
    app.bridge.push_log(
        "info",
        "stream",
        if active {
            "Capture & audio bridge started"
        } else {
            "Capture & audio bridge paused"
        },
    );
    app.bridge.snapshot()
}

#[tauri::command]
fn set_ptt_pressed(app: State<'_, ManagedApp>, pressed: bool) {
    app.bridge.config.write().ptt_pressed = pressed;
}

#[tauri::command]
fn calibrate_noise_gate(app: State<'_, ManagedApp>) {
    app.bridge.start_gate_calibration();
}

#[tauri::command]
fn get_caption_snapshot(app: State<'_, ManagedApp>) -> CaptionSnapshot {
    app.bridge.caption_snapshot()
}

#[tauri::command]
async fn set_caption_overlay_visible(
    app_handle: AppHandle,
    app: State<'_, ManagedApp>,
    visible: bool,
) -> Result<CaptionOverlaySettings, String> {
    set_overlay_visibility(&app_handle, &app.bridge, visible)
}

#[tauri::command]
async fn update_caption_settings(
    app_handle: AppHandle,
    app: State<'_, ManagedApp>,
    settings: CaptionOverlaySettings,
) -> Result<CaptionOverlaySettings, String> {
    let want_visible = settings.visible;
    *app.bridge.caption_settings.write() = settings;
    set_overlay_visibility(&app_handle, &app.bridge, want_visible)
}

#[tauri::command]
fn push_caption_text(app: State<'_, ManagedApp>, speaker: String, text: String) {
    app.bridge.push_caption(speaker, text, true, "manual");
}

#[tauri::command]
fn clear_captions(app: State<'_, ManagedApp>) {
    app.bridge.clear_captions();
}

#[tauri::command]
fn get_pointer_snapshot(app: State<'_, ManagedApp>) -> PointerSnapshot {
    app.bridge.pointer_snapshot()
}

async fn sync_pointer_voice_mute(bridge: Arc<BridgeState>, bluetooth: Arc<BluetoothSinkManager>) {
    let want_mute = {
        let ps = bridge.pointer_settings.read();
        ps.enabled && ps.mute_ai_voice
    };
    let already_applied = bridge
        .pointer_mute_applied
        .load(std::sync::atomic::Ordering::Relaxed);

    if want_mute && !already_applied {
        let prev_bt_muted = bluetooth.is_muted();
        let prev_headset = bridge.config.read().phone_to_pc_enabled;
        bridge
            .pointer_prev_bt_muted
            .store(prev_bt_muted, std::sync::atomic::Ordering::Relaxed);
        bridge
            .pointer_prev_headset_enabled
            .store(prev_headset, std::sync::atomic::Ordering::Relaxed);
        bridge
            .pointer_mute_applied
            .store(true, std::sync::atomic::Ordering::Relaxed);

        bridge.config.write().phone_to_pc_enabled = false;
        bridge.broadcast_config();

        let bt = bluetooth.clone();
        let b = bridge.clone();
        let _ = tokio::task::spawn_blocking(move || {
            bt.set_muted(&b, true);
        })
        .await;
        bridge.push_log(
            "info",
            "pointer",
            "Pointer Mode muted AI voice (Windows BT Audio Sink + Headset Return muted)",
        );
    } else if !want_mute && already_applied {
        let prev_bt_muted = bridge
            .pointer_prev_bt_muted
            .load(std::sync::atomic::Ordering::Relaxed);
        let prev_headset = bridge
            .pointer_prev_headset_enabled
            .load(std::sync::atomic::Ordering::Relaxed);
        bridge
            .pointer_mute_applied
            .store(false, std::sync::atomic::Ordering::Relaxed);

        bridge.config.write().phone_to_pc_enabled = prev_headset;
        bridge.broadcast_config();

        let bt = bluetooth.clone();
        let b = bridge.clone();
        let _ = tokio::task::spawn_blocking(move || {
            bt.set_muted(&b, prev_bt_muted);
        })
        .await;
        bridge.push_log("info", "pointer", "Restored previous AI voice audio state");
    }
}

#[tauri::command]
async fn set_pointer_enabled(
    app_handle: AppHandle,
    app: State<'_, ManagedApp>,
    enabled: bool,
) -> Result<PointerSettings, String> {
    app.bridge.pointer_settings.write().enabled = enabled;
    let res = sync_pointer_overlay(&app_handle, &app.bridge)?;
    sync_pointer_voice_mute(app.bridge.clone(), app.bluetooth.clone()).await;
    Ok(res)
}

#[tauri::command]
async fn update_pointer_settings(
    app_handle: AppHandle,
    app: State<'_, ManagedApp>,
    settings: PointerSettings,
) -> Result<PointerSettings, String> {
    *app.bridge.pointer_settings.write() = settings;
    let res = sync_pointer_overlay(&app_handle, &app.bridge)?;
    sync_pointer_voice_mute(app.bridge.clone(), app.bluetooth.clone()).await;
    Ok(res)
}

#[tauri::command]
async fn inject_pointer_instructions(
    app: State<'_, ManagedApp>,
    custom_prompt: Option<String>,
) -> Result<String, String> {
    spawn_silent_mic_instruction_injection(app.bridge.clone(), custom_prompt)
}

#[tauri::command]
fn test_pointer_directive(app: State<'_, ManagedApp>, text: String) {
    app.bridge.push_caption("ai", text, true, "pointer-test");
}

#[tauri::command]
fn clear_pointer_highlights(app: State<'_, ManagedApp>) {
    app.bridge.clear_pointer_highlights();
}

#[tauri::command]
fn get_logs(app: State<'_, ManagedApp>) -> Vec<LogEntry> {
    app.bridge.logs.read().iter().cloned().collect()
}

#[tauri::command]
async fn get_adb_info(app: State<'_, ManagedApp>) -> Result<AdbStatus, String> {
    let port = app.bridge.port;
    tokio::task::spawn_blocking(move || get_adb_status(port))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn adb_enable_usb_tunnel(
    app: State<'_, ManagedApp>,
    serial: Option<String>,
) -> Result<String, String> {
    let bridge = app.bridge.clone();
    tokio::task::spawn_blocking(move || enable_usb_reverse(&bridge, serial.as_deref()))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn adb_spawn_virtual_display(
    app: State<'_, ManagedApp>,
    serial: String,
    target_app: String,
) -> Result<String, String> {
    let bridge = app.bridge.clone();
    tokio::task::spawn_blocking(move || {
        spawn_background_virtual_display(&bridge, &serial, &target_app)
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn adb_stop_virtual_display(
    app: State<'_, ManagedApp>,
    serial: String,
) -> Result<String, String> {
    let bridge = app.bridge.clone();
    tokio::task::spawn_blocking(move || stop_background_virtual_display(&bridge, &serial))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn get_bluetooth_status(app: State<'_, ManagedApp>) -> Result<BluetoothSinkStatus, String> {
    let bt = app.bluetooth.clone();
    tokio::task::spawn_blocking(move || bt.list_status())
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn connect_bluetooth_sink(
    app: State<'_, ManagedApp>,
    device_id: String,
    device_name: String,
) -> Result<String, String> {
    let bt = app.bluetooth.clone();
    let bridge = app.bridge.clone();
    tokio::task::spawn_blocking(move || bt.connect(&bridge, &device_id, &device_name))
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn set_bluetooth_sink_volume(
    app: State<'_, ManagedApp>,
    volume: f32,
) -> Result<BluetoothSinkStatus, String> {
    let bt = app.bluetooth.clone();
    let bridge = app.bridge.clone();
    tokio::task::spawn_blocking(move || bt.set_volume(&bridge, volume))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
async fn set_bluetooth_sink_muted(
    app: State<'_, ManagedApp>,
    muted: bool,
) -> Result<BluetoothSinkStatus, String> {
    let bt = app.bluetooth.clone();
    let bridge = app.bridge.clone();
    tokio::task::spawn_blocking(move || bt.set_muted(&bridge, muted))
        .await
        .map_err(|e| e.to_string())
}

#[tauri::command]
fn disconnect_bluetooth_sink(app: State<'_, ManagedApp>) {
    app.bluetooth.disconnect(&app.bridge);
}

/// Opens a System Settings page ("screen", "microphone", "airplay" or "bluetooth"). macOS only.
#[tauri::command]
async fn open_system_settings(pane: String) -> Result<(), String> {
    #[cfg(target_os = "macos")]
    {
        tokio::task::spawn_blocking(move || {
            if pane == "screen" {
                // Makes sure MirrorBridge is listed on the page we are about to open.
                macos::request_screen_capture();
            }
            macos::open_settings(&pane)
        })
        .await
        .map_err(|e| e.to_string())?
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = pane;
        Err("Only available on macOS".to_string())
    }
}

/// macOS applies a new Screen Recording grant only after the app restarts.
#[tauri::command]
fn restart_app(app_handle: AppHandle) {
    app_handle.restart();
}

#[tauri::command]
fn start_direct_live(
    app: State<'_, ManagedApp>,
    request: DirectLiveStartRequest,
) -> Result<String, String> {
    app.direct_live.start(app.bridge.clone(), request)
}

#[tauri::command]
fn stop_direct_live(app: State<'_, ManagedApp>) {
    app.direct_live.stop(&app.bridge);
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let bridge = BridgeState::new(DEFAULT_BRIDGE_PORT);
    let audio = AudioController::spawn(bridge.clone());
    let bluetooth = Arc::new(BluetoothSinkManager::new());
    let direct_live = DirectLiveController::new();

    let managed = ManagedApp {
        bridge: bridge.clone(),
        audio,
        bluetooth,
        direct_live,
    };

    tauri::Builder::default()
        .manage(managed)
        .on_window_event(|window, event| {
            if window.label() == "main" {
                if let tauri::WindowEvent::CloseRequested { .. } = event {
                    if let Some(overlay) = window.app_handle().get_webview_window("caption-overlay")
                    {
                        let _ = overlay.close();
                    }
                    if let Some(pointer_win) =
                        window.app_handle().get_webview_window(POINTER_WINDOW_LABEL)
                    {
                        let _ = pointer_win.close();
                    }
                }
            }
        })
        .setup(move |app| {
            let b_capture = bridge.clone();
            let b_server = bridge.clone();
            let b_mdns = bridge.clone();

            #[cfg(target_os = "macos")]
            {
                let handle = app.handle().clone();
                macos::spawn_watcher(bridge.clone(), move || {
                    handle.state::<ManagedApp>().audio.reconfigure();
                });
            }
            #[cfg(not(target_os = "macos"))]
            {
                let handle = app.handle().clone();
                audio::spawn_device_watcher(bridge.clone(), move || {
                    handle.state::<ManagedApp>().audio.reconfigure();
                });
            }

            start_mdns_service(b_mdns);
            tauri::async_runtime::spawn(async move {
                spawn_bridge_server(b_server);
                spawn_capture_loop(b_capture);
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            get_telemetry,
            get_pairing_info,
            regenerate_pin,
            get_latest_frame,
            get_monitors,
            get_windows,
            get_audio_devices,
            update_config,
            set_streaming_active,
            set_ptt_pressed,
            calibrate_noise_gate,
            get_caption_snapshot,
            set_caption_overlay_visible,
            update_caption_settings,
            push_caption_text,
            clear_captions,
            get_pointer_snapshot,
            set_pointer_enabled,
            update_pointer_settings,
            inject_pointer_instructions,
            test_pointer_directive,
            clear_pointer_highlights,
            get_logs,
            get_adb_info,
            adb_enable_usb_tunnel,
            adb_spawn_virtual_display,
            adb_stop_virtual_display,
            get_bluetooth_status,
            connect_bluetooth_sink,
            set_bluetooth_sink_volume,
            set_bluetooth_sink_muted,
            disconnect_bluetooth_sink,
            open_system_settings,
            restart_app,
            start_direct_live,
            stop_direct_live,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MirrorBridge desktop application");
}
