# AGENTS.md — MirrorBridge Contributor & Agent Guide

Quick orientation for AI coding agents and contributors working on **MirrorBridge** so you can build on what already exists instead of redoing solved pieces.

---

## Project Overview & Repository Map

MirrorBridge is a lightweight, cross-platform PC screen + bidirectional headset audio bridge for mobile Live AI assistants (Gemini Live, ChatGPT Live/Voice, and universal mobile apps), plus an optional zero-phone Direct Live mode.

```text
MirrorBridge/
├── shared/
│   └── PROTOCOL.md                 # Canonical v1 wire protocol (read this before changing networking/media)
├── desktop/                        # Windows & macOS desktop app (Rust + Tauri v2 + React/TypeScript)
│   ├── src/                        # Studio HUD + optional caption overlay (#overlay) & click-through pointer overlay (#pointer)
│   └── src-tauri/
│       ├── assets/mobile_web.html  # Embedded zero-install mobile web viewer (served at GET /)
│       └── src/
│           ├── protocol.rs         # Binary 9-byte LE frames + JSON control framing
│           ├── state.rs            # Shared runtime state, telemetry, captions, pointer highlights, audio ring buffer
│           ├── capture.rs          # xcap screen capture + 48x27 luma delta frame-skipping + optional dynamic AI grid stamp
│           ├── macos.rs            # macOS permissions, ScreenCaptureKit capture, audio device watcher
│           ├── audio.rs            # cpal WASAPI/CoreAudio engine + adaptive noise gate & 280ms hysteresis
│           ├── server.rs           # axum HTTP/WS server, 6-digit PIN auth, QR SVG, mDNS
│           ├── adb.rs              # ADB device scan, wired USB reverse tunnel, experimental virtual display helper
│           ├── bluetooth.rs        # Windows WinRT AudioPlaybackConnection A2DP sink + per-session WASAPI volume/mute
│           ├── captions.rs         # Optional minimal draggable floating caption overlay window (zero-STT)
│           ├── pointer.rs          # Optional Pointer Guidance Mode (dynamic grid, directive parser, silent mic TTS injection, click-through overlay)
│           └── direct_live.rs      # Optional zero-phone Gemini Multimodal Live & OpenAI Realtime client (with highlight_screen tool)
├── mobile/
│   ├── android/                    # Native Kotlin + Compose companion (AudioPlaybackCapture, LiveCaptionAccessibilityService, PiP, IPC)
│   ├── android-lsposed/            # Optional rooted Android LSPosed module (Camera2 + AudioRecord + AudioTrack hooks)
│   └── ios/                        # Native SwiftUI iOS 16+ app + ReplayKit Broadcast Extension (XcodeGen + SwiftPM)
└── scripts/                        # Helper build scripts for Windows, macOS, and Android
```

---

## Wire Protocol Single Source of Truth

Always check [shared/PROTOCOL.md](shared/PROTOCOL.md) before modifying packet layouts or control messages. All 5 runtimes (Rust desktop, embedded `mobile_web.html`, Kotlin Android, Kotlin LSPosed, Swift iOS) implement the exact same protocol:

- **WebSocket binary frames**: 9-byte little-endian header `[msg_type: u8][timestamp_ms: u64 LE][payload]`
  - `0x01`: PC Screen JPEG (`PC -> Phone`)
  - `0x02`: PC Mic PCM16LE, 16 kHz mono (`PC -> Phone`)
  - `0x03`: Phone AI Voice PCM16LE, 16 kHz mono (`Phone -> PC Headset`)
- **WebSocket text frames**: JSON with `"type"` discriminator (`hello`, `auth_ok`, `auth_err`, `ping`, `pong`, `config`, `shutter`, `client_status`, `caption`).
- **Android local IPC**: `127.0.0.1:7879` with 4-byte `u32 LE` body length prefix + same 9-byte header (+ `0x10` hook status bitmask).

---

## Build & Test Commands

### Desktop (Windows & macOS)
```bash
# Frontend (TypeScript + Vite)
cd desktop && npm install && npm run build

# Rust tests (unit + end-to-end WS loopback)
cd desktop/src-tauri && cargo test

# Standalone release binary (embeds desktop/dist)
cd desktop/src-tauri && cargo build --release --features custom-protocol
```
Or use the helper scripts: `scripts/build-desktop-windows.ps1 -Release` or `scripts/build-desktop-macos.sh release`.

