# Contributing to MirrorBridge

Thanks for your interest in contributing to **MirrorBridge**! Whether you work in **Rust**, **React/TypeScript**, **Kotlin/Jetpack Compose**, **Swift/SwiftUI**, or simply want to test on **macOS / iOS / Android / Windows**, your contributions make a huge difference.

---

## Your First Contribution in 10 Minutes

1. **Pick an issue**: Browse [`good first issue`](https://github.com/Git-Aarya/MirrorBridge/issues?q=is%3Aissue+is%3Aopen+label%3A%22good+first+issue%22), [`help wanted`](https://github.com/Git-Aarya/MirrorBridge/issues?q=is%3Aissue+is%3Aopen+label%3A%22help+wanted%22), or the [iOS & macOS Contributor Checklist](docs/APPLE_CONTRIBUTORS.md) ([Issue #1](https://github.com/Git-Aarya/MirrorBridge/issues/1)). Leave a quick comment so nobody duplicates your work.
2. **Read the essentials**:
   - [AGENTS.md](AGENTS.md) — fast repository map, build commands, and already-solved platform gotchas.
   - [shared/PROTOCOL.md](shared/PROTOCOL.md) — canonical v1 binary & JSON wire spec shared across all 5 runtimes (`desktop`, `mobile_web.html`, `mobile/android`, `mobile/android-lsposed`, `mobile/ios`).
3. **Branch, build & test** using the stack commands below.
4. **Open a Pull Request** against `main` using our PR template.

---

## Where to Look by Stack

| Stack | Directory | Key Entry Points |
| :--- | :--- | :--- |
| **Rust / Tauri v2 Backend** | `desktop/src-tauri/src/` | `capture.rs`, `audio.rs`, `server.rs`, `bluetooth.rs`, `macos.rs`, `pointer.rs`, `direct_live.rs` |
| **React / TypeScript HUD** | `desktop/src/` | `App.tsx`, `index.css`, `components/AudioConsole.tsx`, `components/PairingPanel.tsx` |
| **Zero-Install Mobile Web** | `desktop/src-tauri/assets/` | `mobile_web.html` (embedded via `include_str!`) |
| **Android (Kotlin + Compose)** | `mobile/android/` | `BridgeClient.kt`, `BridgeAudioService.kt`, `LiveCaptionAccessibilityService.kt`, `MirrorBridgeScreen.kt` |
| **Rooted Android (LSPosed)** | `mobile/android-lsposed/` | `Camera2Hook.kt`, `AudioRecordHook.kt`, `AudioTrackHook.kt` |
| **iOS (SwiftUI + ReplayKit)** | `mobile/ios/` | `BridgeClient.swift`, `AudioEngine.swift`, `ContentView.swift`, `ScreenViewerView.swift`, `SampleHandler.swift` |

---

## Development Setup

### Desktop (Windows & macOS)
Requires **Rust (stable)**, **Node.js 20+**, and platform WebView dependencies (WebView2 on Windows, Xcode CLI tools on macOS).

```bash
cd desktop
npm ci
npm run build

cd src-tauri
cargo test --locked
cargo build --release --features custom-protocol
```

> **Note:** Standalone release builds must include `--features custom-protocol` so Tauri bundles `desktop/dist` instead of pointing at `http://localhost:1420`.

### Android Companion & Optional LSPosed Module
Requires **JDK 21** and **Android SDK (API 35)**.

```bash
cd mobile/android
./gradlew testDebugUnitTest assembleDebug

cd ../android-lsposed
gradle testDebugUnitTest assembleDebug
```

### iOS Companion (macOS + Xcode)
Requires **Xcode 15+** and **XcodeGen**.

```bash
cd mobile/ios
swift test
brew install xcodegen && xcodegen generate
xcodebuild -project MirrorBridge.xcodeproj -scheme MirrorBridge -destination 'generic/platform=iOS Simulator' CODE_SIGNING_ALLOWED=NO build
```

---

## Pull Request Guidelines

- **Stay lightweight**: Avoid heavy runtimes or large dependencies when native platform APIs or small crates work cleanly.
- **Keep mobile OS expectations honest**: Respect iOS and unrooted Android sandbox constraints; keep rooted hooks strictly inside `mobile/android-lsposed`.
- **Keep the Archytas visual language consistent**: Follow the obsidian (`#000000` / `#0F1013`) + cobalt (`#0047FF` / `#5B8CFF`) tokens documented in [docs/APPLE_CONTRIBUTORS.md](docs/APPLE_CONTRIBUTORS.md#archytas-design-tokens-reference).
- **Privacy & security**: Keep 6-digit PIN auth on WebSocket sessions, keep Privacy Shutter instant, and never persist user API keys to disk. See [SECURITY.md](SECURITY.md).
- **Tests**: Run the relevant test suite (`cargo test`, `gradlew testDebugUnitTest`, or `swift test`) before opening a PR.
- **Commit messages**: Use clear conventional commits (`feat(...)`, `fix(...)`, `docs(...)`, `refactor(...)`).

---

## Community

All contributors and maintainers are expected to uphold our [Code of Conduct](CODE_OF_CONDUCT.md). Questions or ideas before opening a PR? Start a thread in [GitHub Discussions](https://github.com/Git-Aarya/MirrorBridge/discussions).
