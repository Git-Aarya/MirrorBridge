<p align="center">
  <img src="docs/images/social-preview.png" alt="MirrorBridge — Lightweight PC Screen & Headset Bridge for Live AI" width="100%" />
</p>

<p align="center">
  <a href="https://github.com/Git-Aarya/MirrorBridge/releases/latest"><img src="https://img.shields.io/github/v/release/Git-Aarya/MirrorBridge?style=flat-square&color=0047ff&label=Download" alt="Latest Release" /></a>
  <a href="https://github.com/Git-Aarya/MirrorBridge/actions/workflows/ci.yml"><img src="https://img.shields.io/github/actions/workflow/status/Git-Aarya/MirrorBridge/ci.yml?style=flat-square&label=CI" alt="CI Status" /></a>
  <a href="https://github.com/Git-Aarya/MirrorBridge/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22"><img src="https://img.shields.io/github/issues/Git-Aarya/MirrorBridge/good%20first%20issue?style=flat-square&color=0047ff&label=good%20first%20issues" alt="Good First Issues" /></a>
  <a href="https://github.com/Git-Aarya/MirrorBridge/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22"><img src="https://img.shields.io/github/issues/Git-Aarya/MirrorBridge/help%20wanted?style=flat-square&color=5b8cff&label=help%20wanted" alt="Help Wanted" /></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-34c759?style=flat-square" alt="MIT License" /></a>
  <img src="https://img.shields.io/badge/Desktop-Windows%20%7C%20macOS-0f1013?style=flat-square" alt="Windows and macOS" />
  <img src="https://img.shields.io/badge/Mobile-Android%20%7C%20iOS%20%7C%20Web-0f1013?style=flat-square" alt="Android, iOS, and Web" />
  <img src="https://img.shields.io/badge/Binary-~4.2%20MB-0f1013?style=flat-square&logo=rust&logoColor=5b8cff" alt="4.2 MB Rust Binary" />
</p>

<p align="center">
  <strong>Stream your PC screen, headset audio, and live AI captions between your computer and phone — built for Gemini Live, ChatGPT Live/Voice, and universal mobile AI apps, with zero Electron bloat.</strong>
</p>

<p align="center">
  <a href="#download">Download</a> •
  <a href="#screenshots">Screenshots</a> •
  <a href="#key-features">Features</a> •
  <a href="#architecture">Architecture</a> •
  <a href="#honest-platform-capabilities">Platform Matrix</a> •
  <a href="#build-from-source">Build</a> •
  <a href="#contributing">Contribute</a> •
  <a href="ROADMAP.md">Roadmap</a>
</p>

---

## Download