### Android Companion & LSPosed Module
```bash
# Companion app (minSdk 29, targetSdk 35)
cd mobile/android && ./gradlew testDebugUnitTest assembleDebug

# Optional rooted LSPosed module
cd mobile/android-lsposed && gradle testDebugUnitTest assembleDebug
```
Or run `scripts/build-android.ps1` (pass `-Install` to push the companion APK over ADB).

### iOS (macOS + Xcode)
```bash
cd mobile/ios
swift test            # Tests MirrorBridgeCore (protocol + PCM resampler + App Group IPC)
xcodegen generate     # Generates MirrorBridge.xcodeproj (App + ReplayKit Broadcast Extension)
```

---

## Key Engineering Gotchas (Already Solved — Don't Regress)

1. **Always build standalone desktop binaries with `--features custom-protocol`**: Without `custom-protocol`, Tauri v2 sets `cfg(dev)` and points WebView2/WKWebView at `http://localhost:1420` instead of the bundled `desktop/dist` assets.
2. **Keep Tauri window-creation and I/O commands `async fn`**: On Windows WebView2, calling `WebviewWindowBuilder::build()` inside a synchronous `#[tauri::command]` deadlocks the COM UI thread and renders a blank white window. Use `async fn` for window builders and `tokio::task::spawn_blocking` for ADB, Bluetooth, monitor, and audio enumeration.
3. **Overlay routing uses hash `#overlay` / `#pointer`**: Embedded custom-protocol asset lookup reliably resolves `index.html#overlay` (caption overlay) and `index.html#pointer` (full-monitor click-through pointer overlay, supported alongside `?view=overlay` / `?view=pointer` in `desktop/src/main.tsx`). Transparent overlay support on macOS requires `macOSPrivateApi: true` in `tauri.conf.json` paired with `tauri = { features = ["macos-private-api"] }` in `Cargo.toml`.
4. **Audio noise gate & Bluetooth stability**: Default PC mic noise gate is `0.12` (`120`) with adaptive ambient floor tracking, `280 ms` hold / `60 ms` release hysteresis, and a `>= 120` floor guard when Windows Bluetooth A2DP Sink is active. Lowering the default back near `0.012` causes room-noise sputtering and Bluetooth audio breakup.
5. **Respect mobile OS sandbox boundaries**:
   - **Unrooted Android** cannot inject into another app's `Camera2` or `AudioRecord`, and Gemini Live currently disables Android's "Share a single app" picker (`createConfigForDefaultDisplay()`). Background phone multitasking on unrooted devices is currently deferred — lean on visible Screen Share, wired USB (`adb reverse`), `LiveCaptionAccessibilityService` (zero-STT text relay), `AudioPlaybackCapture`, and Windows Bluetooth A2DP Sink (with in-app per-session volume/mute).
   - **Rooted Android** virtual camera/audio injection belongs strictly in `mobile/android-lsposed` (never bundle Xposed API into the APK — keep it `compileOnly`, and recommend wired USB for low-latency stability).
   - **Stock iOS** blocks cross-app camera/mic injection and per-app audio splitting; keep iOS honest and lean on Screen Share, ReplayKit broadcast audio, PC Bluetooth sink, and Direct Live mode.
6. **macOS capture must be permission-gated and use ScreenCaptureKit** (`macos.rs`): without Screen Recording permission, `CGWindowListCreateImage` (used by `xcap`) silently returns only the wallpaper and MirrorBridge's own windows. Check `screen_permission` before capturing; `xcap` capture is only the fallback below macOS 14. `Info.plist` and `Entitlements.plist` carry the microphone declarations.
7. **iPhone Safari has no element Fullscreen API**: `mobile_web.html` mirrors frames through canvas → `<video>` → `webkitEnterFullscreen()`, then falls back to Clean View.

---

## General Guidelines

- **Stay lightweight**: Keep binaries, RAM usage, and dependency trees small (native Rust/Tauri, Kotlin, Swift — avoid heavy runtimes like Electron).
- **Security & privacy**: Keep 6-digit PIN auth on WebSocket handshakes, keep Privacy Shutter (`Ctrl+Shift+P`) instant, and never persist user API keys to disk (RAM-only).
- **Optional UI stays optional**: Features like the floating caption overlay (`Ctrl+Shift+C`) and Pointer Guidance Mode (`Ctrl+Shift+G`) should stay non-intrusive and default off unless enabled by the user.
- **Git commits**: Use clear conventional commit messages (`feat(...)`, `fix(...)`, `docs(...)`, `chore(...)`) without automated AI sign-off or co-author trailers.
