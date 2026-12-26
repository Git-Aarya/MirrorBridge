import React from "react";
import { EyeOff, Monitor, MonitorX, PauseCircle, RefreshCw, Sparkles } from "lucide-react";
import type {
  BridgeConfig,
  MonitorInfo,
  WindowInfo,
  PreviewFrameResponse,
  SettingsPane,
} from "../types";

interface Props {
  config: BridgeConfig;
  monitors: MonitorInfo[];
  windows: WindowInfo[];
  preview: PreviewFrameResponse | null;
  framesSent: number;
  framesSkipped: number;
  streamingActive: boolean;
  onPatchConfig: (patch: Partial<BridgeConfig>) => void;
  onRefreshMonitors: () => void;
  screenPermission: boolean;
  onOpenSettings: (pane: SettingsPane) => void;
  onRestartApp: () => void;
}

export const ScreenPreviewPanel: React.FC<Props> = ({
  config,
  monitors,
  windows,
  preview,
  framesSent,
  framesSkipped,
  streamingActive,
  onPatchConfig,
  onRefreshMonitors,
  screenPermission,
  onOpenSettings,
  onRestartApp,
}) => {
  const fpsFill = `calc(8px + (100% - 16px) * ${Math.min(1, Math.max(0, (config.fps - 1) / 14))})`;
  const qualityFill = `calc(8px + (100% - 16px) * ${Math.min(1, Math.max(0, (config.jpeg_quality - 45) / 47))})`;

  return (
    <section className="panel preview-panel" data-glow="">
      <div className="panel-header">
        <div className="panel-title">
          <Monitor size={14} color="var(--accent-text)" />
          PC Screen Feed (Sent to Mobile / Live AI)
        </div>
        <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
          <button
            className={`btn-sm ${config.delta_skip_enabled ? "btn-active" : ""}`}
            onClick={() =>
              onPatchConfig({ delta_skip_enabled: !config.delta_skip_enabled })
            }
            title="Skip re-encoding static frames to save CPU, bandwidth, and phone battery"
          >
            <Sparkles size={12} />
            Delta Skip: {config.delta_skip_enabled ? "ON" : "OFF"}
          </button>
          <button
            className={`btn-sm ${config.frame_frozen ? "btn-danger" : ""}`}
            onClick={() => onPatchConfig({ frame_frozen: !config.frame_frozen })}
            title="Freeze current screen frame while you check private notes"
          >
            <PauseCircle size={12} />
            {config.frame_frozen ? "Frozen" : "Freeze Frame"}
          </button>
          <button
            className="btn-sm"
            onClick={onRefreshMonitors}
            title="Re-scan connected displays"
          >
            <RefreshCw size={12} />
          </button>
        </div>
      </div>

      <div
        className="panel-body"
        style={{ display: "flex", flexDirection: "column", overflow: "hidden" }}
      >
        <div className="preview-stage">
          {preview ? (
            <img src={preview.data_url} alt="Live PC Monitor Feed" />
          ) : (
            <div style={{ color: "var(--text-muted)", textAlign: "center", padding: 20 }}>
              <Monitor size={28} style={{ opacity: 0.45, marginBottom: 8 }} />
              <div>
                {streamingActive
                  ? "Capturing primary display..."
                  : "Capture paused — click Resume to begin streaming"}
              </div>
            </div>
          )}

          {preview && !config.shutter_active && (
            <div className="preview-badge-tl">
              {preview.width}×{preview.height} • Sent {framesSent.toLocaleString()} • Skipped{" "}
              {framesSkipped.toLocaleString()}
              {config.frame_frozen ? " • FROZEN" : ""}
            </div>
          )}

          {!screenPermission && !config.shutter_active && (
            <div className="preview-overlay">
              <MonitorX size={32} color="var(--warn)" />
              <div style={{ fontWeight: 700, fontSize: 15 }}>Allow screen recording</div>
              <div style={{ color: "var(--text-secondary)", maxWidth: 400, fontSize: 12 }}>
                macOS is hiding your other apps from MirrorBridge. Turn on MirrorBridge under
                Screen &amp; System Audio Recording, then restart it. If it is already on, remove it
                from that list with the minus button and add it again.
              </div>
              <div style={{ display: "flex", gap: 8 }}>
                <button className="btn-accent" onClick={() => onOpenSettings("screen")}>
                  Open Settings
                </button>
                <button onClick={onRestartApp}>Restart MirrorBridge</button>
              </div>
            </div>
          )}

          {config.shutter_active && (
            <div className="preview-overlay">
              <EyeOff size={32} color="var(--error)" />
              <div style={{ fontWeight: 700, fontSize: 15 }}>Privacy Shutter Engaged</div>
              <div style={{ color: "var(--text-secondary)", maxWidth: 360, fontSize: 12 }}>
                Screen capture is suspended and your phone displays a solid privacy shield so
                Gemini / ChatGPT cannot see your desktop.
              </div>
              <button
                className="btn-accent"
                onClick={() => onPatchConfig({ shutter_active: false })}
              >
                Disengage Shutter
              </button>
            </div>
          )}
        </div>

        <div className="controls-bar">
          <div className="field">
          <label>Capture Source</label>
          <div style={{ display: "flex", gap: 6, alignItems: "center" }}>
            <select
              className="select-input"
              style={{ flex: 1 }}
              aria-label="Capture source"
              value={
                config.capture_mode === "window" && config.window_id !== null
                  ? `window:${config.window_id}`
                  : `display:${config.monitor_id ?? ""}`
              }
              onChange={(event) => {
                const value = event.target.value;
                if (value.startsWith("window:")) {
                  onPatchConfig({
                    capture_mode: "window",
                    window_id: Number(value.slice("window:".length)),
                  });
                } else {
                  const raw = value.slice("display:".length);
                  onPatchConfig({
                    capture_mode: "display",
                    monitor_id: raw === "" ? null : Number(raw),
                  });
                }
              }}
            >
              <optgroup label="Displays">
                <option value="display:">Primary Display (Auto)</option>
                {config.monitor_id !== null &&
                !monitors.some((monitor) => monitor.id === config.monitor_id) && (
                  <option value={`display:${config.monitor_id}`} disabled>
                    Selected display unavailable
                  </option>
                )}
              {monitors.map((monitor, index) => (
                  <option key={monitor.id} value={`display:${monitor.id}`}>
                    {monitor.is_primary ? "★ " : ""}Display {index + 1}: {monitor.name} ({monitor.width}x{monitor.height})
                  </option>
                ))}
              </optgroup>
              <optgroup label="Windows">
                {config.capture_mode === "window" &&
                config.window_id !== null &&
                !windows.some((window) => window.id === config.window_id) && (
                  <option value={`window:${config.window_id}`} disabled>
                    Selected window unavailable
                  </option>
                )}
              {windows.length === 0 ? (
                  <option value="window:" disabled>
                    No windows available
                  </option>
                ) : (
                  windows.map((window) => (
                    <option key={window.id} value={`window:${window.id}`}>
                      {window.app_name ? `${window.app_name}: ` : ""}
                      {window.title || "Untitled window"} ({window.width}x{window.height})
                    </option>
                  ))
                )}
              </optgroup>
            </select>
            <button
              type="button"
              className="btn-sm"
              aria-label="Refresh capture sources"
              title="Refresh capture sources"
              onClick={onRefreshMonitors}
            >
              <RefreshCw size={14} />
            </button>
          </div>
          {config.capture_mode === "window" && (
            <span className="hint">
              Only the selected window is captured. If it closes or is minimized, capture pauses instead of switching to a full display.
            </span>
          )}
        </div>

          <div className="field">
            <label>Resolution Preset</label>
            <select
              value={config.max_width}
              onChange={(e) => onPatchConfig({ max_width: Number(e.target.value) })}
            >
              <option value={854}>480p Ultra-Light (854w)</option>
              <option value={1280}>720p Crisp Text (1280w)</option>
              <option value={1600}>900p Code Sharp (1600w)</option>
              <option value={1920}>1080p Studio (1920w)</option>
            </select>
          </div>

          <div className="field">
            <label>
              Target FPS <span className="val">{config.fps} fps</span>
            </label>
            <input
              type="range"
              min={1}
              max={15}
              step={1}
              value={config.fps}
              style={{ "--fill": fpsFill } as React.CSSProperties}
              onChange={(e) => onPatchConfig({ fps: Number(e.target.value) })}
            />
          </div>

          <div className="field">
            <label>
              JPEG Sharpness <span className="val">{config.jpeg_quality}%</span>
            </label>
            <input
              type="range"
              min={45}
              max={92}
              step={1}
              value={config.jpeg_quality}
              style={{ "--fill": qualityFill } as React.CSSProperties}
              onChange={(e) => onPatchConfig({ jpeg_quality: Number(e.target.value) })}
            />
          </div>
        </div>
      </div>
    </section>
  );
};