Prebuilt packages are published on [**GitHub Releases**](https://github.com/Git-Aarya/MirrorBridge/releases) (or [build from source](#build-from-source) in 1 command):

| Platform | Package | What to Pick |
| :--- | :--- | :--- |
| **Windows (Portable)** | `MirrorBridge-*-windows-x64-portable.exe` | **Recommended** — single ~4.2 MB `.exe`, zero install |
| **Windows (Installer)** | `MirrorBridge-*-windows-x64-setup.exe` / `.msi` | Standard Start Menu installer |
| **macOS (Apple Silicon & Intel)** | `MirrorBridge-*-macos-universal.dmg` | Universal binary for M1–M4 and Intel Macs |
| **Android Companion** | `MirrorBridge-*-android-companion.apk` | For **zero-STT live PC captions**, wired USB mode, & audio isolation *(or skip installing and scan the QR code in Chrome)* |
| **Android Rooted Camera** | `MirrorBridge-*-android-lsposed-rooted.apk` | *Optional, rooted Android only* — `Camera2` virtual camera feed over wired USB |
| **iOS (iPhone / iPad)** | Zero-install QR scan in Safari *(or `*-ios-xcode-source.zip`)* | Instant web viewer via QR code, or build the native SwiftUI app in Xcode |

> **30-Second Quick Start:** **1.** Launch MirrorBridge on PC/Mac → **2.** Scan the QR code with your phone camera (no phone install required) → **3.** Open **Gemini Live** or **ChatGPT Voice** and tap **Share screen** *(on Windows, click **Connect Sink** in the **BT Audio** tab to route AI voice straight to your PC headset)*.

---

## Why MirrorBridge?

Consumer desktop clients for **Gemini** and **ChatGPT** often restrict real-time screen-sharing + voice Live features to mobile apps. **MirrorBridge** bridges that gap cleanly across **Windows, macOS, Android, and iOS** while staying radically lightweight:

- **~4.2 MB standalone desktop executable** and **~40 MB RAM** (Rust + Tauri v2 + native WebView — roughly 50× smaller than Electron).
- **Zero-install instant pairing** — scan a QR code on iPhone or Android to view your PC screen immediately in Safari or Chrome, or install the native Android / iOS app for wired USB, audio isolation, and zero-STT live captions.
- **Honest about mobile OS boundaries** — no fake claims about impossible unrooted OS hooks; uses the strongest real native API available on each platform.

---

## Screenshots

### Desktop Studio HUD (`Windows` & `macOS`)
<p align="center">
  <img src="docs/images/desktop-hud.png" alt="MirrorBridge Desktop Studio HUD showing live PC screen feed, bidirectional headset audio console, adaptive noise gate, and QR pairing" width="100%" />
</p>

<table>
  <tr>
    <td width="46%" valign="top">
      <strong>Windows Native Bluetooth A2DP Audio Sink</strong><br />
      Route phone AI voice straight into your PC headset with independent per-session volume and a 1-click <strong>Mute BT</strong> button that never affects other PC apps.
      <br /><br />
      <img src="docs/images/bt-audio-sink.png" alt="MirrorBridge Bluetooth Audio Sink tab with per-session volume slider and Mute BT button" width="100%" />
    </td>
    <td width="30%" valign="top">
      <strong>Zero-Install Mobile Web Bridge</strong><br />
      Scan QR in iPhone Safari or Android Chrome — includes dual keep-awake, <code>AudioContext</code> recovery, and auto-reconnect.
      <br /><br />
      <img src="docs/images/mobile-web.png" alt="MirrorBridge mobile web bridge connect view" width="100%" />
    </td>
    <td width="24%" valign="top">
      <strong>Minimal Floating Captions (<code>Ctrl+Shift+C</code>)</strong><br />
      Frameless, draggable overlay showing live zero-STT AI text from Android / Direct Live.
      <br /><br />
      <img src="docs/images/caption-overlay.png" alt="MirrorBridge minimal draggable floating PC caption overlay" width="100%" />
    </td>
  </tr>
</table>

---

## Key Features

### Desktop (`desktop/` — Rust + Tauri v2 + React/TypeScript)
- **Adaptive Screen Capture**: Native Windows (DXGI/Win32) & macOS (CoreGraphics/ScreenCaptureKit) via `xcap`, capturing either a full display or a single selected window (window capture pauses rather than falling back to a full display if that window closes or is minimized) with a **48×27 luma delta frame-skipper** that skips static desktop frames (~75–85% bandwidth saved) while keeping code and text razor sharp.
- **Privacy Shutter & Frame Freeze**: Press **`Ctrl+Shift+P`** anytime to instantly halt capture and display an opaque privacy shield on your phone.
- **Bidirectional Headset Audio Engine**: Native WASAPI / CoreAudio (`cpal`) 16 kHz mono PCM16 pipeline featuring automatic headset hot-plug switching & stream error recovery on Windows and macOS, an **adaptive ambient noise gate** (default `120`, 280 ms hysteresis hold, 60 ms release, post-gain RMS metering, 2-second room calibration), Push-to-Talk, and **Live Phone Mic Pass-Through** (with built-in anti-feedback guard) to route your PC headset mic to a separate speaker, 3.5mm/USB-C audio cable, or HFP AG endpoint for unrooted phones.
- **Windows Bluetooth A2DP Sink + Per-Session Volume/Mute**: Built-in WinRT `AudioPlaybackConnection` receiver paired with CoreAudio `IAudioSessionManager2` / `ISimpleAudioVolume` controls so you can adjust or mute *only* incoming phone audio inside MirrorBridge.
- **Embedded Zero-Install Mobile Web Receiver**: Served directly from the Rust server at `GET /` with rotating **6-digit PIN** auth, mDNS (`_mirrorbridge._tcp.local.`), dual screen keep-awake (Wake Lock + non-HTTPS video loop), `AudioContext` anti-suspend keepalive, and automatic exponential-backoff reconnect.
- **Optional Click-Through Pointer Guidance Mode (`Ctrl+Shift+G`, Off by Default)**: Let the AI highlight exact buttons or regions directly on your PC monitor with animated cobalt callouts. Automatically adapts a dynamic aspect-ratio coordinate grid (`A–J × 1–6` on 16:10, `A–K × 1–6` on 16:9, `A–N × 1–6` on 21:9, portrait-aware) stamped strictly onto the outbound AI frame (invisible on your screen), parses `[[C4 "Label"]]` / box directives while stripping coordinate tags from live captions, supports **silent mic instruction injection** (synthesized locally into the outgoing AI mic stream without playing on your headset), and hooks native `highlight_screen` tool calls + optional silent text-only mode in Direct Live.
- **Optional Zero-Phone Direct Live Mode**: Stream your PC screen + headset directly to the **Gemini Multimodal Live API** or **OpenAI Realtime API** (API keys stay strictly in RAM — never saved to disk).

### Mobile (`mobile/android/`, `mobile/android-lsposed/`, `mobile/ios/`)
- **Android Companion (`mobile/android/`, Native Kotlin + Jetpack Compose)**:
  - **Zero-STT Live AI Text Sync**: Opt-in `LiveCaptionAccessibilityService` reads Gemini Live / ChatGPT's live on-screen captions directly (no speech-to-text) and streams them to your minimal PC floating overlay.
  - **Wired USB Tunnel (`adb reverse`)** for sub-15 ms zero-Wi-Fi-lag streaming, plus LAN mDNS discovery, pinch-to-zoom fullscreen viewer, Picture-in-Picture, and `AudioPlaybackCapture` per-app media isolation.
- **Optional Rooted Android Camera Module (`mobile/android-lsposed/`, Kotlin LSPosed)**:
  - For **rooted Android devices only** (Magisk/KernelSU + LSPosed): hooks `Camera2`, `AudioRecord`, and `AudioTrack` inside scoped AI apps to inject your PC screen directly into the app's **Camera** feed (recommended over a **wired USB connection** for stability and low latency).
- **iOS Companion + ReplayKit Broadcast Extension (`mobile/ios/`, Native SwiftUI)**:
  - Native `Network.framework` Bonjour discovery, QR scanner, fullscreen viewer, `AVAudioEngine` headset audio, and a ReplayKit `RPBroadcastSampleHandler` extension (or connect instantly with zero install via iOS Safari QR scan).

---

## Architecture

```mermaid
flowchart LR
    subgraph Desktop["PC / Mac Desktop App (Rust + Tauri v2)"]
        SC["Screen Capture (xcap)<br/>48x27 Delta Frame Skip"]
        AU["Audio Engine (cpal)<br/>Adaptive Gate + Hysteresis"]
        BT["Windows BT A2DP Sink<br/>Per-Session Volume & Mute"]
        OV["Minimal Floating Overlay<br/>Ctrl+Shift+C (Zero STT)"]
        SRV["Local Bridge Server (axum)<br/>PIN Auth WS + Web Receiver + mDNS"]
        DL["Direct Live Mode (Optional)<br/>Gemini Live / OpenAI Realtime"]
    end

    subgraph Phone["Phone Companion (Android / iOS / Web)"]
        WEB["Zero-Install Web Viewer<br/>Safari / Chrome"]
        AND["Android Companion (Kotlin)<br/>Screen Viewer + AudioPlaybackCapture<br/>+ LiveCaptionAccessibilityService"]
        LS["Rooted LSPosed Module (Optional)<br/>Wired Camera2 + Audio Hooks"]
        IOS["iOS Companion (SwiftUI)<br/>Screen Viewer + ReplayKit"]
    end

    SC --> SRV
    AU <--> SRV
    SRV --> OV
    DL --> OV
    SRV <== "LAN Wi-Fi / QR" ==> WEB
    SRV <== "Wired USB (adb reverse) or LAN" ==> AND
    AND <== "Local IPC :7879" ==> LS
    SRV <== "LAN Wi-Fi / Bonjour" ==> IOS
    Phone -. "Bluetooth A2DP" .-> BT
```

See [shared/PROTOCOL.md](shared/PROTOCOL.md) for the canonical binary (`9-byte LE header`) and JSON control protocol specification shared across all five runtimes.

---

## Honest Platform Capabilities

| Feature | Unrooted Android (10–16) | Rooted Android (LSPosed) | Stock iOS (16+) | Direct PC Live (Win/macOS) |
| :--- | :--- | :--- | :--- | :--- |
| **PC Screen → AI Vision** | **Screen Share** (MirrorBridge web or app visible on screen; Gemini locks Android's picker to *Entire screen*) | **Virtual Camera Feed Only (`Camera2` hook)** — recommended over **wired USB** | **Screen Share** via SwiftUI app or instant Safari QR bridge | Native PC screen capture directly to Gemini Live API |
| **AI Voice → PC Headset** | **Windows BT A2DP Sink** (with in-app BT volume & mute) or Android `AudioPlaybackCapture` | **`AudioTrack` hook** over wired USB/LAN | **Windows BT A2DP Sink** or ReplayKit Broadcast Audio | Native WASAPI / CoreAudio directly to PC headset |
| **PC Headset Mic → AI** | **Live Phone Mic Pass-Through** (Laptop Speakers / 3.5mm / USB-C / HFP AG) — unrooted Android blocks software mic injection | **`AudioRecord` hook** over wired USB/LAN | **Live Phone Mic Pass-Through** (Laptop/MacBook Speakers / USB-C audio interface) | Native WASAPI / CoreAudio mic directly to Live API |
| **Zero-STT Live Text Overlay on PC** | **Yes** (native Android app `LiveCaptionAccessibilityService`) | **Yes** | Direct Live only (iOS cannot read other apps' UI) | **Yes** (native API text stream) |
| **Phone Background Multitasking** | **Not supported yet** *(deferred — see [Roadmap](#roadmap))* | **Experimental** (via `Camera2` hook over wired USB) | **Not supported** (iOS sandbox; use Direct PC Live) | **Yes** (phone untouched) |

---

## Build from Source

### 1. Desktop App (Windows & macOS)

#### Windows (PowerShell)
```powershell
.\scripts\build-desktop-windows.ps1 -Release
.\desktop\src-tauri\target\release\mirrorbridge.exe
```

#### macOS (Terminal)
```bash
chmod +x scripts/build-desktop-macos.sh
./scripts/build-desktop-macos.sh release
```

**First launch on macOS**

1. macOS asks for **Screen & System Audio Recording**. Turn MirrorBridge on in System Settings → Privacy & Security, then restart MirrorBridge. Without it, macOS hides every other app's windows from the mirror.
2. Allow the **microphone** so your voice reaches the phone, and **local network** if asked so the phone can find the Mac.

Local builds are ad-hoc signed, so macOS treats every rebuild as a new app. If MirrorBridge is already switched on but still asks, remove it from the list with the minus button and add it again. To keep permissions between builds, set `APPLE_SIGNING_IDENTITY` to a signing certificate before running the script.

**Phone audio on macOS:** a Mac cannot act as a Bluetooth speaker for a phone. Use AirPlay Receiver (iPhone) or the MirrorBridge companion app over Wi-Fi. Bluetooth headsets connected *to the Mac* work normally.

---

### 2. Connect Your Phone (3 Options)

#### Option A — Zero-Install Instant Web Bridge (Fastest for iOS & Android)
1. Launch **MirrorBridge** on your PC/Mac.
2. Point your phone camera at the **QR Code** in the **Pair Phone** tab and tap **Connect Bridge**.
3. Tap the mirrored screen once to hide browser bars, then open **Gemini Live** (or **ChatGPT Live**) and tap **Share screen**.
4. *(Windows)* Open the **BT Audio** tab → click **Connect Sink** next to your paired phone to route AI audio to your PC headset (with independent in-app **Mute BT** and volume controls).

#### Option B — Native Android Companion App (Zero-STT Live Text Overlay + Wired USB)
```powershell
.\scripts\build-android.ps1 -Install
```
- **Companion APK**: `mobile/android/app/build/outputs/apk/debug/app-debug.apk`
  - **Live Text Overlay (Zero STT)**: Open **MirrorBridge** on Android → tap **Enable Live AI Text Sync (Accessibility)** → enable **Captions (`CC`)** inside Gemini Live → press **`Ctrl+Shift+C`** on PC to show the minimal floating text overlay.
  - **Wired USB Mode**: Connect via USB (USB Debugging enabled) → **Android ADB** tab → click **Enable USB Tunnel**, then tap **USB** in the Android app.
- **Optional Rooted Camera Module** *(rooted Android only, recommended over wired USB)*:
  - APK: `mobile/android-lsposed/app/build/outputs/apk/debug/app-debug.apk`
  - Enable in LSPosed Manager for Gemini/ChatGPT to feed your PC screen directly into the app's **Camera** feed.

#### Option C — Native iOS App (macOS + Xcode)
```bash
cd mobile/ios
swift test                 # Unit tests for MirrorBridgeCore
xcodegen generate          # Generates MirrorBridge.xcodeproj (App + ReplayKit Extension)
open MirrorBridge.xcodeproj
```

---

## Keyboard Shortcuts

| Shortcut | Action |
| :--- | :--- |
| `Ctrl + Shift + P` | Toggle **Privacy Shutter** (instantly blanks PC screen on phone) |
| `Ctrl + Shift + C` | Toggle optional **Minimal Floating Caption Overlay** |
| `Ctrl + Shift + G` | Toggle optional **Pointer Guidance Mode** (click-through AI screen highlights) |

---

## Roadmap

See [ROADMAP.md](ROADMAP.md) for the full near-term and medium-term plan (including prebuilt `v0.1.0` releases, single-window capture, persistent preferences, Android in-app QR scanner, and Apple hardware verification).

---

## Repository Structure

```text
MirrorBridge/
├── AGENTS.md                       # Orientation guide for contributors & AI coding tools
├── CONTRIBUTING.md                 # Build instructions & PR guidelines
├── LICENSE                         # MIT License
├── docs/images/                    # README banner & verified app screenshots
├── shared/
│   └── PROTOCOL.md                 # Canonical v1 binary + JSON wire protocol spec
├── desktop/                        # Windows & macOS Tauri v2 + Rust + React/TS app
│   ├── src/                        # Studio HUD + optional minimal caption overlay (#overlay)
│   └── src-tauri/                  # Native Rust engine + embedded mobile_web.html
├── mobile/
│   ├── android/                    # Native Kotlin Android app (Live Text Sync, USB ADB, AudioPlaybackCapture)
│   ├── android-lsposed/            # Optional rooted Android LSPosed Camera2 & audio hook module
│   └── ios/                        # Native SwiftUI iOS 16+ app + ReplayKit Broadcast Extension
└── scripts/                        # Helper build scripts for Windows, macOS, and Android
```

---

## Security & Privacy
- Every WebSocket session requires a rotating **6-digit pairing PIN** (`4001` close on mismatch).
- **Privacy Shutter (`Ctrl+Shift+P`)** halts frame capture immediately and clears the phone display.
- Android's opt-in `LiveCaptionAccessibilityService` is strictly scoped to AI & Live Caption packages and skips password fields and editable inputs.
- Optional Direct Live API keys are stored **strictly in process RAM** and never written to disk.

---

## Contributing

MirrorBridge welcomes contributors of all experience levels — whether you write **Rust**, **React/TypeScript**, **Kotlin/Jetpack Compose**, or **Swift/SwiftUI**, or simply want to test on **macOS / iPhone / iPad**!

| Ways to Jump In | Link |
| :--- | :--- |
| **New to MirrorBridge?** | Browse [`good first issue`](https://github.com/Git-Aarya/MirrorBridge/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) |
| **Ready for bigger features?** | Browse [`help wanted`](https://github.com/Git-Aarya/MirrorBridge/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22) |
| **Have a Mac / iPhone / iPad?** | Check [docs/APPLE_CONTRIBUTORS.md](docs/APPLE_CONTRIBUTORS.md) & [Issue #1](https://github.com/Git-Aarya/MirrorBridge/issues/1) |
| **Questions, ideas, or show your setup?** | Join [GitHub Discussions](https://github.com/Git-Aarya/MirrorBridge/discussions) |

Start with [CONTRIBUTING.md](CONTRIBUTING.md), [AGENTS.md](AGENTS.md), and [shared/PROTOCOL.md](shared/PROTOCOL.md). All participants agree to our [Code of Conduct](CODE_OF_CONDUCT.md); report security issues privately via [SECURITY.md](SECURITY.md).

If MirrorBridge saves you time, consider giving the repo a ⭐ on GitHub to help others discover it!

## License

MirrorBridge is open source under the [MIT License](LICENSE).

---

<p align="center">
  <sub>MirrorBridge is an <a href="https://archytas.tech"><strong>Archytas</strong></a> product.</sub>
</p>
