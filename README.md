# MirrorBridge

**Ultra-lightweight cross-platform PC screen & bidirectional headset audio bridge for mobile Live AI assistants (Gemini Live, ChatGPT Live/Voice, and universal mobile apps) — plus optional zero-phone Direct Live mode.**

Built for **Windows**, **macOS**, **Android**, and **iOS** with zero Electron bloat (~4 MB native desktop binary, ~40 MB RAM).

---

## What Works Today

Consumer desktop clients for Gemini and ChatGPT often restrict real-time screen-sharing + voice Live sessions to mobile apps. MirrorBridge bridges your PC display, headset audio, and live captions with minimal overhead:

- **Desktop (`desktop/`, Rust + Tauri v2 + React/TS)**:
  - Native screen capture (`xcap` + 48×27 luma delta frame-skipping) with live preview, resolution/FPS controls, Frame Freeze, and instant **Privacy Shutter (`Ctrl+Shift+P`)**.
  - Native WASAPI/CoreAudio (`cpal`) 16 kHz bidirectional headset audio with adaptive noise gate (default `120`, 280 ms hysteresis hold, 2s ambient calibration) and Push-to-Talk.
  - **Windows Native Bluetooth A2DP Audio Sink** (`AudioPlaybackConnection`) with **independent per-session BT volume & mute** (mutes only incoming phone audio without affecting other PC apps).
  - **Embedded Zero-Install Mobile Web Receiver** (`GET /`) — scan the QR code on iPhone or Android to mirror your PC screen immediately in Safari/Chrome with no app install.
  - **Optional Minimal Floating Caption Overlay (`Ctrl+Shift+C`)** — draggable, text-only transparent overlay (zero local speech-to-text).
  - **Optional Direct Live Mode** — connect your PC screen + headset directly to Gemini Multimodal Live or OpenAI Realtime APIs without using a phone.
- **Android Companion (`mobile/android/`, Native Kotlin + Jetpack Compose)**:
  - **Zero-STT Live AI Text Sync**: Opt-in `LiveCaptionAccessibilityService` reads Gemini Live / ChatGPT's live written captions directly off the phone and mirrors them to your minimal PC floating overlay.
  - Wired **USB ADB tunnel** (`127.0.0.1:7878` via `adb reverse`) or LAN mDNS auto-discovery, pinch-to-zoom fullscreen viewer, and `AudioPlaybackCapture` per-app media audio isolation.
- **Android Optional Rooted Camera & Audio Module (`mobile/android-lsposed/`, Kotlin LSPosed)**:
  - For **rooted Android devices only** (Magisk/KernelSU + LSPosed): hooks `Camera2`, `AudioRecord`, and `AudioTrack` inside scoped AI apps to feed your PC screen directly into the app's **Camera** feed (best used over a **wired USB connection** for low latency and stability).
- **iOS Companion + ReplayKit Broadcast Extension (`mobile/ios/`, Native SwiftUI)**:
  - Native Bonjour discovery, QR scanner, fullscreen viewer, `AVAudioEngine` bridge, and ReplayKit `RPBroadcastSampleHandler` audio capture (or use the zero-install Safari QR bridge immediately).

---

## Honest Cross-Platform Capabilities Matrix

Mobile OS security sandboxes govern what third-party apps can do. Here is what works reliably today and what is deferred:

