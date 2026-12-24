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
const MAX_PHONE_AUDIO_RING_SAMPLES: usize = 16_000; // 1 second safety ceiling; normal jitter ~40ms
const MAX_LOG_ENTRIES: usize = 120;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeConfig {
    pub monitor_id: Option<u32>,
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
    pub mic_muted: bool,
    pub ptt_mode: bool,
    pub ptt_pressed: bool,
    pub mic_noise_gate: f32,
    pub mic_gain: f32,
    pub output_gain: f32,
}

impl Default for BridgeConfig {
    fn default() -> Self {
        Self {
            monitor_id: None,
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
            mic_muted: false,
            ptt_mode: false,
            ptt_pressed: false,
            mic_noise_gate: 0.012,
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
    pub jitter_buffer_ms: f32,
    pub frame_width: u32,
    pub frame_height: u32,
    pub connected_client: Option<ConnectedClientInfo>,
    pub direct_live: DirectLiveStatus,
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

    // Broadcast channels for media & control
    pub video_tx: broadcast::Sender<Arc<Vec<u8>>>,
    pub pc_mic_tx: broadcast::Sender<Arc<Vec<u8>>>,
    pub direct_mic_tx: broadcast::Sender<Arc<Vec<i16>>>,
    pub control_tx: broadcast::Sender<String>,

    // Incoming Phone AI / Direct Live voice ring buffer (16 kHz mono i16) -> PC headset
    pub phone_audio_ring: Mutex<VecDeque<i16>>,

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

    pub logs: RwLock<VecDeque<LogEntry>>,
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
            video_tx,
            pc_mic_tx,
            direct_mic_tx,
            control_tx,
            phone_audio_ring: Mutex::new(VecDeque::with_capacity(4096)),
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
            logs: RwLock::new(VecDeque::with_capacity(MAX_LOG_ENTRIES)),
        });

        state.push_log(
            "info",
            "system",
            format!(
                "MirrorBridge initialized on {} ({}:{})",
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

    pub fn push_incoming_voice_pcm16(&self, pcm_bytes: &[u8]) {
        if !self.config.read().phone_to_pc_enabled {
            return;
        }
        let sample_count = pcm_bytes.len() / 2;
        if sample_count == 0 {
            return;
        }
        let mut ring = self.phone_audio_ring.lock();
        // Bound latency: if backlog exceeds ~200ms (3200 samples), trim oldest so AI voice stays snappy
        if ring.len() + sample_count > 3200 {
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

        TelemetrySnapshot {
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
