# MirrorBridge

**Ultra-lightweight cross-platform PC screen & bidirectional headset audio bridge for mobile Live AI assistants (Gemini Live, ChatGPT Live/Voice, and any mobile app) — plus optional zero-phone Direct Live mode.**

Built for **Windows**, **macOS**, **Android** (unrooted & rooted LSPosed), and **iOS** with zero Electron bloat.

---

## Why MirrorBridge Exists

Consumer desktop clients for Gemini and ChatGPT often restrict real-time screen-sharing + voice Live sessions to mobile apps. MirrorBridge bridges your desktop display and headset into your phone's Live AI session (or connects directly via Live APIs) while keeping resource usage minimal:

- **Desktop (`desktop/`, Rust + Tauri v2 + React/TS)**: Native Win32/WebView2 & macOS/WKWebView binary using native screen capture (`xcap` + 48×27 luma delta frame-skipping), native WASAPI/CoreAudio (`cpal`) 16 kHz bidirectional headset audio with adaptive noise gate & Push-to-Talk, Windows native WinRT Bluetooth A2DP Audio Sink (`AudioPlaybackConnection`), Android ADB USB tunneling + Secondary Virtual Display launcher, mDNS/QR/6-digit PIN pairing, an **embedded zero-install Mobile Web Receiver**, an optional minimal draggable **Floating Caption Overlay (`Ctrl+Shift+C`)**, and optional **Direct Live AI mode** (Gemini Multimodal Live / OpenAI Realtime).
- **Android Companion (`mobile/android/`, Native Kotlin + Jetpack Compose)**: 1-tap USB ADB (`127.0.0.1:7878`) or LAN mDNS connect, immersive fullscreen & Picture-in-Picture (PiP) screen viewer, a persistent `AudioPlaybackCapture` foreground service with **per-app media UID exclusion** so other media apps stay on your phone while AI voice streams to your PC headset, and an opt-in `LiveCaptionAccessibilityService` that mirrors Gemini/ChatGPT's live text straight to the PC overlay with zero speech-to-text.
- **Android Rooted Virtual Camera & Audio Module (`mobile/android-lsposed/`, Native Kotlin LSPosed/Xposed)**: For rooted Android devices — hooks `Camera2`, `AudioRecord`, and `AudioTrack` inside scoped AI apps (`com.google.android.googlequicksearchbox`, `com.google.android.apps.bard`, `com.openai.chatgpt`) over local loopback IPC (`127.0.0.1:7879`) to inject your PC screen into the phone's *Camera* feed and your PC headset mic into the AI's *Mic* completely invisibly in the background.
- **iOS Companion + ReplayKit Broadcast Extension (`mobile/ios/`, Native SwiftUI + Network.framework + AVFoundation + ReplayKit)**: Native Bonjour discovery, QR scanner, fullscreen viewer, `AVAudioEngine` headset audio bridge, and a ReplayKit `RPBroadcastSampleHandler` extension to stream AI app audio to your PC headset.

---

## Honest Cross-Platform Capabilities Matrix

Mobile OS security sandboxes govern what third-party apps can intercept. MirrorBridge implements the strongest real engineering path on every OS:

| Feature | Unrooted Android (10–16) | Rooted Android (LSPosed) | Stock iOS (16+) | Direct PC Live (Win/macOS) |
| :--- | :--- | :--- | :--- | :--- |
| **PC Screen → AI Vision** | Android 14+ Single-App Screen Share OR **ADB Secondary Virtual Display** | **True Camera2 Hook** (injects PC screen directly into Gemini/ChatGPT Camera) | Fullscreen MirrorBridge Viewer (SwiftUI or Instant Safari QR) for Screen Share | Native PC screen capture directly to Gemini Live API |
| **AI Voice → PC Headset (Isolated Audio)** | `AudioPlaybackCapture` with **per-app media UID exclusion** over USB/LAN | **True `AudioTrack` Hook** + optional silent local phone speaker | Built-in **Windows WinRT BT A2DP Sink** + ReplayKit Broadcast Audio *(iOS forbids per-app audio split)* | Native WASAPI / CoreAudio directly to PC headset |
| **PC Headset Mic → AI** | Bluetooth HFP / Phone Link routing + USB/LAN PCM stream | **True `AudioRecord` Hook** (over USB/LAN, no Bluetooth needed) | Bluetooth HFP / USB-C audio interface *(iOS sandbox blocks cross-app mic injection)* | Native WASAPI / CoreAudio mic directly to Live API |
| **Multitask on Phone Simultaneously** | **Yes** (ADB Virtual Display #2 + media UID exclusion) | **Yes (100% invisible background)** | **Limited by iOS** (use Direct PC Live mode for a 100% free phone) | **Yes (phone 100% untouched)** |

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

### 2. Zero-Install Instant Phone Connection (iOS Safari & Android Chrome)
1. Launch **MirrorBridge** on Windows or macOS.
2. Point your iPhone or Android camera at the **QR Code** in the **Pair Phone** tab.
3. Tap **Connect Bridge** — the live PC screen appears immediately. Tap the video once to enter clean chrome-free mode before starting Gemini Live / ChatGPT Screen Share.

### 3. Native Android Companion & Optional Root LSPosed Module
```powershell
.\scripts\build-android.ps1 -Install
```
- Companion APK: `mobile/android/app/build/outputs/apk/debug/app-debug.apk`
- Optional LSPosed APK (rooted devices only): `mobile/android-lsposed/app/build/outputs/apk/debug/app-debug.apk`
- For zero-root background multitasking on Android: connect USB cable → **Android ADB** tab → click **Enable USB Tunnel** → click **Spawn Virtual Display**.
- For zero-STT live AI text on your PC floating overlay: open **MirrorBridge** on Android → tap **Enable Live AI Text Sync (Accessibility)**, turn on **Captions (`CC`)** in Gemini Live, and press **`Ctrl+Shift+C`** on PC.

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
├── shared/
│   └── PROTOCOL.md                 # Canonical v1 wire protocol (WS JSON + 9-byte binary + IPC)
├── desktop/                        # Windows & macOS Tauri v2 + Rust + React/TS Studio HUD
│   ├── src/                        # Studio HUD (Preview, Audio Console, QR/ADB/BT/Direct Live)
│   └── src-tauri/                  # Rust engine + embedded zero-install mobile_web.html
├── mobile/
│   ├── android/                    # Native Kotlin Android Companion (AudioPlaybackCapture + PiP)
│   ├── android-lsposed/            # Native Kotlin LSPosed Module (Camera2 + AudioRecord/Track)
│   └── ios/                        # Native SwiftUI iOS App + ReplayKit Broadcast Extension
└── scripts/                        # One-command build helpers for Windows, macOS, and Android
```

---

## Security & Privacy
- Every WebSocket session requires a rotating **6-digit pairing PIN** (`4001` close on mismatch).
- **Privacy Shutter (`Ctrl+Shift+P`)** immediately halts capture and renders an opaque privacy shield on the phone so sensitive windows never leak to Live AI.
- Optional Direct Live API keys live **strictly in process RAM** and are never written to disk.
