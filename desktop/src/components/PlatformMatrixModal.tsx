import React from "react";
import { ShieldAlert, X } from "lucide-react";

interface Props {
  onClose: () => void;
}

export const PlatformMatrixModal: React.FC<Props> = ({ onClose }) => {
  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div className="modal-card" data-glow="" onClick={(e) => e.stopPropagation()}>
        <div className="panel-header">
          <div className="panel-title">
            <ShieldAlert size={14} color="var(--accent-text)" />
            Cross-Platform Capabilities &amp; Setup Matrix
          </div>
          <button className="btn-sm" onClick={onClose}>
            <X size={14} /> Close
          </button>
        </div>

        <div className="panel-body" style={{ display: "flex", flexDirection: "column", gap: 14 }}>
          <div className="info-callout">
            Mobile OS sandboxes restrict third-party apps from silently hijacking another app's
            camera or microphone without root. MirrorBridge implements the{" "}
            <strong>strongest real mechanism available on every platform</strong> so you get a
            reliable, zero-fluff workflow on Windows, macOS, Android, and iOS.
          </div>

          <table className="matrix-table">
            <thead>
              <tr>
                <th>Platform / Mode</th>
                <th>PC Screen → AI Vision</th>
                <th>AI Voice → PC Headset</th>
                <th>PC Mic → AI</th>
                <th>Watch YouTube on Phone?</th>
              </tr>
            </thead>
            <tbody>
              <tr>
                <td>
                  <strong>Android (No Root)</strong>
                  <div style={{ fontSize: 11, color: "var(--text-muted)" }}>Android 10–16</div>
                </td>
                <td>
                  Android 14+ Single-App Screen Share of MirrorBridge, OR{" "}
                  <strong>ADB Background Virtual Display</strong> (Display #2)
                </td>
                <td>
                  <code>AudioPlaybackCapture</code> with automatic{" "}
                  <strong>YouTube / Spotify / Netflix UID exclusion</strong> over USB/LAN
                </td>
                <td>
                  <strong>Phone Mic Pass-Through</strong> (Laptop Speakers next to phone, 3.5mm/USB-C
                  audio cable, or BT Hands-Free AG) — <em>unrooted Android blocks software mic injection</em>
                </td>
                <td>
                  <strong style={{ color: "var(--success)" }}>Yes</strong> via ADB Virtual Display +
                  YouTube UID exclusion
                </td>
              </tr>

              <tr>
                <td>
                  <strong>Android (Root + LSPosed)</strong>
                  <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                    <code>mobile/android-lsposed</code>
                  </div>
                </td>
                <td>
                  <strong>True Camera2 Hook:</strong> injects PC screen directly into Gemini /
                  ChatGPT's native <em>Camera</em> feed
                </td>
                <td>
                  <strong>True AudioTrack Hook:</strong> redirects AI voice to PC headset &amp;
                  silences local phone speaker
                </td>
                <td>
                  <strong>True AudioRecord Hook:</strong> injects PC headset mic directly into AI
                  app buffer
                </td>
                <td>
                  <strong style={{ color: "var(--success)" }}>Yes (100% invisible background)</strong>
                </td>
              </tr>

              <tr>
                <td>
                  <strong>iOS (Stock iPhone / iPad)</strong>
                  <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                    SwiftUI App or Instant Safari QR
                  </div>
                </td>
                <td>
                  Fullscreen MirrorBridge Screen Viewer used with Gemini / ChatGPT Screen Share{" "}
                  <em>(iOS blocks Camera2/AVCapture injection into other apps)</em>
                </td>
                <td>
                  Built-in <strong>Windows Bluetooth A2DP Sink</strong> OR ReplayKit Broadcast
                  Extension audio stream
                </td>
                <td>
                  <strong>Phone Mic Pass-Through</strong> (Laptop/MacBook Speakers next to iPhone,
                  USB-C audio interface, or Direct Live) — <em>iOS sandbox blocks cross-app mic injection</em>
                </td>
                <td>
                  <strong style={{ color: "var(--warn)" }}>Limited by iOS</strong> (single foreground
                  screen share &amp; shared audio route — use Direct Live for free phone)
                </td>
              </tr>

              <tr>
                <td>
                  <strong>Direct PC Live Mode</strong>
                  <div style={{ fontSize: 11, color: "var(--text-muted)" }}>Windows &amp; macOS</div>
                </td>
                <td>
                  <strong>Native Direct:</strong> streams PC screen frames straight to Gemini Live
                  API / OpenAI Realtime
                </td>
                <td>
                  <strong>Native Direct:</strong> WASAPI / CoreAudio straight to PC headset
                </td>
                <td>
                  <strong>Native Direct:</strong> PC headset mic directly to Live API
                </td>
                <td>
                  <strong style={{ color: "var(--success)" }}>Yes (phone 100% untouched)</strong>
                </td>
              </tr>
            </tbody>
          </table>

          <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 10 }}>
            <div className="audio-channel">
              <div style={{ fontWeight: 700, color: "var(--accent-text)" }}>
                Quickstart: Unrooted Android + Gemini Live
              </div>
              <ol style={{ margin: 0, paddingLeft: 16, color: "var(--text-secondary)", lineHeight: 1.55 }}>
                <li>Plug USB cable (optional) &amp; click <strong>Enable USB Tunnel</strong>, or scan the QR code over Wi-Fi.</li>
                <li>In MirrorBridge Android, tap <strong>Start Isolated Audio Bridge</strong> (automatically excludes YouTube).</li>
                <li>Open Gemini Live → tap <strong>Share Screen</strong> → choose <em>Share a single app → MirrorBridge</em> (or spawn the ADB Virtual Display!).</li>
                <li>Put your PC headset on and talk naturally.</li>
              </ol>
            </div>
            <div className="audio-channel">
              <div style={{ fontWeight: 700, color: "var(--success)" }}>
                Quickstart: iOS + Windows / macOS
              </div>
              <ol style={{ margin: 0, paddingLeft: 16, color: "var(--text-secondary)", lineHeight: 1.55 }}>
                <li>Point iPhone camera at the QR code to launch the <strong>Zero-Install Safari Bridge</strong> (or build the native SwiftUI app in <code>mobile/ios</code>).</li>
                <li>On Windows, open the <strong>BT Audio</strong> tab and connect your paired iPhone to route Gemini's voice into your PC headset.</li>
                <li>Tap video once to hide browser chrome, start Gemini / ChatGPT Screen Share, or switch to <strong>Direct Live</strong> to keep iPhone completely free.</li>
              </ol>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
