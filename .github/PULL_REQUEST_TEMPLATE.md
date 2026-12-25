## Summary
Describe what this PR changes and why.

## Target Platforms
- [ ] Desktop (Windows)
- [ ] Desktop (macOS)
- [ ] Mobile Web (`mobile_web.html`)
- [ ] Android Companion / LSPosed (`mobile/android`, `mobile/android-lsposed`)
- [ ] iOS Companion / ReplayKit (`mobile/ios`)

## Verification
- [ ] Desktop frontend build (`cd desktop && npm run build`)
- [ ] Desktop Rust tests (`cd desktop/src-tauri && cargo test`)
- [ ] Android unit tests / APK (`cd mobile/android && ./gradlew testDebugUnitTest assembleDebug`)
- [ ] iOS core tests (`cd mobile/ios && swift test`)
- [ ] iOS Xcode Simulator / device build (`xcodegen generate && xcodebuild ...`)
- [ ] Updated [docs/APPLE_CONTRIBUTORS.md](docs/APPLE_CONTRIBUTORS.md) if this PR closes or verifies an iOS/macOS checklist item
- [ ] Confirmed wire protocol compatibility with [shared/PROTOCOL.md](shared/PROTOCOL.md) (if networking/media changed)

## Device / OS Tested On
- OS / Device:
- Notes / Screenshots:
