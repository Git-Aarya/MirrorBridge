# MirrorBridge Wire Protocol Specification (v1)

This specification defines the exact transport, discovery, authentication, control, media, and Android local IPC protocols shared across:
- **Desktop (`desktop/`)**: Rust + Tauri v2 (Windows & macOS)
- **Mobile Web Receiver**: Embedded HTML/JS served by desktop (`GET /`)
- **Android Companion (`mobile/android/`)**: Native Kotlin
- **Android Root/LSPosed Module (`mobile/android-lsposed/`)**: Native Kotlin Xposed hooks
- **iOS Companion (`mobile/ios/`)**: Native SwiftUI + ReplayKit Broadcast Extension

---

## 1. Transport & Endpoints

The desktop app runs an HTTP + WebSocket server on TCP port `7878` (configurable) bound to `0.0.0.0`.

| Endpoint | Method / Upgrade | Purpose |
| :--- | :--- | :--- |
| `/` | `GET` | Serves the Zero-Install Mobile Web Companion UI |
| `/health` | `GET` | Returns JSON service metadata (`service`, `version`, `host_os`, `host_name`, `port`) |
| `/ws` | `GET` (WebSocket) | Authenticated control + binary video/audio bridge |

### Android USB Tunnel (Zero-Wi-Fi Lag)
When an Android device is connected via USB debugging, the desktop app runs:
```bash
adb reverse tcp:7878 tcp:7878
```
The Android companion can then connect directly to `ws://127.0.0.1:7878/ws` over USB with sub-15 ms latency.

---

## 2. Discovery & Pairing

### mDNS / Bonjour
- Service type: `_mirrorbridge._tcp.local.`
- TXT properties:
  - `v=1`
  - `host=<desktop_hostname>`
  - `os=<windows|macos>`
  - `port=<tcp_port>`

### QR Code URI Format
```text
mirrorbridge://connect?host=<lan_ip>&port=<port>&pin=<6_digit_pin>&web=http://<lan_ip>:<port>/?pin=<6_digit_pin>
```
The PC also displays a direct HTTP QR code (`http://<lan_ip>:<port>/?pin=<6_digit_pin>`) so scanning with the stock iOS/Android camera app can launch the Zero-Install Web Receiver immediately, while scanning inside the MirrorBridge Mobile app parses either format.

---

## 3. WebSocket Handshake & Control Messages (JSON Text Frames)

All JSON control frames include a `"type"` discriminator string.

### 3.1 Client -> Server: `hello` (Required first message)
```json
{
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
}
```
Valid `platform` values: `"android"`, `"ios"`, `"web"`, `"unknown"`.

### 3.2 Server -> Client: `auth_ok`
```json
{
  "type": "auth_ok",
  "session_id": "550e8400-e29b-41d4-a716-446655440000",
  "host_name": "WORKSTATION",
  "host_os": "windows",
  "config": {
    "fps": 6,
    "max_width": 1280,
    "jpeg_quality": 72,
    "audio_sample_rate": 16000,
    "audio_channels": 1,
    "shutter_active": false,
    "mic_to_phone_enabled": true,
    "phone_to_pc_enabled": true
  }
}
```

### 3.3 Server -> Client: `auth_err`
```json
{
  "type": "auth_err",
  "reason": "invalid_pin"
}
```
Followed immediately by WebSocket Close frame code `4001`.

### 3.4 Bidirectional Heartbeat: `ping` / `pong`
```json
{ "type": "ping", "ts_ms": 1735000000123 }
```
Receiver echoes back immediately:
```json
{ "type": "pong", "ts_ms": 1735000000123 }
```

### 3.5 Server -> Client: `config`
Sent whenever stream parameters change on the PC:
```json
{
  "type": "config",
  "fps": 8,
  "max_width": 1280,
  "jpeg_quality": 75,
  "audio_sample_rate": 16000,
  "audio_channels": 1,
  "shutter_active": false,
  "mic_to_phone_enabled": true,
  "phone_to_pc_enabled": true
}
```

### 3.6 Server -> Client: `shutter`
```json
{ "type": "shutter", "active": true }
```
When `active == true`, the mobile receiver MUST immediately clear/replace the displayed screen with a solid privacy shield so the last PC frame is not visible to Gemini/ChatGPT.

### 3.7 Client -> Server: `client_status`
Periodic or state-change update sent from phone to PC HUD:
```json
{
  "type": "client_status",
  "audio_capture_active": true,
  "youtube_excluded": true,
  "lsposed_connected": false,
  "pip_active": false,
  "target_app": "gemini"
}
```

### 3.8 Client -> Server: `caption` (Optional Live Captions Relay)
Streams live interim or final speech captions from the mobile companion or web bridge to the desktop floating caption overlay:
```json
{
  "type": "caption",
  "speaker": "ai",
  "text": "You can fix that error by checking the return type on line 42.",
  "is_final": true
}
```

---

## 4. Binary Media Frames (WebSocket Binary Messages)

Every binary WebSocket message uses a **9-byte fixed little-endian header**:

```text
Offset  Size    Field          Description
0       1 byte  msg_type       Frame type discriminator (u8)
1       8 bytes timestamp_ms   Sender Unix epoch timestamp in ms (u64 little-endian)
9       N bytes payload        Raw media bytes
```

### Message Types (`msg_type`)

| Value | Direction | Name | Payload Format |
| :--- | :--- | :--- | :--- |
| `0x01` | PC -> Phone | `VIDEO_JPEG` | Baseline JPEG bytes of the captured PC monitor/region |
| `0x02` | PC -> Phone | `AUDIO_PC_MIC` | Signed 16-bit little-endian PCM (`i16 LE`), **16,000 Hz, mono (1 ch)**, 20–40 ms per frame (640–1280 bytes) |
| `0x03` | Phone -> PC | `AUDIO_PHONE_AI` | Signed 16-bit little-endian PCM (`i16 LE`), **16,000 Hz, mono (1 ch)**, 20–40 ms per frame (640–1280 bytes) |

---

## 5. Android Local IPC Protocol (MirrorBridge App <-> LSPosed Module)

To support rooted Android devices with true OS-level Camera2, `AudioRecord`, and `AudioTrack` hijacking, the MirrorBridge Android companion runs a local TCP loopback server on `127.0.0.1:7879`.

Each IPC packet is length-prefixed:
```text
Offset  Size    Field          Description
0       4 bytes body_len       Length of (msg_type + timestamp_ms + payload) in bytes (u32 LE)
4       1 byte  msg_type       Same discriminator as Section 4, plus 0x10 for IPC status
5       8 bytes timestamp_ms   u64 LE
13      M bytes payload        M = body_len - 9
```

Additional IPC `msg_type`:
- `0x10` (`IPC_HOOK_STATUS`, LSPosed -> Android App): 1-byte bitmask payload:
  - bit 0 (`0x01`): Camera2 virtual frame hook active
  - bit 1 (`0x02`): `AudioRecord` PC-mic injection hook active
  - bit 2 (`0x04`): `AudioTrack` AI-voice intercept & local-mute hook active
