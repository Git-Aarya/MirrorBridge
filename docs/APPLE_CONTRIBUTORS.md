# iOS & macOS Contributor Guide & Verification Checklist

MirrorBridge is primarily developed and tested on Windows & Android, so **macOS and iOS contributors** play a key role in verifying Apple-only runtime behavior, UI polish, and Xcode builds.

Use this checklist as your reference when picking up iOS or macOS tasks, testing recent changes on real Apple hardware, or opening a Pull Request.

---

## Quick Verification Commands (on macOS)

### iOS Companion & ReplayKit Extension (`mobile/ios/`)
```bash
cd mobile/ios

# 1. Pure Swift protocol, PCM resampler & App Group IPC unit tests
swift test

# 2. Generate Xcode project (App + ReplayKit Broadcast Extension)
brew install xcodegen && xcodegen generate

# 3. Headless compile check (same command run in GitHub Actions CI)
xcodebuild \
  -project MirrorBridge.xcodeproj \
  -scheme MirrorBridge \
  -destination 'generic/platform=iOS Simulator' \
  CODE_SIGNING_ALLOWED=NO \
  build

# 4. Open in Xcode to run on a physical iPhone/iPad (required for Camera QR & ReplayKit)
open MirrorBridge.xcodeproj
```
> For personal free Apple Developer accounts, create `mobile/ios/Config/Local.xcconfig` (gitignored) with `MB_BUNDLE_ID = com.yourname.mirrorbridge` — see [INSTALL_ON_IPHONE.md](../mobile/ios/INSTALL_ON_IPHONE.md).

### macOS Desktop App (`desktop/`)
```bash
cd desktop
npm ci && npm run build

cd src-tauri
cargo test --locked
cargo build --release --features custom-protocol

# Or build the universal macOS bundle via helper script:
cd ../..
./scripts/build-desktop-macos.sh release
```

---

## Open iOS Items to Verify & Polish

### 1. Keep-Listening & Gemini Live Audio Coexistence (`AudioEngine.swift`)
Relevant file: [AudioEngine.swift](../mobile/ios/Sources/MirrorBridgeApp/AudioEngine.swift)

- [ ] **Default `.playback` + `.mixWithOthers` session**: Verify on a physical iPhone/iPad that pairing MirrorBridge while **iPhone Mic Fallback → PC** is OFF does **not** steal or pause Gemini Live / ChatGPT Voice microphone capture.
- [ ] **Dynamic mic toggle**: Toggle **iPhone Mic Fallback → PC** ON and OFF while connected and verify clean transition between `.playback` and `.playAndRecord` (`.voiceChat`) without audio dropouts.
- [ ] **Interruption & route-change recovery**: Trigger an iOS interruption (start/stop Gemini Live, connect/disconnect AirPods, incoming call/Siri) and verify `AVAudioEngine` + `playerNode` resume automatically via `.AVAudioEngineConfigurationChange`, `mediaServicesWereResetNotification`, and `.ended` interruption handling without needing to reopen the app.

### 2. WebSocket Continuity & Foreground Reconnect (`BridgeClient.swift`)
Relevant file: [BridgeClient.swift](../mobile/ios/Sources/MirrorBridgeApp/BridgeClient.swift)

- [ ] **14s stale-socket watchdog & send-error recovery**: Toggle Wi-Fi off/on or background MirrorBridge while Gemini Live is active and confirm `BridgeClient` automatically detects stalled sockets and reconnects cleanly.
- [ ] **Foreground wakeup**: Return from Gemini Live / ChatGPT back to MirrorBridge and verify `willEnterForegroundNotification` immediately reconnects if the socket went stale.
- [ ] **ReplayKit dual-connection pairing**: Confirm starting/stopping the ReplayKit audio broadcast keeps the screen viewer paired and updates the desktop HUD's `Audio Capture` status cleanly.

### 3. iPhone Safari Mobile Web Viewer (`mobile_web.html`)
Relevant file: [mobile_web.html](../desktop/src-tauri/assets/mobile_web.html)

- [ ] **Non-HTTPS LAN keep-awake**: Open `http://<LAN-IP>:7878/?pin=...` in iPhone Safari (over plain HTTP) and verify the looping silent canvas `<video id="keepAwakeVideo">` keeps the screen awake longer than iOS Auto-Lock during Gemini Live Screen Share.
- [ ] **`AudioContext` keepalive & resume banner**: Leave PC mic quiet for 2+ minutes, then speak — confirm audio still plays without tapping, and if iOS forces an interruption, confirm the `"Tap to Resume PC Mic Audio"` pill appears and restores audio in one tap.
- [ ] **Safari fullscreen compatibility**: Confirm `fsVideo.webkitEnterFullscreen()` and the Clean View fallback still work smoothly alongside `keepAwakeVideo` in portrait and landscape.

### 4. Archytas Theme Visual QA on iOS (`ContentView.swift`, `ScreenViewerView.swift`)
Relevant files: [ContentView.swift](../mobile/ios/Sources/MirrorBridgeApp/ContentView.swift), [ScreenViewerView.swift](../mobile/ios/Sources/MirrorBridgeApp/ScreenViewerView.swift)

