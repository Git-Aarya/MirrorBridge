import { invoke } from "@tauri-apps/api/core";
import type {
  AdbStatus,
  AudioDevicesResponse,
  BluetoothSinkStatus,
  BridgeConfig,
  CaptionOverlaySettings,
  CaptionSnapshot,
  DirectLiveStartRequest,
  LogEntry,
  MonitorInfo,
  WindowInfo,
  PairingInfo,
  PointerSettings,
  PointerSnapshot,
  PreviewFrameResponse,
  SettingsPane,
  TelemetrySnapshot,
} from "./types";

declare global {
  interface Window {
    __TAURI_INTERNALS__?: unknown;
  }
}

export function isTauriRuntime(): boolean {
  return typeof window !== "undefined" && Boolean(window.__TAURI_INTERNALS__);
}

// Lightweight preview mock when opening Vite in a plain web browser outside Tauri
let previewConfig: BridgeConfig = {
  monitor_id: 0,
  capture_mode: "display",
  window_id: null,
  fps: 6,
  max_width: 1280,
  jpeg_quality: 74,
  delta_skip_enabled: true,
  shutter_active: false,
  frame_frozen: false,
  mic_to_phone_enabled: true,
  phone_to_pc_enabled: true,
  audio_input_device: null,
  audio_output_device: null,
  mic_passthrough_device: null,
  mic_muted: false,
  ptt_mode: false,
  ptt_pressed: false,
  mic_noise_gate: 0.12,
  auto_noise_gate: true,
  mic_gain: 1.0,
  output_gain: 1.0,
};
let previewStreaming = true;
let previewPin = "482910";
let previewCaptions: CaptionOverlaySettings = {
  visible: false,
  font_size: "md",
  opacity: 0.78,
  locked: false,
};
let previewPointer: PointerSettings = {
  enabled: false,
  coord_mode: "precision",
  send_grid_to_ai: true,
  show_ai_banner: true,
  grid_density: "fine",
  mute_ai_voice: true,
  inject_output_device: null,
  filter_captions: true,
  hide_from_capture: true,
  highlight_ttl_ms: 8000,
  grid_cols: 19,
  grid_rows: 12,
  direct_silent_text_only: false,
};

function mockTelemetry(): TelemetrySnapshot {
  return {
    screen_permission: true,
    mic_permission: "granted",
    audio_device_rev: 0,
    active_input_device: "Headset Microphone (Preview)",
    active_output_device: "Headset Earphone (Preview)",
    active_passthrough_device: previewConfig.mic_passthrough_device,
    streaming_active: previewStreaming,
    host_os: "windows",
    host_name: "PREVIEW-HOST",
    lan_ip: "192.168.1.42",
    port: 7878,
    pin: previewPin,
    rtt_ms: 11,
    actual_fps: previewStreaming && !previewConfig.shutter_active ? previewConfig.fps : 0,
    video_kbps: previewStreaming && !previewConfig.shutter_active ? 412.5 : 0,
    audio_kbps: previewStreaming ? 256.0 : 0,
    frames_sent: 1284,
    frames_skipped: 842,
    audio_tx_packets: 9120,
    audio_rx_packets: 8910,
    mic_rms: previewConfig.mic_muted ? 0 : 0.08 + Math.random() * 0.14,
    speaker_rms: previewConfig.phone_to_pc_enabled ? 0.05 + Math.random() * 0.16 : 0,
    loopback_rms: 0.04,
    ambient_noise_floor: 0.018,
    effective_noise_gate: previewConfig.mic_noise_gate,
    gate_open: false,
    calibrating_gate: false,
    bt_echo_guard_active: false,
    caption_overlay_visible: previewCaptions.visible,
    pointer_mode_enabled: previewPointer.enabled,
    pointer_grid_label: "0–100 Precision Ruler",
    mic_injecting: false,
    mic_inject_status: "",
    jitter_buffer_ms: 28.4,
    frame_width: 1280,
    frame_height: 720,
    connected_client: null,
    direct_live: {
      active: false,
      provider: "gemini",
      model: "models/gemini-2.0-flash-exp",
      state: "idle",
      last_transcript: "",
      frames_sent: 0,
    },
    config: { ...previewConfig },
  };
}

