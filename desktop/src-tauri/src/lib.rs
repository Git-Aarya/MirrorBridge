pub mod adb;
pub mod audio;
pub mod bluetooth;
pub mod capture;
pub mod direct_live;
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
use capture::{list_monitors, spawn_capture_loop, MonitorInfo};
use direct_live::{DirectLiveController, DirectLiveStartRequest};
use serde::{Deserialize, Serialize};
use server::{build_pairing_info, spawn_bridge_server, start_mdns_service, PairingInfo};
use state::{BridgeConfig, BridgeState, LogEntry, TelemetrySnapshot, DEFAULT_BRIDGE_PORT};
use std::sync::atomic::Ordering;
use std::sync::Arc;
use tauri::State;

pub struct ManagedApp {
    pub bridge: Arc<BridgeState>,
    pub audio: AudioController,
    pub bluetooth: BluetoothSinkManager,
    pub direct_live: DirectLiveController,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PreviewFrameResponse {
    pub data_url: String,
    pub width: u32,
    pub height: u32,
    pub timestamp_ms: u64,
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
fn get_latest_frame(app: State<'_, ManagedApp>) -> Option<PreviewFrameResponse> {
    let guard = app.bridge.latest_frame.read();
    guard.as_ref().map(|f| PreviewFrameResponse {
        data_url: format!("data:image/jpeg;base64,{}", BASE64.encode(&f.jpeg)),
        width: f.width,
        height: f.height,
        timestamp_ms: f.timestamp_ms,
    })
}

#[tauri::command]
fn get_monitors() -> Result<Vec<MonitorInfo>, String> {
    list_monitors()
}

#[tauri::command]
fn get_audio_devices() -> AudioDevicesResponse {
    list_audio_devices()
}

#[tauri::command]
fn update_config(app: State<'_, ManagedApp>, config: BridgeConfig) -> TelemetrySnapshot {
    let audio_changed = {
        let prev = app.bridge.config.read();
        prev.audio_input_device != config.audio_input_device
            || prev.audio_output_device != config.audio_output_device
    };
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

    app.bridge.snapshot()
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
fn get_logs(app: State<'_, ManagedApp>) -> Vec<LogEntry> {
    app.bridge.logs.read().iter().cloned().collect()
}

#[tauri::command]
fn get_adb_info(app: State<'_, ManagedApp>) -> AdbStatus {
    get_adb_status(app.bridge.port)
}

#[tauri::command]
fn adb_enable_usb_tunnel(
    app: State<'_, ManagedApp>,
    serial: Option<String>,
) -> Result<String, String> {
    enable_usb_reverse(&app.bridge, serial.as_deref())
}

#[tauri::command]
fn adb_spawn_virtual_display(
    app: State<'_, ManagedApp>,
    serial: String,
    target_app: String,
) -> Result<String, String> {
    spawn_background_virtual_display(&app.bridge, &serial, &target_app)
}

#[tauri::command]
fn adb_stop_virtual_display(
    app: State<'_, ManagedApp>,
    serial: String,
) -> Result<String, String> {
    stop_background_virtual_display(&app.bridge, &serial)
}

#[tauri::command]
fn get_bluetooth_status(app: State<'_, ManagedApp>) -> BluetoothSinkStatus {
    app.bluetooth.list_status()
}

#[tauri::command]
fn connect_bluetooth_sink(
    app: State<'_, ManagedApp>,
    device_id: String,
    device_name: String,
) -> Result<String, String> {
    app.bluetooth.connect(&app.bridge, &device_id, &device_name)
}

#[tauri::command]
fn disconnect_bluetooth_sink(app: State<'_, ManagedApp>) {
    app.bluetooth.disconnect(&app.bridge);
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
    let bluetooth = BluetoothSinkManager::new();
    let direct_live = DirectLiveController::new();

    let managed = ManagedApp {
        bridge: bridge.clone(),
        audio,
        bluetooth,
        direct_live,
    };

    tauri::Builder::default()
        .manage(managed)
        .setup(move |_app| {
            let b_capture = bridge.clone();
            let b_server = bridge.clone();
            let b_mdns = bridge.clone();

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
            get_audio_devices,
            update_config,
            set_streaming_active,
            set_ptt_pressed,
            get_logs,
            get_adb_info,
            adb_enable_usb_tunnel,
            adb_spawn_virtual_display,
            adb_stop_virtual_display,
            get_bluetooth_status,
            connect_bluetooth_sink,
            disconnect_bluetooth_sink,
            start_direct_live,
            stop_direct_live,
        ])
        .run(tauri::generate_context!())
        .expect("error while running MirrorBridge desktop application");
}
