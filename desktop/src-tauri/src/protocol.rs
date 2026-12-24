use serde::{Deserialize, Serialize};
use std::time::{SystemTime, UNIX_EPOCH};

pub const BINARY_HEADER_LEN: usize = 9;
pub const MSG_VIDEO_JPEG: u8 = 0x01;
pub const MSG_AUDIO_PC_MIC: u8 = 0x02;
pub const MSG_AUDIO_PHONE_AI: u8 = 0x03;
pub const MSG_IPC_HOOK_STATUS: u8 = 0x10;

pub const TARGET_AUDIO_SAMPLE_RATE: u32 = 16_000;
pub const TARGET_AUDIO_CHANNELS: u16 = 1;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProtocolError {
    FrameTooShort(usize),
    UnknownMessageType(u8),
}

impl std::fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            ProtocolError::FrameTooShort(n) => {
                write!(f, "binary frame too short: {} bytes (min {})", n, BINARY_HEADER_LEN)
            }
            ProtocolError::UnknownMessageType(t) => {
                write!(f, "unknown binary message type: 0x{:02x}", t)
            }
        }
    }
}

impl std::error::Error for ProtocolError {}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as u64)
        .unwrap_or(0)
}

/// Encodes a binary media frame with the canonical 9-byte little-endian header:
/// `[msg_type: u8][timestamp_ms: u64 LE][payload]`
pub fn encode_binary_frame(msg_type: u8, timestamp_ms: u64, payload: &[u8]) -> Vec<u8> {
    let mut buf = Vec::with_capacity(BINARY_HEADER_LEN + payload.len());
    buf.push(msg_type);
    buf.extend_from_slice(&timestamp_ms.to_le_bytes());
    buf.extend_from_slice(payload);
    buf
}

/// Decodes a canonical 9-byte little-endian binary media frame.
pub fn decode_binary_frame(data: &[u8]) -> Result<(u8, u64, &[u8]), ProtocolError> {
    if data.len() < BINARY_HEADER_LEN {
        return Err(ProtocolError::FrameTooShort(data.len()));
    }
    let msg_type = data[0];
    match msg_type {
        MSG_VIDEO_JPEG | MSG_AUDIO_PC_MIC | MSG_AUDIO_PHONE_AI | MSG_IPC_HOOK_STATUS => {}
        other => return Err(ProtocolError::UnknownMessageType(other)),
    }
    let mut ts_bytes = [0u8; 8];
    ts_bytes.copy_from_slice(&data[1..9]);
    let ts_ms = u64::from_le_bytes(ts_bytes);
    Ok((msg_type, ts_ms, &data[9..]))
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ClientCapabilities {
    #[serde(default)]
    pub screen_viewer: bool,
    #[serde(default)]
    pub audio_playback_capture: bool,
    #[serde(default)]
    pub youtube_uid_exclusion: bool,
    #[serde(default)]
    pub lsposed_hooks: bool,
    #[serde(default)]
    pub pip: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WireStreamConfig {
    pub fps: u32,
    pub max_width: u32,
    pub jpeg_quality: u8,
    pub audio_sample_rate: u32,
    pub audio_channels: u16,
    pub shutter_active: bool,
    pub mic_to_phone_enabled: bool,
    pub phone_to_pc_enabled: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ClientMessage {
    Hello {
        pin: String,
        #[serde(default = "default_device_name")]
        device_name: String,
        #[serde(default = "default_platform")]
        platform: String,
        #[serde(default)]
        capabilities: ClientCapabilities,
    },
    Ping {
        ts_ms: u64,
    },
    Pong {
        ts_ms: u64,
    },
    ClientStatus {
        #[serde(default)]
        audio_capture_active: bool,
        #[serde(default)]
        youtube_excluded: bool,
        #[serde(default)]
        lsposed_connected: bool,
        #[serde(default)]
        pip_active: bool,
        #[serde(default)]
        target_app: String,
    },
    Caption {
        #[serde(default = "default_caption_speaker")]
        speaker: String,
        text: String,
        #[serde(default = "default_true")]
        is_final: bool,
    },
}

fn default_caption_speaker() -> String {
    "ai".to_string()
}

fn default_true() -> bool {
    true
}

fn default_device_name() -> String {
    "Mobile Companion".to_string()
}

fn default_platform() -> String {
    "unknown".to_string()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum ServerMessage {
    AuthOk {
        session_id: String,
        host_name: String,
        host_os: String,
        config: WireStreamConfig,
    },
    AuthErr {
        reason: String,
    },
    Ping {
        ts_ms: u64,
    },
    Pong {
        ts_ms: u64,
    },
    Config {
        fps: u32,
        max_width: u32,
        jpeg_quality: u8,
        audio_sample_rate: u32,
        audio_channels: u16,
        shutter_active: bool,
        mic_to_phone_enabled: bool,
        phone_to_pc_enabled: bool,
    },
    Shutter {
        active: bool,
    },
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_frame_roundtrip_preserves_little_endian_header() {
        let ts = 1_735_000_000_123u64;
        let payload = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
        let encoded = encode_binary_frame(MSG_VIDEO_JPEG, ts, &payload);

        assert_eq!(encoded.len(), BINARY_HEADER_LEN + payload.len());
        assert_eq!(encoded[0], MSG_VIDEO_JPEG);
        assert_eq!(&encoded[1..9], &ts.to_le_bytes());

        let (msg_type, decoded_ts, decoded_payload) = decode_binary_frame(&encoded).unwrap();
        assert_eq!(msg_type, MSG_VIDEO_JPEG);
        assert_eq!(decoded_ts, ts);
        assert_eq!(decoded_payload, payload.as_slice());
    }

    #[test]
    fn binary_frame_rejects_short_and_unknown() {
        assert_eq!(
            decode_binary_frame(&[0x01, 0x02, 0x03]),
            Err(ProtocolError::FrameTooShort(3))
        );
        let bad = encode_binary_frame(0x7F, 123, &[1, 2]);
        assert_eq!(
            decode_binary_frame(&bad),
            Err(ProtocolError::UnknownMessageType(0x7F))
        );
    }

    #[test]
    fn json_control_messages_match_protocol_spec() {
        let hello_json = r#"{
            "type": "hello",
            "pin": "482910",
            "device_name": "Pixel 9 Pro",
            "platform": "android",
            "capabilities": {
                "screen_viewer": true,
                "audio_playback_capture": true,
                "youtube_uid_exclusion": true,
                "lsposed_hooks": false,
                "pip": true
            }
        }"#;
        let parsed: ClientMessage = serde_json::from_str(hello_json).unwrap();
        match parsed {
            ClientMessage::Hello {
                pin,
                device_name,
                platform,
                capabilities,
            } => {
                assert_eq!(pin, "482910");
                assert_eq!(device_name, "Pixel 9 Pro");
                assert_eq!(platform, "android");
                assert!(capabilities.youtube_uid_exclusion);
                assert!(capabilities.pip);
            }
            _ => panic!("expected Hello"),
        }

        let shutter = ServerMessage::Shutter { active: true };
        let serialized = serde_json::to_string(&shutter).unwrap();
        assert_eq!(serialized, r#"{"type":"shutter","active":true}"#);
    }
}
