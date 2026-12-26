use crate::protocol::{
    now_ms, ClientCapabilities, ServerMessage, WireStreamConfig, TARGET_AUDIO_CHANNELS,
    TARGET_AUDIO_SAMPLE_RATE,
};
use parking_lot::{Mutex, RwLock};
use rand::Rng;
use serde::{Deserialize, Serialize};
use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::Arc;
use tokio::sync::broadcast;

pub const DEFAULT_BRIDGE_PORT: u16 = 7878;
pub const DEFAULT_NOISE_GATE: f32 = 0.12;
const MAX_PHONE_AUDIO_RING_SAMPLES: usize = 16_000; // 1 second safety ceiling; normal jitter ~40ms
const MAX_LOG_ENTRIES: usize = 120;
const MAX_CAPTION_ENTRIES: usize = 24;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeConfig {
    pub monitor_id: Option<u32>,
    #[serde(default = "default_capture_mode")]
    pub capture_mode: String,
    #[serde(default)]
    pub window_id: Option<u32>,
    pub fps: u32,
    pub max_width: u32,
    pub jpeg_quality: u8,
    pub delta_skip_enabled: bool,
    pub shutter_active: bool,
    pub frame_frozen: bool,
    pub mic_to_phone_enabled: bool,
    pub phone_to_pc_enabled: bool,
    pub audio_input_device: Option<String>,
    pub audio_output_device: Option<String>,
    #[serde(default)]
    pub mic_passthrough_device: Option<String>,
    pub mic_muted: bool,
    pub ptt_mode: bool,
    pub ptt_pressed: bool,
    pub mic_noise_gate: f32,
    #[serde(default = "default_true")]
    pub auto_noise_gate: bool,
    pub mic_gain: f32,
    pub output_gain: f32,
}

fn default_true() -> bool {
    true
}

fn default_capture_mode() -> String {
    "display".to_string()
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            monitor_id: None,
            capture_mode: default_capture_mode(),
            window_id: None,
            fps: 6,
            max_width: 1280,
            jpeg_quality: 74,
            delta_skip_enabled: true,
            shutter_active: false,
            frame_frozen: false,
            mic_to_phone_enabled: true,
            phone_to_pc_enabled: true,
            audio_input_device: None,
            audio_output_device: None,
            mic_passthrough_device: None,
            mic_muted: false,
            ptt_mode: false,
            ptt_pressed: false,
            mic_noise_gate: DEFAULT_NOISE_GATE,
            auto_noise_gate: true,
            mic_gain: 1.0,
            output_gain: 1.0,
        }
    }
}

