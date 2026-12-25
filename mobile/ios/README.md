# MirrorBridge iOS Companion & ReplayKit Broadcast Extension

Native **SwiftUI (iOS 16+)** companion app and **ReplayKit Broadcast Upload Extension** for [MirrorBridge](../../shared/PROTOCOL.md), featuring:

- **Bonjour / mDNS Auto-Discovery** (`_mirrorbridge._tcp`) via `Network.framework` (`NWBrowser`)
- **QR Code Pairing** (`AVCaptureSession` camera scanner supporting both `mirrorbridge://connect?...` and `http://<ip>:<port>/?pin=...`)
- **Fullscreen Archytas Obsidian/Cobalt PC Screen Viewer** with idle-timer lock, pinch-to-zoom, Fit/Fill toggle, instant **Privacy Shutter** shield, and live FPS/RTT HUD
- **Two-Way 16 kHz Mono PCM16 Audio Bridge**:
  - `0x02` (`AUDIO_PC_MIC`): PC microphone played via `AVAudioEngine` (defaults to `.playback` + `.mixWithOthers` so it never steals Gemini Live's iPhone mic, switching to `.playAndRecord` + `.voiceChat` only when iPhone Mic Fallback is enabled; auto-recovers from interruptions & route changes)
  - `0x03` (`AUDIO_PHONE_AI`): AI app voice output captured via `MirrorBridgeBroadcast` (`RPBroadcastSampleHandler` `.audioApp`), resampled cleanly from 44.1/48 kHz (including ReplayKit big-endian LPCM) to 16 kHz mono PCM16LE, and streamed via App Group Unix IPC relay or direct WebSocket

> **Contributing on macOS / iOS?** See the open Apple verification & polish checklist in [docs/APPLE_CONTRIBUTORS.md](../../docs/APPLE_CONTRIBUTORS.md).

---

## 3-Command macOS Build Instructions

**New to Xcode?** Follow [Install MirrorBridge on your iPhone](INSTALL_ON_IPHONE.md) instead.

Prerequisites: **macOS 13+**, **Xcode 15+**, and an Apple Developer account (free personal team works for local device testing; set your own `MB_BUNDLE_ID` in `Config/Local.xcconfig`; the extension ID and App Group follow from it).

```bash
cd mobile/ios
brew install xcodegen && xcodegen generate
open MirrorBridge.xcodeproj
```

Then inside Xcode:
1. Select the **`MirrorBridge`** scheme and your connected iPhone/iPad (note: ReplayKit & Camera QR scanning require a physical device).
2. Under **Signing & Capabilities** for both **`MirrorBridge`** and **`MirrorBridgeBroadcast`**, select your Apple **Team**.
3. Press **Run (`⌘R`)**.

### Running Protocol & PCM Unit Tests (macOS or Linux)

`MirrorBridgeCore` is pure `Foundation` Swift and ships with a standalone `Package.swift`:

```bash
cd mobile/ios
swift test
```

---

## Project Layout

```text
mobile/ios/
├── Package.swift                                  # SwiftPM manifest for MirrorBridgeCore + XCTests
├── project.yml                                    # XcodeGen manifest (App + ReplayKit Extension + Core)
├── Sources/
│   ├── MirrorBridgeCore/
│   │   ├── BridgeProtocol.swift                   # 9-byte LE binary frames, JSON control messages, QR URI parser
│   │   ├── PcmAudioConverter.swift                # PCM16LE/BE/Int32/Float32 converter + streaming 16 kHz resampler
│   │   └── SharedAppGroup.swift                   # App Group config, status & Unix socket IPC framing
│   ├── MirrorBridgeApp/
│   │   ├── MirrorBridgeApp.swift                  # @main SwiftUI app, deep links & idle-timer management
│   │   ├── DiscoveryService.swift                 # NWBrowser Bonjour discovery & IP resolution
│   │   ├── BridgeClient.swift                     # URLSessionWebSocketTask + App Group Unix IPC listener
│   │   ├── AudioEngine.swift                      # AVAudioEngine + AVAudioSession (.voiceChat)
│   │   ├── ContentView.swift                      # Hub UI, QR Scanner sheet, Honest iOS Setup Guide
│   │   ├── ScreenViewerView.swift                 # Fullscreen PC viewer, Privacy Shutter, Broadcast Picker
│   │   ├── Info.plist                             # Local Network, Bonjour, Camera, Mic, Background Audio
│   │   └── MirrorBridge.entitlements              # App Group: group.com.mirrorbridge.ios
│   └── MirrorBridgeBroadcast/
│       ├── SampleHandler.swift                    # RPBroadcastSampleHandler capturing .audioApp -> 0x03 PCM16
│       ├── Info.plist                             # com.apple.broadcast-services-upload extension config
│       └── MirrorBridgeBroadcast.entitlements     # Shared App Group: group.com.mirrorbridge.ios
└── Tests/
    └── MirrorBridgeCoreTests/
        └── BridgeProtocolTests.swift              # Full protocol, LE header, JSON, URI & PCM test suite
```

---

## Optimal iOS Workflow & Honest Platform Capabilities Guide

### Recommended Setup with Gemini Live / ChatGPT Screen Share

1. Launch **MirrorBridge Desktop** on your Windows or macOS PC (same Wi-Fi LAN).
2. Open **MirrorBridge** on iPhone/iPad and pair via **Bonjour** or **Scan QR**.
3. The fullscreen **Screen Viewer** opens automatically (keeping the display awake). Tap once to hide the HUD so the AI sees a clean, unobstructed PC display.
4. Start **Gemini Live** or **ChatGPT Voice + Screen Share** on your iPhone/iPad and share your screen while viewing MirrorBridge (or run side-by-side in **iPad Split View**).
5. Trigger the **Privacy Shutter** from your PC whenever sensitive information appears — MirrorBridge immediately clears the last frame and displays a solid shield.

### Best Two-Way Audio Setup (Windows / macOS Bluetooth Audio Bridge)

Because iOS restricts certain CallKit/VoIP audio sessions from being captured by ReplayKit, combining MirrorBridge's screen viewer with a **Bluetooth Audio Bridge** often provides the lowest-latency, glitch-free AI voice routing:

- **Windows PC**: Pair your iPhone via Windows Bluetooth and open Microsoft Store's **Bluetooth Audio Receiver** (A2DP sink). Your iPhone's Gemini/ChatGPT voice plays straight into your Windows headset/speakers while MirrorBridge handles screen streaming and PC mic -> iPhone playback.
- **macOS**: macOS cannot receive phone audio over Bluetooth. Use AirPlay Receiver, or start MirrorBridge's built-in **ReplayKit Audio Broadcast** (`MirrorBridgeBroadcast`) to stream `.audioApp` PCM16 (`0x03`) directly over Wi-Fi to MirrorBridge Desktop.

### Honest Comparison of iOS Sandbox Constraints

| Capability | iOS Companion (`mobile/ios`) | Android Companion | Android Root (LSPosed) |
| :--- | :--- | :--- | :--- |
| LAN PC Screen Viewer (`0x01`) + Privacy Shutter | Full native support | Full native support | Full native support |
| Bonjour Discovery + Camera QR Pairing | Full native support | Full native support | Full native support |
| PC Mic -> Phone Playback (`0x02`) | Native `AVAudioEngine` (`.voiceChat`) | Native `AudioTrack` | Virtual `AudioRecord` injection |
| Phone AI Voice -> PC (`0x03`) | ReplayKit `.audioApp` (+ BT Audio Bridge) | `AudioPlaybackCapture` | `AudioTrack` intercept + local mute |
| Virtual Camera Injection into Gemini/ChatGPT | **Not possible on iOS** (Apple sandbox; use Screen Share) | Not possible without root | Supported (Camera2 hook) |
| Exclude YouTube/Music by App UID | **Not possible on iOS** (ReplayKit is system-wide `.audioApp`) | Supported (Android 10+ UID filter) | Supported |
| Mute AI App Locally While Capturing | **Not possible on iOS** (Apple OS-enforced) | Not possible without root | Supported |
| DRM / Exclusive VoIP Audio Capture | Blocked by iOS OS policy (use PC Bluetooth Audio Bridge) | App opt-out possible | Supported |
