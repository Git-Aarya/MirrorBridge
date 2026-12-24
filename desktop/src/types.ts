export interface BridgeConfig {
  monitor_id: number | null;
  fps: number;
  max_width: number;
  jpeg_quality: number;
  delta_skip_enabled: boolean;
  shutter_active: boolean;
  frame_frozen: boolean;
  mic_to_phone_enabled: boolean;
  phone_to_pc_enabled: boolean;
  audio_input_device: string | null;
  audio_output_device: string | null;
  mic_muted: boolean;
  ptt_mode: boolean;
  ptt_pressed: boolean;
  mic_noise_gate: number;
  auto_noise_gate: boolean;
  mic_gain: number;
  output_gain: number;
}

export interface CaptionEntry {
  id: number;
  ts_ms: number;
  speaker: string;
  text: string;
  is_final: boolean;
  source: string;
}

export interface CaptionOverlaySettings {
  visible: boolean;
  font_size: "sm" | "md" | "lg" | string;
  opacity: number;
  stt_mode: "local_windows" | "gemini_stt" | "relay_only" | string;
  locked: boolean;
  show_waveform: boolean;
}

export interface CaptionSnapshot {
  settings: CaptionOverlaySettings;
  entries: CaptionEntry[];
  ai_speaking: boolean;
  user_speaking: boolean;
  loopback_rms: number;
  mic_rms: number;
  stt_active: boolean;
  stt_status: string;
  has_stt_api_key: boolean;
}

export interface ClientCapabilities {
  screen_viewer: boolean;
  audio_playback_capture: boolean;
  youtube_uid_exclusion: boolean;
  lsposed_hooks: boolean;
  pip: boolean;
}

export interface ClientRuntimeStatus {
  audio_capture_active: boolean;
  youtube_excluded: boolean;
  lsposed_connected: boolean;
  pip_active: boolean;
  target_app: string;
}

export interface ConnectedClientInfo {
  session_id: string;
  device_name: string;
  platform: string;
  remote_addr: string;
  via_usb_adb: boolean;
  connected_at_ms: number;
  capabilities: ClientCapabilities;
  status: ClientRuntimeStatus;
}

export interface DirectLiveStatus {
  active: boolean;
  provider: string;
  model: string;
  state: string;
  last_transcript: string;
  frames_sent: number;
}

export interface TelemetrySnapshot {
  streaming_active: boolean;
  host_os: string;
  host_name: string;
  lan_ip: string;
  port: number;
  pin: string;
  rtt_ms: number;
  actual_fps: number;
  video_kbps: number;
  audio_kbps: number;
  frames_sent: number;
  frames_skipped: number;
  audio_tx_packets: number;
  audio_rx_packets: number;
  mic_rms: number;
  speaker_rms: number;
  loopback_rms: number;
  ambient_noise_floor: number;
  effective_noise_gate: number;
  gate_open: boolean;
  calibrating_gate: boolean;
  bt_echo_guard_active: boolean;
  caption_overlay_visible: boolean;
  jitter_buffer_ms: number;
  frame_width: number;
  frame_height: number;
  connected_client: ConnectedClientInfo | null;
  direct_live: DirectLiveStatus;
  config: BridgeConfig;
}

export interface PairingInfo {
  lan_ip: string;
  port: number;
  pin: string;
  web_url: string;
  deep_link_uri: string;
  usb_ws_url: string;
  qr_svg: string;
}

export interface PreviewFrameResponse {
  data_url: string;
  width: number;
  height: number;
  timestamp_ms: number;
}

export interface MonitorInfo {
  id: number;
  name: string;
  width: number;
  height: number;
  x: number;
  y: number;
  is_primary: boolean;
}

export interface AudioDeviceInfo {
  name: string;
  is_default: boolean;
  sample_rate: number;
  channels: number;
}

export interface AudioDevicesResponse {
  inputs: AudioDeviceInfo[];
  outputs: AudioDeviceInfo[];
}

export interface LogEntry {
  ts_ms: number;
  level: string;
  category: string;
  message: string;
}

export interface AdbDevice {
  serial: string;
  state: string;
  model: string;
  product: string;
  reverse_active: boolean;
}

export interface AdbStatus {
  adb_available: boolean;
  adb_path: string | null;
  devices: AdbDevice[];
  virtual_display_active: boolean;
  virtual_display_id: number | null;
}

export interface BluetoothAudioDevice {
  id: string;
  name: string;
  connected: boolean;
}

export interface BluetoothSinkStatus {
  supported: boolean;
  platform_note: string;
  active_device_id: string | null;
  active_device_name: string | null;
  devices: BluetoothAudioDevice[];
}

export interface DirectLiveStartRequest {
  provider: "gemini" | "openai";
  api_key: string;
  model?: string;
  system_instruction?: string;
  frame_fps?: number;
}