impl BridgeConfig {
    pub fn to_wire(&self) -> WireStreamConfig {
        WireStreamConfig {
            fps: self.fps,
            max_width: self.max_width,
            jpeg_quality: self.jpeg_quality,
            audio_sample_rate: TARGET_AUDIO_SAMPLE_RATE,
            audio_channels: TARGET_AUDIO_CHANNELS,
            shutter_active: self.shutter_active,
            mic_to_phone_enabled: self.mic_to_phone_enabled,
            phone_to_pc_enabled: self.phone_to_pc_enabled,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LatestFrame {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
    pub timestamp_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ClientRuntimeStatus {
    pub audio_capture_active: bool,
    pub youtube_excluded: bool,
    pub lsposed_connected: bool,
    pub pip_active: bool,
    pub target_app: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConnectedClientInfo {
    pub session_id: String,
    pub device_name: String,
    pub platform: String,
    pub remote_addr: String,
    pub via_usb_adb: bool,
    pub connected_at_ms: u64,
    pub capabilities: ClientCapabilities,
    pub status: ClientRuntimeStatus,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LogEntry {
    pub ts_ms: u64,
    pub level: String,
    pub category: String,
    pub message: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionEntry {
    pub id: u64,
    pub ts_ms: u64,
    pub speaker: String, // "ai" | "user" | "system"
    pub text: String,
    pub is_final: bool,
    pub source: String, // "direct" | "phone" | "windows-stt" | "gemini-stt" | "manual"
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionOverlaySettings {
    pub visible: bool,
    pub font_size: String, // "sm" | "md" | "lg"
    pub opacity: f32,      // 0.45..=0.95
    pub locked: bool,
}

impl Default for CaptionOverlaySettings {
    fn default() -> Self {
        Self {
            visible: false,
            font_size: "md".to_string(),
            opacity: 0.78,
            locked: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CaptionSnapshot {
    pub settings: CaptionOverlaySettings,
    pub entries: Vec<CaptionEntry>,
}

fn default_coord_mode() -> String {
    "precision".to_string()
}

fn default_grid_density() -> String {
    "fine".to_string()
}

fn default_show_ai_banner() -> bool {
    true
}

fn default_mute_ai_voice() -> bool {
    true
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointerSettings {
    pub enabled: bool,
    #[serde(default = "default_coord_mode")]
    pub coord_mode: String, // "precision" (0..100 continuous ruler) | "grid" (A..Z alpha grid)
    pub send_grid_to_ai: bool,
    #[serde(default = "default_show_ai_banner")]
    pub show_ai_banner: bool,
    #[serde(default = "default_grid_density")]
    pub grid_density: String, // "standard" | "fine" | "ultra"
    #[serde(default = "default_mute_ai_voice")]
    pub mute_ai_voice: bool,
    #[serde(default)]
    pub inject_output_device: Option<String>,
    pub filter_captions: bool,
    pub hide_from_capture: bool,
    pub highlight_ttl_ms: u64,
    pub grid_cols: u8,
    pub grid_rows: u8,
    pub direct_silent_text_only: bool,
}

impl Default for PointerSettings {
    fn default() -> Self {
        Self {
            enabled: false,
            coord_mode: "precision".to_string(),
            send_grid_to_ai: true,
            show_ai_banner: true,
            grid_density: "fine".to_string(),
            mute_ai_voice: true,
            inject_output_device: None,
            filter_captions: true,
            hide_from_capture: true,
            highlight_ttl_ms: 8000,
            grid_cols: 19,
            grid_rows: 12,
            direct_silent_text_only: false,
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointerHighlight {
    pub id: u64,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub label: String,
    pub style: String, // "ring" | "box"
    pub raw_key: String,
    pub created_at_ms: u64,
    pub expires_at_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PointerSnapshot {
    pub settings: PointerSettings,
    pub highlights: Vec<PointerHighlight>,
    pub priming_prompt: String,
    pub mic_injecting: bool,
    pub mic_inject_status: String,
    pub active_injection_route: String,
    pub active_injection_note: String,
    pub ai_voice_muted: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct DirectLiveStatus {
    pub active: bool,
    pub provider: String,
    pub model: String,
    pub state: String,
    pub last_transcript: String,
    pub frames_sent: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TelemetrySnapshot {
    pub streaming_active: bool,
    pub host_os: String,
    pub host_name: String,
    pub lan_ip: String,
    pub port: u16,
    pub pin: String,
    pub rtt_ms: u64,
    pub actual_fps: f32,
    pub video_kbps: f32,
    pub audio_kbps: f32,
    pub frames_sent: u64,
    pub frames_skipped: u64,
    pub audio_tx_packets: u64,
    pub audio_rx_packets: u64,
    pub mic_rms: f32,
    pub speaker_rms: f32,
    pub loopback_rms: f32,
    pub ambient_noise_floor: f32,
    pub effective_noise_gate: f32,
    pub gate_open: bool,
    pub calibrating_gate: bool,
    pub bt_echo_guard_active: bool,
    pub caption_overlay_visible: bool,
    pub pointer_mode_enabled: bool,
    pub pointer_grid_label: String,
    pub mic_injecting: bool,
    pub mic_inject_status: String,
    pub jitter_buffer_ms: f32,
    pub frame_width: u32,
    pub frame_height: u32,
    pub connected_client: Option<ConnectedClientInfo>,
    pub direct_live: DirectLiveStatus,
    /// False only on macOS while Screen Recording permission is missing.
    pub screen_permission: bool,
    /// "granted", "denied", "not_determined" or "unknown" (always "granted" off macOS).
    pub mic_permission: String,
    /// Bumped whenever the active audio devices change, so the HUD can refresh its lists.
    pub audio_device_rev: u64,
    pub active_input_device: String,
    pub active_output_device: String,
    pub active_passthrough_device: Option<String>,
    pub config: BridgeConfig,
}

pub struct BridgeState {
    pub port: u16,
    pub host_name: String,
    pub host_os: String,
    pub lan_ip: RwLock<String>,
    pub pin: RwLock<String>,
    pub config: RwLock<BridgeConfig>,
    pub streaming_active: AtomicBool,
    pub latest_frame: RwLock<Option<LatestFrame>>,
    pub connected_client: RwLock<Option<ConnectedClientInfo>>,
    pub direct_live: RwLock<DirectLiveStatus>,

    // Floating caption overlay state (populated directly from Android app / Direct Live text)
    pub caption_settings: RwLock<CaptionOverlaySettings>,
    pub captions: RwLock<VecDeque<CaptionEntry>>,
    pub caption_seq: AtomicU64,

    // Optional Pointer / Screen Highlight Guidance Mode (off by default)
    pub pointer_settings: RwLock<PointerSettings>,
    pub pointer_highlights: RwLock<Vec<PointerHighlight>>,
    pub pointer_seq: AtomicU64,
    pub pointer_frame_rev: AtomicU64,
    pub last_frame_content_rect: RwLock<(f32, f32, f32, f32)>,
    pub pointer_mute_applied: AtomicBool,
    pub pointer_prev_bt_muted: AtomicBool,
    pub pointer_prev_headset_enabled: AtomicBool,
    pub mic_injecting: AtomicBool,
    pub mic_inject_status: RwLock<String>,

    // Broadcast channels for media & control
    pub video_tx: broadcast::Sender<Arc<Vec<u8>>>,
    pub pc_mic_tx: broadcast::Sender<Arc<Vec<u8>>>,
    pub direct_mic_tx: broadcast::Sender<Arc<Vec<i16>>>,
    pub direct_text_tx: broadcast::Sender<String>,
    pub control_tx: broadcast::Sender<String>,

    // Incoming Phone AI / Direct Live voice ring buffer (16 kHz mono i16) -> PC headset
    pub phone_audio_ring: Mutex<VecDeque<i16>>,
    // Live PC Headset Mic pass-through ring buffer (16 kHz mono i16) -> secondary PC speaker / USB / HFP AG
    pub mic_passthrough_ring: Mutex<VecDeque<i16>>,
    pub mic_passthrough_active: AtomicBool,
    pub active_input_device: RwLock<String>,
    pub active_output_device: RwLock<String>,
    pub active_passthrough_device: RwLock<Option<String>>,

    // Adaptive noise gate & Bluetooth audio guard state
    pub ambient_noise_floor_bits: AtomicU64,
    pub effective_noise_gate_bits: AtomicU64,
    pub gate_open: AtomicBool,
    pub calibration_until_ms: AtomicU64,
    pub bt_echo_guard_active: AtomicBool,

    // Atomic / lightweight telemetry metrics
    pub rtt_ms: AtomicU64,
    pub frames_sent: AtomicU64,
    pub frames_skipped: AtomicU64,
    pub audio_tx_packets: AtomicU64,
    pub audio_rx_packets: AtomicU64,
    pub video_bytes_window: AtomicU64,
    pub audio_bytes_window: AtomicU64,
    pub actual_fps_x10: AtomicU64,
    pub video_kbps_x10: AtomicU64,
    pub audio_kbps_x10: AtomicU64,
    pub mic_rms_bits: AtomicU64,
    pub speaker_rms_bits: AtomicU64,
    pub loopback_rms_bits: AtomicU64,

    pub screen_permission: AtomicBool,
    pub mic_permission: RwLock<String>,
    pub audio_device_rev: AtomicU64,

    pub logs: RwLock<VecDeque<LogEntry>>,
}

#[cfg(target_os = "macos")]
fn initial_screen_permission() -> bool {
    crate::macos::screen_capture_allowed()
}
#[cfg(not(target_os = "macos"))]
fn initial_screen_permission() -> bool {
    true
}

#[cfg(target_os = "macos")]
fn initial_mic_permission() -> String {
    crate::macos::microphone_permission().to_string()
}
#[cfg(not(target_os = "macos"))]
fn initial_mic_permission() -> String {
    "granted".to_string()
}

impl BridgeState {
    pub fn new(port: u16) -> Arc<Self> {
        let host_name = hostname::get()
            .ok()
            .and_then(|s| s.into_string().ok())
            .unwrap_or_else(|| "MirrorBridge-Host".to_string());
        let host_os = if cfg!(target_os = "windows") {
            "windows".to_string()
        } else if cfg!(target_os = "macos") {
            "macos".to_string()
        } else {
            "linux".to_string()
        };
        let lan_ip = local_ip_address::local_ip()
            .map(|ip| ip.to_string())
            .unwrap_or_else(|_| "127.0.0.1".to_string());

        let (video_tx, _) = broadcast::channel(16);
        let (pc_mic_tx, _) = broadcast::channel(64);
        let (direct_mic_tx, _) = broadcast::channel(64);
        let (direct_text_tx, _) = broadcast::channel(8);
        let (control_tx, _) = broadcast::channel(32);

        let state = Arc::new(Self {
            port,
            host_name,
            host_os,
            lan_ip: RwLock::new(lan_ip),
            pin: RwLock::new(generate_pin()),
            config: RwLock::new(BridgeConfig::default()),
            streaming_active: AtomicBool::new(true),
            latest_frame: RwLock::new(None),
            connected_client: RwLock::new(None),
            direct_live: RwLock::new(DirectLiveStatus {
                active: false,
                provider: "gemini".to_string(),
                model: "gemini-2.0-flash-exp".to_string(),
                state: "idle".to_string(),
                last_transcript: String::new(),
                frames_sent: 0,
            }),
            caption_settings: RwLock::new(CaptionOverlaySettings::default()),
            captions: RwLock::new(VecDeque::with_capacity(MAX_CAPTION_ENTRIES)),
            caption_seq: AtomicU64::new(1),
            pointer_settings: RwLock::new(PointerSettings::default()),
            pointer_highlights: RwLock::new(Vec::new()),
            pointer_seq: AtomicU64::new(1),
            pointer_frame_rev: AtomicU64::new(0),
            last_frame_content_rect: RwLock::new((0.0, 0.0, 1.0, 1.0)),
            pointer_mute_applied: AtomicBool::new(false),
            pointer_prev_bt_muted: AtomicBool::new(false),
            pointer_prev_headset_enabled: AtomicBool::new(true),
            mic_injecting: AtomicBool::new(false),
            mic_inject_status: RwLock::new(String::new()),
            video_tx,
            pc_mic_tx,
            direct_mic_tx,
            direct_text_tx,
            control_tx,
            phone_audio_ring: Mutex::new(VecDeque::with_capacity(4096)),
            mic_passthrough_ring: Mutex::new(VecDeque::with_capacity(2048)),
            mic_passthrough_active: AtomicBool::new(false),
            active_input_device: RwLock::new(String::new()),
            active_output_device: RwLock::new(String::new()),
            active_passthrough_device: RwLock::new(None),
            ambient_noise_floor_bits: AtomicU64::new(0.015f32.to_bits() as u64),
            effective_noise_gate_bits: AtomicU64::new(DEFAULT_NOISE_GATE.to_bits() as u64),
            gate_open: AtomicBool::new(false),
            calibration_until_ms: AtomicU64::new(0),
            bt_echo_guard_active: AtomicBool::new(false),
            rtt_ms: AtomicU64::new(0),
            frames_sent: AtomicU64::new(0),
            frames_skipped: AtomicU64::new(0),
            audio_tx_packets: AtomicU64::new(0),
            audio_rx_packets: AtomicU64::new(0),
            video_bytes_window: AtomicU64::new(0),
            audio_bytes_window: AtomicU64::new(0),
            actual_fps_x10: AtomicU64::new(0),
            video_kbps_x10: AtomicU64::new(0),
            audio_kbps_x10: AtomicU64::new(0),
            mic_rms_bits: AtomicU64::new(0),
            speaker_rms_bits: AtomicU64::new(0),
            loopback_rms_bits: AtomicU64::new(0),
            screen_permission: AtomicBool::new(initial_screen_permission()),
            mic_permission: RwLock::new(initial_mic_permission()),
            audio_device_rev: AtomicU64::new(0),
            logs: RwLock::new(VecDeque::with_capacity(MAX_LOG_ENTRIES)),
        });

        state.push_log(
            "info",
            "system",
            format!(
                "MirrorBridge initialized on {} ({}:{}) — adaptive noise gate default 120",
                state.host_os,
                state.lan_ip.read(),
                port
            ),
        );
        state
    }

    pub fn push_log(&self, level: &str, category: &str, message: impl Into<String>) {
        let mut logs = self.logs.write();
        if logs.len() >= MAX_LOG_ENTRIES {
            logs.pop_front();
        }
        logs.push_back(LogEntry {
            ts_ms: now_ms(),
            level: level.to_string(),
            category: category.to_string(),
            message: message.into(),
        });
    }

    pub fn push_caption(
        &self,
        speaker: impl Into<String>,
        text: impl Into<String>,
        is_final: bool,
        source: impl Into<String>,
    ) {
        let raw_text = text.into();
        let trimmed_raw = raw_text.trim();
        if trimmed_raw.is_empty() {
            return;
        }
        let speaker = speaker.into();
        let source = source.into();

        // When Pointer Mode is active, parse any coordinate/grid tags into live screen highlights
        // and strip coordinate markup (both bracketed and natural spoken cues like "point at H3")
        // from the displayed caption text.
        let (display_text, had_directives) = {
            let pset = self.pointer_settings.read().clone();
            if pset.enabled {
                let parsed = crate::pointer::parse_and_strip_directives(
                    trimmed_raw,
                    pset.grid_cols,
                    pset.grid_rows,
                );
                let found = !parsed.directives.is_empty();
                for dir in parsed.directives {
                    self.push_pointer_directive(dir);
                }
                if pset.filter_captions {
                    (parsed.clean_text, found)
                } else {
                    (trimmed_raw.to_string(), found)
                }
            } else {
                (trimmed_raw.to_string(), false)
            }
        };

        let mut captions = self.captions.write();

        if display_text.trim().is_empty() {
            // If a streaming non-final partial like "Okay, point at" resolved entirely into a
            // stripped coordinate directive ("Okay, point at H3"), remove the stale partial entry.
            if had_directives {
                if let Some(last) = captions.back() {
                    if !last.is_final && last.speaker == speaker && last.source == source {
                        captions.pop_back();
                    }
                }
            }
            return;
        }

        // Update trailing non-final entry from same speaker & source in place for smooth streaming
        if let Some(last) = captions.back_mut() {
            if !last.is_final && last.speaker == speaker && last.source == source {
                last.text = display_text;
                last.is_final = is_final;
                last.ts_ms = now_ms();
                return;
            }
        }

        if captions.len() >= MAX_CAPTION_ENTRIES {
            captions.pop_front();
        }
        let id = self.caption_seq.fetch_add(1, Ordering::Relaxed);
        captions.push_back(CaptionEntry {
            id,
            ts_ms: now_ms(),
            speaker,
            text: display_text,
            is_final,
            source,
        });
    }

    /// Appends a streaming text delta (e.g. OpenAI Realtime / Gemini Live chunks) smoothly.
    pub fn append_caption_delta(&self, speaker: &str, delta: &str, source: &str) {
        if delta.is_empty() {
            return;
        }
        let mut captions = self.captions.write();
        let now = now_ms();
        let combined_for_parse = if let Some(last) = captions.back_mut() {
            if last.speaker == speaker
                && last.source == source
                && now.saturating_sub(last.ts_ms) < 2800
                && last.text.len() < 240
            {
                last.text.push_str(delta);
                last.ts_ms = now;
                Some(last.text.clone())
            } else {
                None
            }
        } else {
            None
        };

        let target_text = if let Some(c) = combined_for_parse {
            c
        } else {
            if captions.len() >= MAX_CAPTION_ENTRIES {
                captions.pop_front();
            }
            let id = self.caption_seq.fetch_add(1, Ordering::Relaxed);
            let txt = delta.trim_start().to_string();
            captions.push_back(CaptionEntry {
                id,
                ts_ms: now,
                speaker: speaker.to_string(),
                text: txt.clone(),
                is_final: false,
                source: source.to_string(),
            });
            txt
        };

        let pset = self.pointer_settings.read().clone();
        if pset.enabled {
            let parsed = crate::pointer::parse_and_strip_directives(
                &target_text,
                pset.grid_cols,
                pset.grid_rows,
            );
            if !parsed.directives.is_empty() {
                if pset.filter_captions {
                    if parsed.clean_text.trim().is_empty() {
                        captions.pop_back();
                    } else if let Some(last) = captions.back_mut() {
                        last.text = parsed.clean_text;
                    }
                }
                drop(captions);
                for dir in parsed.directives {
                    self.push_pointer_directive(dir);
                }
            }
        }
    }

    pub fn push_pointer_directive(&self, dir: crate::pointer::ParsedDirective) {
        let now = now_ms();
        let ttl_ms = self.pointer_settings.read().highlight_ttl_ms;
        let mut list = self.pointer_highlights.write();
        list.retain(|h| h.expires_at_ms > now);

        // Deduplicate streaming repeats of the same target cell/box by refreshing TTL & label
        if let Some(existing) = list.iter_mut().find(|h| h.raw_key == dir.raw_key) {
            if !dir.label.is_empty() {
                existing.label = dir.label;
            }
            existing.expires_at_ms = now + ttl_ms.max(2000);
            return;
        }

        // Replace highlights from older turns (> 2.2s old) so each new AI instruction stays crisp
        // and uncluttered, while keeping multi-target pointers spoken in the same sentence together.
        list.retain(|h| now.saturating_sub(h.created_at_ms) <= 2200);

        if list.len() >= 3 {
            list.remove(0);
        }
        let id = self.pointer_seq.fetch_add(1, Ordering::Relaxed);
        list.push(crate::pointer::directive_to_highlight(id, dir, ttl_ms));
    }

    pub fn clear_pointer_highlights(&self) {
        self.pointer_highlights.write().clear();
    }

    pub fn resolve_injection_route(&self) -> (String, String) {
        if self.direct_live.read().active {
            return (
                "direct-live".to_string(),
                "Direct Live active — injects silently as a native Gemini/OpenAI session message."
                    .to_string(),
            );
        }
        let lsposed = self
            .connected_client
            .read()
            .as_ref()
            .map(|c| c.status.lsposed_connected)
            .unwrap_or(false);
        if lsposed {
            return (
                "lsposed-mic".to_string(),
                "Rooted LSPosed mic hook active — injects silently directly into AI AudioRecord."
                    .to_string(),
            );
        }
        let speaker_opt = self.pointer_settings.read().inject_output_device.clone();
        if let Some(speaker) = speaker_opt.filter(|s| !s.trim().is_empty()) {
            return (
                "pc-speaker".to_string(),
                format!(
                    "Speaks priming audio through '{}' so your phone's mic hears it (your headphones stay quiet).",
                    speaker
                ),
            );
        }
        (
            "unrooted-blocked".to_string(),
            "Unrooted Android/iOS blocks software mic injection — select your Laptop Speakers below so phone mic hears it, OR paste Gem Prompt once (100% silent).".to_string(),
        )
    }

    pub fn pointer_snapshot(&self) -> PointerSnapshot {
        let now = now_ms();
        let settings = self.pointer_settings.read().clone();
        let mut highlights = self.pointer_highlights.write();
        highlights.retain(|h| h.expires_at_ms > now);
        let (route, note) = self.resolve_injection_route();
        let ai_voice_muted = self.pointer_mute_applied.load(Ordering::Relaxed)
            || !self.config.read().phone_to_pc_enabled;
        PointerSnapshot {
            priming_prompt: crate::pointer::build_priming_prompt(
                &settings.coord_mode,
                settings.grid_cols,
                settings.grid_rows,
            ),
            settings,
            highlights: highlights.clone(),
            mic_injecting: self.mic_injecting.load(Ordering::Relaxed),
            mic_inject_status: self.mic_inject_status.read().clone(),
            active_injection_route: route,
            active_injection_note: note,
            ai_voice_muted,
        }
    }

    pub fn clear_captions(&self) {
        self.captions.write().clear();
    }

    pub fn caption_snapshot(&self) -> CaptionSnapshot {
        CaptionSnapshot {
            settings: self.caption_settings.read().clone(),
            entries: self.captions.read().iter().cloned().collect(),
        }
    }

    pub fn start_gate_calibration(&self) {
        let until = now_ms() + 2000;
        self.calibration_until_ms.store(until, Ordering::Relaxed);
        self.push_log(
            "info",
            "audio",
            "Calibrating ambient noise floor for 2 seconds — stay quiet briefly...",
        );
    }

    pub fn regenerate_pin(&self) -> String {
        let new_pin = generate_pin();
        *self.pin.write() = new_pin.clone();
        self.push_log("info", "security", "Rotated 6-digit pairing PIN");
        new_pin
    }

    pub fn set_mic_rms(&self, rms: f32) {
        self.mic_rms_bits
            .store(rms.to_bits() as u64, Ordering::Relaxed);
    }

    pub fn get_mic_rms(&self) -> f32 {
        f32::from_bits(self.mic_rms_bits.load(Ordering::Relaxed) as u32)
    }

    pub fn set_speaker_rms(&self, rms: f32) {
        self.speaker_rms_bits
            .store(rms.to_bits() as u64, Ordering::Relaxed);
    }

    pub fn get_speaker_rms(&self) -> f32 {
        f32::from_bits(self.speaker_rms_bits.load(Ordering::Relaxed) as u32)
    }

    pub fn set_loopback_rms(&self, rms: f32) {
        self.loopback_rms_bits
            .store(rms.to_bits() as u64, Ordering::Relaxed);
    }

    pub fn get_loopback_rms(&self) -> f32 {
        f32::from_bits(self.loopback_rms_bits.load(Ordering::Relaxed) as u32)
    }

    pub fn set_ambient_floor(&self, rms: f32) {
        self.ambient_noise_floor_bits
            .store(rms.to_bits() as u64, Ordering::Relaxed);
    }

    pub fn get_ambient_floor(&self) -> f32 {
        f32::from_bits(self.ambient_noise_floor_bits.load(Ordering::Relaxed) as u32)
    }

    pub fn set_effective_gate(&self, gate: f32) {
        self.effective_noise_gate_bits
            .store(gate.to_bits() as u64, Ordering::Relaxed);
    }

    pub fn get_effective_gate(&self) -> f32 {
        f32::from_bits(self.effective_noise_gate_bits.load(Ordering::Relaxed) as u32)
    }

    pub fn push_mic_passthrough_pcm16(&self, samples: &[i16]) {
        if samples.is_empty() || !self.mic_passthrough_active.load(Ordering::Relaxed) {
            return;
        }
        let mut ring = self.mic_passthrough_ring.lock();
        // Keep pass-through ultra-tight (~90ms ceiling = 1440 samples @ 16kHz) for snappy speech handoff
        const MAX_PASSTHROUGH_SAMPLES: usize = 1440;
        const TRIM_TARGET_SAMPLES: usize = 960;
        if ring.len() + samples.len() > MAX_PASSTHROUGH_SAMPLES {
            let overflow = (ring.len() + samples.len()).saturating_sub(TRIM_TARGET_SAMPLES);
            for _ in 0..overflow.min(ring.len()) {
                ring.pop_front();
            }
        }
        for &s in samples {
            ring.push_back(s);
        }
    }

    pub fn push_incoming_voice_pcm16(&self, pcm_bytes: &[u8]) {
        if !self.config.read().phone_to_pc_enabled {
            return;
        }
        let sample_count = pcm_bytes.len() / 2;
        if sample_count == 0 {
            return;
        }
        let mut ring = self.phone_audio_ring.lock();
        // Bound latency: if backlog exceeds ~220ms (3520 samples), trim oldest so AI voice stays snappy
        if ring.len() + sample_count > 3520 {
            let overflow = (ring.len() + sample_count).saturating_sub(2400);
            for _ in 0..overflow.min(ring.len()) {
                ring.pop_front();
            }
        }
        for chunk in pcm_bytes.chunks_exact(2) {
            if ring.len() >= MAX_PHONE_AUDIO_RING_SAMPLES {
                ring.pop_front();
            }
            ring.push_back(i16::from_le_bytes([chunk[0], chunk[1]]));
        }
    }

    pub fn broadcast_config(&self) {
        let cfg = self.config.read().to_wire();
        let msg = ServerMessage::Config {
            fps: cfg.fps,
            max_width: cfg.max_width,
            jpeg_quality: cfg.jpeg_quality,
            audio_sample_rate: cfg.audio_sample_rate,
            audio_channels: cfg.audio_channels,
            shutter_active: cfg.shutter_active,
            mic_to_phone_enabled: cfg.mic_to_phone_enabled,
            phone_to_pc_enabled: cfg.phone_to_pc_enabled,
        };
        if let Ok(json) = serde_json::to_string(&msg) {
            let _ = self.control_tx.send(json);
        }
    }

    pub fn broadcast_shutter(&self, active: bool) {
        let msg = ServerMessage::Shutter { active };
        if let Ok(json) = serde_json::to_string(&msg) {
            let _ = self.control_tx.send(json);
        }
    }

    pub fn snapshot(&self) -> TelemetrySnapshot {
        let latest = self.latest_frame.read();
        let (frame_width, frame_height) = latest
            .as_ref()
            .map(|f| (f.width, f.height))
            .unwrap_or((0, 0));
        let jitter_samples = self.phone_audio_ring.lock().len() as f32;
        let jitter_buffer_ms = (jitter_samples / TARGET_AUDIO_SAMPLE_RATE as f32) * 1000.0;
        let cal_until = self.calibration_until_ms.load(Ordering::Relaxed);

        TelemetrySnapshot {
            screen_permission: self.screen_permission.load(Ordering::Relaxed),
            mic_permission: self.mic_permission.read().clone(),
            audio_device_rev: self.audio_device_rev.load(Ordering::Relaxed),
            active_input_device: self.active_input_device.read().clone(),
            active_output_device: self.active_output_device.read().clone(),
            active_passthrough_device: self.active_passthrough_device.read().clone(),
            streaming_active: self.streaming_active.load(Ordering::Relaxed),
            host_os: self.host_os.clone(),
            host_name: self.host_name.clone(),
            lan_ip: self.lan_ip.read().clone(),
            port: self.port,
            pin: self.pin.read().clone(),
            rtt_ms: self.rtt_ms.load(Ordering::Relaxed),
            actual_fps: self.actual_fps_x10.load(Ordering::Relaxed) as f32 / 10.0,
            video_kbps: self.video_kbps_x10.load(Ordering::Relaxed) as f32 / 10.0,
            audio_kbps: self.audio_kbps_x10.load(Ordering::Relaxed) as f32 / 10.0,
            frames_sent: self.frames_sent.load(Ordering::Relaxed),
            frames_skipped: self.frames_skipped.load(Ordering::Relaxed),
            audio_tx_packets: self.audio_tx_packets.load(Ordering::Relaxed),
            audio_rx_packets: self.audio_rx_packets.load(Ordering::Relaxed),
            mic_rms: self.get_mic_rms(),
            speaker_rms: self.get_speaker_rms(),
            loopback_rms: self.get_loopback_rms(),
            ambient_noise_floor: self.get_ambient_floor(),
            effective_noise_gate: self.get_effective_gate(),
            gate_open: self.gate_open.load(Ordering::Relaxed),
            calibrating_gate: cal_until > now_ms(),
            bt_echo_guard_active: self.bt_echo_guard_active.load(Ordering::Relaxed),
            caption_overlay_visible: self.caption_settings.read().visible,
            pointer_mode_enabled: self.pointer_settings.read().enabled,
            pointer_grid_label: {
                let p = self.pointer_settings.read();
                if p.coord_mode == "precision" {
                    "0–100 Precision Ruler".to_string()
                } else {
                    format!(
                        "A–{} × 1–{}",
                        crate::pointer::col_letter(p.grid_cols.saturating_sub(1)),
                        p.grid_rows
                    )
                }
            },
            mic_injecting: self.mic_injecting.load(Ordering::Relaxed),
            mic_inject_status: self.mic_inject_status.read().clone(),
            jitter_buffer_ms,
            frame_width,
            frame_height,
            connected_client: self.connected_client.read().clone(),
            direct_live: self.direct_live.read().clone(),
            config: self.config.read().clone(),
        }
    }
}

pub fn generate_pin() -> String {
    let mut rng = rand::thread_rng();
    format!("{:06}", rng.gen_range(100_000..=999_999))
}
