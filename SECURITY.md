# Security Policy

MirrorBridge streams desktop visuals and microphone audio over your local network or USB, so security and privacy are first-class design invariants.

## Built-In Security Guarantees

- **Mandatory 6-digit Pairing PIN**: Every WebSocket session must authenticate via a rotating 6-digit PIN (`4001` close on mismatch).
- **Local-First Architecture**: LAN Wi-Fi (`ws://<LAN-IP>:7878/ws`) and wired USB (`adb reverse tcp:7878`) stay strictly on your local network or USB cable — MirrorBridge never routes your screen or voice through any third-party relay server.
- **Instant Privacy Shutter (`Ctrl+Shift+P`)**: Immediately halts screen capture and clears the displayed frame on connected phones.
- **Zero Disk Persistence for API Keys**: Optional Direct Live API keys (Gemini Multimodal Live / OpenAI Realtime) live strictly in process RAM and are never written to disk, logs, or telemetry.
- **Scoped Android Accessibility Service**: The opt-in `LiveCaptionAccessibilityService` filters strictly to supported AI & caption packages and skips password and editable input fields.

## Supported Versions

Only the latest commit on `main` and the latest tagged release receive security fixes.

## Reporting a Vulnerability

Please **do not** open a public GitHub issue for security vulnerabilities.

Instead, report vulnerabilities privately using **GitHub Security Advisories**:
1. Go to the **Security** tab of `Git-Aarya/MirrorBridge`.
2. Click **Report a vulnerability** to open a private advisory draft directly with the maintainers.

Please include:
- A clear description of the vulnerability and affected runtime(s) (`desktop`, `mobile_web.html`, `mobile/android`, `mobile/android-lsposed`, or `mobile/ios`).
- Minimal reproduction steps or proof-of-concept.
- Potential impact and any suggested remediation.

We aim to acknowledge reports within 72 hours and coordinate a fix before public disclosure.