- [ ] Inspect dark obsidian `#000000` background, `#0F1013` / `#17191D` cards, `#23252B` hairlines, and cobalt `#0047FF` pill CTAs (white text) on physical iPhone (Dynamic Island / notch + landscape) and iPad (Split View).
- [ ] Verify `SystemBroadcastPickerRepresentable` tint (`#5B8CFF`) is clearly visible in both the Hub card and the fullscreen floating dock.
- [ ] Verify QR Scanner reticle, Privacy Shutter shield, and Setup Guide contrast.

---

## Open macOS Desktop Items to Verify & Polish

### 1. Archytas HUD & Transparent Overlays on WKWebView (`desktop/`)
Relevant files: [index.css](../desktop/src/index.css), [ArchytasLight.tsx](../desktop/src/components/ArchytasLight.tsx), [captions.rs](../desktop/src-tauri/src/captions.rs), [pointer.rs](../desktop/src-tauri/src/pointer.rs), [tauri.conf.json](../desktop/src-tauri/tauri.conf.json)

- [ ] Verify the Archytas obsidian/cobalt HUD, custom cobalt range sliders, and `[data-glow]` cursor light render smoothly at 60fps in macOS WKWebView (Apple Silicon & Intel).
- [ ] Verify `CaptionOverlayView` (`index.html#overlay`, `Ctrl+Shift+C`) stays frameless, translucent, and draggable on macOS with `macOSPrivateApi: true`.
- [ ] Verify `PointerOverlayView` (`index.html#pointer`, `Ctrl+Shift+G`) renders click-through cobalt highlights cleanly and remains excluded from `ScreenCaptureKit` frames (`hide_from_capture`).

### 2. ScreenCaptureKit, Audio Hot-Plug & Preview Polling (`macos.rs`, `audio.rs`, `lib.rs`)
Relevant files: [macos.rs](../desktop/src-tauri/src/macos.rs), [audio.rs](../desktop/src-tauri/src/audio.rs), [lib.rs](../desktop/src-tauri/src/lib.rs), [server.rs](../desktop/src-tauri/src/server.rs)

- [ ] Verify `ScreenCaptureKit` capture on macOS 14/15 and the Screen Recording permission banner + `Open Settings` / `Restart MirrorBridge` flow.
- [ ] Verify `get_latest_frame(since_ms)` `unchanged: true` optimization reduces idle CPU while keeping live screen updates crisp.
- [ ] Verify zero-clone audio callback changes in `audio.rs`, post-gain RMS noise gate with quiet headset mics, automatic stream error recovery, and AirPods / Bluetooth / USB headset hot-plug switching via `macos::spawn_watcher` (`resolved_audio_topology`).
- [ ] Verify **Live Phone Mic Pass-Through** (`mic_passthrough_device` in `audio.rs` / `AudioConsole.tsx`) on macOS CoreAudio: connect headphones/AirPods for `PC Mic` + `AI Voice → Headset`, select `MacBook Pro Speakers` (or a USB-C audio interface) as **Phone Mic Pass-Through**, confirm crisp low-latency speech pass-through without feedback, and confirm the anti-feedback guard blocks selecting the same active headset output.
- [ ] Verify the macOS **Phone Audio** tab (ReplayKit Wi-Fi + AirPlay Receiver instructions + Bluetooth headset settings links) matches the Archytas theme and works end-to-end with an iPhone.
- [ ] Verify `server.rs` Archytas QR code (`#F5F5F7` on `#0F1013`) scans reliably with the stock iPhone Camera app.

---

## Archytas Design Tokens Reference

Keep all Apple UI updates aligned with the Archytas design system across Desktop, Web, Android, and iOS:

| Token | Hex / Value | Usage |
| :--- | :--- | :--- |
| Background (Obsidian) | `#000000` | Primary window & full-screen backdrop |
| Surface | `#0F1013` | Cards, panels, QR background |
| Surface Raised | `#17191D` | Active tabs, hover fills, secondary badges |
| Surface Input | `#08090C` | Text fields, inset strips, telemetry chips |
| Border Hairline | `#23252B` | 1px card & control outlines (no heavy drop shadows) |
| Primary Accent (Cobalt) | `#0047FF` | Primary pill CTA fills (always `#FFFFFF` text), active slider track |
| Accent Text / Focus | `#5B8CFF` | Blue text under 24pt, icons, links, focus rings |
| Accent Hover | `#1A5CFF` | Primary button hover state |
| Text Primary | `#F5F5F7` | Primary headings & values |
| Text Secondary | `#A1A1A6` | Descriptions & helper copy |
| Text Tertiary | `#6E6E73` | Uppercase tracked monospace eyebrows & metadata |
| Success / Live | `#34C759` | Connected / Live indicators |
| Warning | `#F59E0B` | Reconnecting / permission prompts |
| Error / Shutter | `#FF6B6B` | Privacy shutter, mute/error states |

---

## How to Contribute an Item

1. Check open GitHub Issues (or open one with the **iOS / macOS Verification & Task** template) so others know you are working on an item.
2. Follow [AGENTS.md](../AGENTS.md) and [shared/PROTOCOL.md](../shared/PROTOCOL.md) so wire compatibility across all 5 runtimes stays intact.
3. Run the verification commands above on macOS/iOS and note your macOS / Xcode / iOS versions and device model in your PR.
4. Check off completed items in this file in the same PR when verified!
