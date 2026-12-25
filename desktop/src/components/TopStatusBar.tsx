import React from "react";
import {
  Activity,
  Captions,
  Crosshair,
  Eye,
  EyeOff,
  HelpCircle,
  Pause,
  Play,
  Radio,
} from "lucide-react";
import type { TelemetrySnapshot } from "../types";

interface Props {
  telemetry: TelemetrySnapshot;
  onToggleShutter: () => void;
  onToggleStreaming: () => void;
  onToggleCaptions: () => void;
  onOpenPointer: () => void;
  onOpenMatrix: () => void;
}

/** Keeps throughput text at a stable max width (e.g. `980 kbps`, `1.4 Mbps`, `12 Mbps`). */
function formatKbps(kbps: number): string {
  const v = Math.max(0, kbps);
  if (v < 1000) return `${Math.round(v)} kbps`;
  const mbps = v / 1000;
  return mbps < 10 ? `${mbps.toFixed(1)} Mbps` : `${Math.round(mbps)} Mbps`;
}

export const TopStatusBar: React.FC<Props> = ({
  telemetry,
  onToggleShutter,
  onToggleStreaming,
  onToggleCaptions,
  onOpenPointer,
  onOpenMatrix,
}) => {
  const client = telemetry.connected_client;
  const direct = telemetry.direct_live;
  const totalFrames = telemetry.frames_sent + telemetry.frames_skipped;
  const skipPct =
    totalFrames > 0 ? Math.round((telemetry.frames_skipped / totalFrames) * 100) : 0;

  let statusClass = "status-pill";
  let statusText = `WAITING • :${telemetry.port}`;
  if (telemetry.config.shutter_active) {
    statusClass = "status-pill danger";
    statusText = "PRIVACY SHUTTER ACTIVE";
  } else if (direct.active) {
    statusClass = "status-pill live";
    statusText = `DIRECT LIVE • ${direct.provider.toUpperCase()} (${direct.state})`;
  } else if (client) {
    statusClass = "status-pill live";
    const link = client.via_usb_adb ? "USB ADB" : "LAN";
    statusText = `PAIRED • ${client.device_name} (${link})`;
  } else if (!telemetry.streaming_active) {
    statusClass = "status-pill warn";
    statusText = "BRIDGE PAUSED";
  }

  return (
    <header className="topbar">
      <div className="brand-group">
        <div className="brand-mark">
          <Radio size={16} />
        </div>
        <div>
          <div className="brand-title">
            MirrorBridge
            <span className="os-tag">{telemetry.host_os}</span>
          </div>
        </div>
        <span className={statusClass} title={statusText}>
          <span className="pulse-dot" />
          <span className="status-text">{statusText}</span>
        </span>
      </div>

      <div className="telemetry-strip">
        <div className="stat-chip" title="WebSocket round-trip latency to phone">
          <Activity size={12} color="var(--accent-text)" />
          RTT{" "}
          <strong style={{ "--stat-w": "6ch" } as React.CSSProperties}>
            {client ? `${Math.min(telemetry.rtt_ms, 9999)}ms` : "—"}
          </strong>
        </div>
        <div className="stat-chip stat-optional" title="Live sent video frame rate">
          FPS{" "}
          <strong style={{ "--stat-w": "4ch" } as React.CSSProperties}>
            {telemetry.actual_fps.toFixed(1)}
          </strong>
        </div>
        <div className="stat-chip" title="Video & audio throughput">
          NET{" "}
          <strong style={{ "--stat-w": "9ch" } as React.CSSProperties}>
            {formatKbps(telemetry.video_kbps + telemetry.audio_kbps)}
          </strong>
        </div>
        <div className="stat-chip stat-optional" title="Static frames skipped by delta engine">
          SKIP{" "}
          <strong style={{ "--stat-w": "4ch" } as React.CSSProperties}>{skipPct}%</strong>
        </div>
      </div>

      <div className="topbar-actions">
        <button
          className={`btn-sm ${telemetry.pointer_mode_enabled ? "btn-active" : ""}`}
          onClick={onOpenPointer}
          title="Optional Screen Pointer & Highlight Guidance Mode (Ctrl+Shift+G)"
        >
          <Crosshair size={13} />
          <span className="btn-label">
            {telemetry.pointer_mode_enabled ? "Pointer ON" : "Pointer"}
          </span>
        </button>

        <button
          className={`btn-sm ${telemetry.caption_overlay_visible ? "btn-active" : ""}`}
          onClick={onToggleCaptions}
          title="Toggle optional draggable floating AI captions overlay (Ctrl+Shift+C)"
        >
          <Captions size={13} />
          <span className="btn-label">
            {telemetry.caption_overlay_visible ? "Captions ON" : "Captions"}
          </span>
        </button>

        <button
          className={`btn-sm ${telemetry.config.shutter_active ? "btn-danger-solid" : "btn-danger"}`}
          onClick={onToggleShutter}
          title="Instantly blank PC screen on phone (Ctrl+Shift+P)"
        >
          {telemetry.config.shutter_active ? <EyeOff size={13} /> : <Eye size={13} />}
          <span className="btn-label">
            {telemetry.config.shutter_active ? "Shutter ON" : "Shutter"}
          </span>
        </button>

        <button
          className={`btn-sm ${telemetry.streaming_active ? "btn-ok" : "btn-accent"}`}
          onClick={onToggleStreaming}
        >
          {telemetry.streaming_active ? <Pause size={13} /> : <Play size={13} />}
          <span className="btn-label">{telemetry.streaming_active ? "Live" : "Resume"}</span>
        </button>

        <button className="btn-sm" onClick={onOpenMatrix} title="OS Capabilities & Setup Guide">
          <HelpCircle size={13} />
          <span className="btn-label">Guide</span>
        </button>
      </div>
    </header>
  );
};
