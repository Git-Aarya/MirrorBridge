# Contributing to MirrorBridge

Thanks for your interest in contributing to **MirrorBridge**! Contributions of all kinds — bug reports, platform testing (especially macOS and iOS), audio/video optimizations, and UI polish — are welcome.

---

## Before You Start

1. Read [AGENTS.md](AGENTS.md) for a quick repository map, build commands, and already-solved platform gotchas.
2. Read [shared/PROTOCOL.md](shared/PROTOCOL.md) before changing any WebSocket binary frames, JSON control messages, or Android local IPC packets. All 5 runtimes (`desktop`, embedded `mobile_web.html`, `mobile/android`, `mobile/android-lsposed`, and `mobile/ios`) must stay wire-compatible.
3. **Working on iOS or macOS?** Check [docs/APPLE_CONTRIBUTORS.md](docs/APPLE_CONTRIBUTORS.md) for the live checklist of Apple-specific verification items, Xcode build commands, and Archytas design tokens.

---

## Development Setup

### Desktop (Windows & macOS)
Requires **Rust (stable)**, **Node.js 20+**, and platform WebView dependencies (WebView2 on Windows, Xcode CLI tools on macOS).

```bash
cd desktop
npm install
npm run build

cd src-tauri
cargo test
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
xcodegen generate
```

---

## Pull Request Guidelines

- **Stay lightweight**: Avoid heavy runtimes or large dependencies when native platform APIs or small crates work cleanly.
- **Keep mobile OS expectations honest**: Respect iOS and unrooted Android sandbox constraints; keep rooted hooks strictly inside `mobile/android-lsposed`.
- **Privacy & security**: Keep 6-digit PIN auth on WebSocket sessions, keep Privacy Shutter instant, and never persist user API keys to disk.
- **Tests**: Run the relevant unit/integration test suite before opening a PR (`cargo test`, `gradlew testDebugUnitTest`, or `swift test`).
- **Commit messages**: Use clear conventional commits (`feat(...)`, `fix(...)`, `docs(...)`, `refactor(...)`).
