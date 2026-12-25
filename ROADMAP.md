# MirrorBridge Roadmap

MirrorBridge aims to remain the **lightest, lowest-latency, most honest cross-platform screen & headset bridge** for mobile and desktop Live AI workflows — with zero Electron bloat and full respect for mobile OS sandboxes.

Want to help build any item below? Check our open [`good first issue`](https://github.com/Git-Aarya/MirrorBridge/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22) and [`help wanted`](https://github.com/Git-Aarya/MirrorBridge/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22) issues or start a thread in [GitHub Discussions](https://github.com/Git-Aarya/MirrorBridge/discussions).

---

## Shipped Highlights
- **~4.2 MB native desktop binary** (Rust + Tauri v2 + React/TS) for Windows & macOS with 48×27 delta frame skipping
- **Archytas obsidian & cobalt design system** unified across Desktop HUD, overlays, zero-install mobile web viewer, Android, and iOS
- **Keep-listening & session continuity**: dual Wake Lock + non-HTTPS video keep-awake, `AudioContext` anti-suspend recovery, stale-socket watchdogs, and automatic reconnect across Web, Android, and iOS
- **Headset hot-plug auto-switching & Live Phone Mic Pass-Through** on Windows and macOS with anti-feedback guard
- **Windows native Bluetooth A2DP Sink** with independent per-session WASAPI volume & mute
- **Zero-STT floating PC caption overlay** (`Ctrl+Shift+C`) + **optional click-through Pointer Guidance Mode** (`Ctrl+Shift+G`)
- **Zero-phone Direct Live Mode** (Gemini Multimodal Live + OpenAI Realtime)

---

## Near-Term (Next Milestones)
- [ ] **First Tagged Prebuilt Release (`v0.1.0`)**: Publish automated Windows (`.exe`/`.msi`), macOS Universal (`.dmg`), Android Companion & LSPosed (`.apk`), and iOS Xcode source archives via `.github/workflows/release.yml`
- [ ] **Apple Hardware Verification & Polish** ([#1](https://github.com/Git-Aarya/MirrorBridge/issues/1)): End-to-end physical iPhone/iPad & macOS verification of Archytas UI, CoreAudio hot-plug, Live Mic Pass-Through, and `AudioEngine` Gemini Live coexistence
- [ ] **Persistent Non-Sensitive Desktop Preferences**: Remember monitor selection, FPS, quality, noise gate, and audio device choices across app restarts (keeping PIN ephemeral and API keys RAM-only)
- [ ] **Android In-App Camera QR Scanner**: Match the iOS companion's 1-tap camera QR scanner directly inside `mobile/android`
- [ ] **Keyboard Shortcut Cheatsheet (`?`)**: Accessible overlay in Desktop HUD listing all hotkeys and quick setup links

---

## Medium-Term
- [ ] **Single-Window & Custom Region Capture**: Share only a chosen app window or cropped screen region instead of an entire display
- [ ] **Optional Local TLS (`https://` / `wss://`) Mode**: Self-signed LAN certificate option for mobile browsers that require secure contexts for native Wake Lock and browser SpeechRecognition
- [ ] **System Tray Mode & Background Minimize**: Minimize MirrorBridge cleanly to Windows System Tray / macOS Menu Bar with quick Shutter & Captions toggles
- [ ] **Linux Desktop Support**: Wayland (PipeWire) & X11 screen capture + PulseAudio/PipeWire verification

---

## Deferred / Platform-Constrained
- **Unrooted Android Background Multitasking**: Deferred while Gemini Live restricts Android's MediaProjection picker to full-display capture (`createConfigForDefaultDisplay()`). We track upstream Android/Gemini changes and revisit whenever single-app background sharing becomes reliable without root.