export const bridgeApi = {
  async getTelemetry(): Promise<TelemetrySnapshot> {
    if (!isTauriRuntime()) return mockTelemetry();
    return invoke<TelemetrySnapshot>("get_telemetry");
  },

  async getPairingInfo(): Promise<PairingInfo> {
    if (!isTauriRuntime()) {
      const url = `http://192.168.1.42:7878/?pin=${previewPin}`;
      return {
        lan_ip: "192.168.1.42",
        port: 7878,
        pin: previewPin,
        web_url: url,
        deep_link_uri: `mirrorbridge://connect?host=192.168.1.42&port=7878&pin=${previewPin}&web=${url}`,
        usb_ws_url: "ws://127.0.0.1:7878/ws",
        qr_svg: `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><rect width="100" height="100" fill="#0f1013"/><rect x="12" y="12" width="24" height="24" fill="#f5f5f7"/><rect x="64" y="12" width="24" height="24" fill="#f5f5f7"/><rect x="12" y="64" width="24" height="24" fill="#f5f5f7"/><rect x="44" y="44" width="12" height="12" fill="#0047ff"/></svg>`,
      };
    }
    return invoke<PairingInfo>("get_pairing_info");
  },

  async regeneratePin(): Promise<PairingInfo> {
    if (!isTauriRuntime()) {
      previewPin = String(Math.floor(100000 + Math.random() * 900000));
      return bridgeApi.getPairingInfo();
    }
    return invoke<PairingInfo>("regenerate_pin");
  },

  async getLatestFrame(sinceMs?: number | null): Promise<PreviewFrameResponse | null> {
    if (!isTauriRuntime()) return null;
    return invoke<PreviewFrameResponse | null>("get_latest_frame", {
      sinceMs: sinceMs ?? null,
    });
  },

  async getWindows(): Promise<WindowInfo[]> {
    if (!isTauriRuntime()) return [];
    return invoke<WindowInfo[]>("get_windows");
  },

  async getMonitors(): Promise<MonitorInfo[]> {
    if (!isTauriRuntime()) {
      return [
        { id: 0, name: "Primary Display", width: 2560, height: 1440, x: 0, y: 0, is_primary: true },
      ];
    }
    return invoke<MonitorInfo[]>("get_monitors");
  },

  async getAudioDevices(): Promise<AudioDevicesResponse> {
    if (!isTauriRuntime()) {
      return {
        inputs: [{ name: "Headset Microphone (Preview)", is_default: true, sample_rate: 48000, channels: 1 }],
        outputs: [
          { name: "Headset Earphone (Preview)", is_default: true, sample_rate: 48000, channels: 2 },
          { name: "Laptop Built-in Speakers (Preview)", is_default: false, sample_rate: 48000, channels: 2 },
        ],
      };
    }
    return invoke<AudioDevicesResponse>("get_audio_devices");
  },

  async updateConfig(config: BridgeConfig): Promise<TelemetrySnapshot> {
    if (!isTauriRuntime()) {
      previewConfig = { ...config };
      return mockTelemetry();
    }
    return invoke<TelemetrySnapshot>("update_config", { config });
  },

  async setStreamingActive(active: boolean): Promise<TelemetrySnapshot> {
    if (!isTauriRuntime()) {
      previewStreaming = active;
      return mockTelemetry();
    }
    return invoke<TelemetrySnapshot>("set_streaming_active", { active });
  },

  async setPttPressed(pressed: boolean): Promise<void> {
    if (!isTauriRuntime()) {
      previewConfig.ptt_pressed = pressed;
      return;
    }
    return invoke("set_ptt_pressed", { pressed });
  },

  async calibrateNoiseGate(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("calibrate_noise_gate");
  },

  async getCaptionSnapshot(): Promise<CaptionSnapshot> {
    if (!isTauriRuntime()) {
      return {
        settings: { ...previewCaptions },
        entries: [],
      };
    }
    return invoke<CaptionSnapshot>("get_caption_snapshot");
  },

  async setCaptionOverlayVisible(visible: boolean): Promise<CaptionOverlaySettings> {
    if (!isTauriRuntime()) {
      previewCaptions = { ...previewCaptions, visible };
      return previewCaptions;
    }
    return invoke<CaptionOverlaySettings>("set_caption_overlay_visible", { visible });
  },

  async updateCaptionSettings(
    settings: CaptionOverlaySettings,
  ): Promise<CaptionOverlaySettings> {
    if (!isTauriRuntime()) {
      previewCaptions = { ...settings };
      return previewCaptions;
    }
    return invoke<CaptionOverlaySettings>("update_caption_settings", { settings });
  },

  async pushCaptionText(speaker: string, text: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("push_caption_text", { speaker, text });
  },

  async clearCaptions(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("clear_captions");
  },

  async getPointerSnapshot(): Promise<PointerSnapshot> {
    if (!isTauriRuntime()) {
      return {
        settings: { ...previewPointer },
        highlights: [],
        priming_prompt:
          "MirrorBridge Precision Pointer is active. My screen has 0-to-100 coordinate rulers along all four edges.",
        mic_injecting: false,
        mic_inject_status: "",
        active_injection_route: "unrooted-blocked",
        active_injection_note:
          "Unrooted phone blocks software mic injection — select Laptop Speakers or copy Gem Prompt.",
        ai_voice_muted: false,
      };
    }
    return invoke<PointerSnapshot>("get_pointer_snapshot");
  },

  async setPointerEnabled(enabled: boolean): Promise<PointerSettings> {
    if (!isTauriRuntime()) {
      previewPointer = { ...previewPointer, enabled };
      return previewPointer;
    }
    return invoke<PointerSettings>("set_pointer_enabled", { enabled });
  },

  async updatePointerSettings(settings: PointerSettings): Promise<PointerSettings> {
    if (!isTauriRuntime()) {
      previewPointer = { ...settings };
      return previewPointer;
    }
    return invoke<PointerSettings>("update_pointer_settings", { settings });
  },

  async injectPointerInstructions(customPrompt?: string): Promise<string> {
    if (!isTauriRuntime()) return "Preview mode — launch native binary for silent mic TTS.";
    return invoke<string>("inject_pointer_instructions", {
      customPrompt: customPrompt ?? null,
    });
  },

  async testPointerDirective(text: string): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("test_pointer_directive", { text });
  },

  async clearPointerHighlights(): Promise<void> {
    if (!isTauriRuntime()) return;
    return invoke("clear_pointer_highlights");
  },

  async getLogs(): Promise<LogEntry[]> {
    if (!isTauriRuntime()) {
      return [
        {
          ts_ms: Date.now(),
          level: "info",
          category: "system",
          message: "Running in browser preview mode (launch Tauri binary for native capture & audio).",
        },
      ];
    }
    return invoke<LogEntry[]>("get_logs");
  },

  async getAdbInfo(): Promise<AdbStatus> {
    if (!isTauriRuntime()) {
      return {
        adb_available: false,
        adb_path: null,
        devices: [],
        virtual_display_active: false,
        virtual_display_id: null,
      };
    }
    return invoke<AdbStatus>("get_adb_info");
  },

  async adbEnableUsbTunnel(serial?: string): Promise<string> {
    return invoke<string>("adb_enable_usb_tunnel", { serial: serial ?? null });
  },

  async adbSpawnVirtualDisplay(serial: string, targetApp: string): Promise<string> {
    return invoke<string>("adb_spawn_virtual_display", { serial, targetApp });
  },

  async adbStopVirtualDisplay(serial: string): Promise<string> {
    return invoke<string>("adb_stop_virtual_display", { serial });
  },

  async getBluetoothStatus(): Promise<BluetoothSinkStatus> {
    if (!isTauriRuntime()) {
      return {
        supported: true,
        platform_note: "Launch native Windows MirrorBridge binary to enumerate paired Bluetooth phones.",
        active_device_id: null,
        active_device_name: null,
        volume: 1.0,
        muted: false,
        devices: [],
      };
    }
    return invoke<BluetoothSinkStatus>("get_bluetooth_status");
  },

  async connectBluetoothSink(deviceId: string, deviceName: string): Promise<string> {
    return invoke<string>("connect_bluetooth_sink", { deviceId, deviceName });
  },

  async setBluetoothSinkVolume(volume: number): Promise<BluetoothSinkStatus> {
    return invoke<BluetoothSinkStatus>("set_bluetooth_sink_volume", { volume });
  },

  async setBluetoothSinkMuted(muted: boolean): Promise<BluetoothSinkStatus> {
    return invoke<BluetoothSinkStatus>("set_bluetooth_sink_muted", { muted });
  },

  async disconnectBluetoothSink(): Promise<void> {
    return invoke("disconnect_bluetooth_sink");
  },

  async openSystemSettings(pane: SettingsPane): Promise<void> {
    return invoke("open_system_settings", { pane });
  },

  async restartApp(): Promise<void> {
    return invoke("restart_app");
  },

  async startDirectLive(request: DirectLiveStartRequest): Promise<string> {
    return invoke<string>("start_direct_live", { request });
  },

  async stopDirectLive(): Promise<void> {
    return invoke("stop_direct_live");
  },
};