| Feature | Unrooted Android (10–16) | Rooted Android (LSPosed) | Stock iOS (16+) | Direct PC Live (Win/macOS) |
| :--- | :--- | :--- | :--- | :--- |
| **PC Screen → AI Vision** | **Screen Share** (MirrorBridge web or app visible on screen; Gemini currently locks Android's picker to *Entire screen*) | **Virtual Camera Feed Only (`Camera2` hook)** — recommended over **wired USB** (`adb reverse`) | **Screen Share** via SwiftUI app or instant Safari QR bridge | Native PC screen capture directly to Gemini Live API |
| **AI Voice → PC Headset** | **Windows BT A2DP Sink** (with in-app BT volume/mute) OR Android app `AudioPlaybackCapture` | **`AudioTrack` hook** over wired USB/LAN | **Windows BT A2DP Sink** OR ReplayKit Broadcast Audio | Native WASAPI / CoreAudio directly to PC headset |
| **PC Headset Mic → AI** | Phone mic / Bluetooth multipoint headset | **`AudioRecord` hook** over wired USB/LAN | Phone mic / Bluetooth HFP | Native WASAPI / CoreAudio mic directly to Live API |
| **Zero-STT Live Text Overlay on PC** | **Yes** (via native Android app `LiveCaptionAccessibilityService`) | **Yes** | Direct Live only (iOS cannot read other apps' UI) | **Yes** (native API text stream) |
| **Phone Background Multitasking** | **Not supported yet** *(deferred — see Roadmap below)* | **Experimental** (via `Camera2` hook over wired USB) | **Not supported** (iOS sandbox; use Direct PC Live to keep phone free) | **Yes** (phone not needed) |

---

## Roadmap / Deferred

- **Unrooted Phone Background Multitasking**: Deferred for now. Because the Gemini Android app currently disables Android's *"Share a single app"* option (`createConfigForDefaultDisplay()`), sharing screen requires MirrorBridge to stay visible on the active display on unrooted devices. We may revisit headless multi-display approaches in a future update.

---

## Quick Start

### 1. Desktop (Windows & macOS)

**Windows (PowerShell):**
```powershell
.\scripts\build-desktop-windows.ps1 -Release
# Launch:
.\desktop\src-tauri\target\release\mirrorbridge.exe
```

**macOS (Terminal):**
```bash
chmod +x scripts/build-desktop-macos.sh
./scripts/build-desktop-macos.sh release
```

### 2. Fastest Setup — Zero-Install Web Bridge (iOS & Android)
1. Launch **MirrorBridge** on Windows or macOS.
2. Scan the **QR Code** in the **Pair Phone** tab with your phone camera and tap **Connect Bridge**.
3. Tap the video once to hide browser bars, open **Gemini Live** (or **ChatGPT Live**), and start **Share screen**.
4. *(Windows)* Open the **BT Audio** tab → click **Connect Sink** on your paired phone to route AI voice into your PC headset (use the in-app **Mute BT** button and volume slider anytime).

### 3. Native Android App (For Zero-STT Live Text Overlay & Wired USB Mode)
```powershell
.\scripts\build-android.ps1 -Install
```
- **Companion APK**: `mobile/android/app/build/outputs/apk/debug/app-debug.apk`
  - For zero-STT live captions on PC: open **MirrorBridge** on Android → tap **Enable Live AI Text Sync (Accessibility)** → turn on **Captions (`CC`)** in Gemini Live → press **`Ctrl+Shift+C`** on PC.
  - For low-latency **wired USB mode**: plug in USB (with USB Debugging enabled) → **Android ADB** tab → click **Enable USB Tunnel**, then tap **USB** in the Android app.
- **Optional Rooted Camera Module APK** *(rooted Android only, recommended over wired USB)*: `mobile/android-lsposed/app/build/outputs/apk/debug/app-debug.apk`
  - Enable in LSPosed Manager for Gemini/ChatGPT to feed your PC screen into the **Camera** feed instead of Screen Share.

### 4. Native iOS App (macOS + Xcode)
```bash
cd mobile/ios
swift test                 # Runs MirrorBridgeCore unit tests
xcodegen generate          # Generates MirrorBridge.xcodeproj (App + ReplayKit Extension)
open MirrorBridge.xcodeproj
```

---

## Repository Structure

```text
MirrorBridge/
├── AGENTS.md                       # Contributor & AI coding tool orientation guide
├── shared/
│   └── PROTOCOL.md                 # Canonical v1 wire protocol (WS JSON + 9-byte binary + IPC)
├── desktop/                        # Windows & macOS Tauri v2 + Rust + React/TS Studio HUD
│   ├── src/                        # Studio HUD + optional minimal floating caption overlay (#overlay)
│   └── src-tauri/                  # Rust engine + embedded zero-install mobile_web.html
├── mobile/
│   ├── android/                    # Native Kotlin Android Companion (Live Text Sync, USB ADB, AudioPlaybackCapture)
│   ├── android-lsposed/            # Optional rooted Android LSPosed module (Camera2 + AudioRecord/Track)
│   └── ios/                        # Native SwiftUI iOS App + ReplayKit Broadcast Extension
└── scripts/                        # One-command build helpers for Windows, macOS, and Android
```

---

## Security & Privacy
- Every WebSocket session requires a rotating **6-digit pairing PIN** (`4001` close on mismatch).
- **Privacy Shutter (`Ctrl+Shift+P`)** immediately halts capture and renders an opaque privacy shield on the phone.
- Optional Direct Live API keys live **strictly in process RAM** and are never written to disk.
