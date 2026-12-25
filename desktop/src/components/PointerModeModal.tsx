import React, { useEffect, useState } from "react";
import {
  Copy,
  Crosshair,
  Grid,
  Radio,
  Sparkles,
  Trash2,
  Volume2,
  VolumeX,
  X,
} from "lucide-react";
import { bridgeApi } from "../bridgeApi";
import type { AudioDeviceInfo, PointerSettings, PointerSnapshot } from "../types";

interface Props {
  outputDevices: AudioDeviceInfo[];
  onClose: () => void;
  onStateChanged: () => void;
  onCopy: (text: string, label: string) => void;
  onToast: (msg: string) => void;
}

export const PointerModeModal: React.FC<Props> = ({
  outputDevices,
  onClose,
  onStateChanged,
  onCopy,
  onToast,
}) => {
  const [snap, setSnap] = useState<PointerSnapshot | null>(null);
  const [testInput, setTestInput] = useState<string>(
    'Okay, point at 48, 38, click this highlighted spot.',
  );

  useEffect(() => {
    const poll = () => {
      bridgeApi.getPointerSnapshot().then(setSnap).catch(() => {});
    };
    poll();
    const id = window.setInterval(poll, 350);
    return () => window.clearInterval(id);
  }, []);

  if (!snap) return null;

  const s = snap.settings;
  const isPrecision = s.coord_mode !== "grid";
  const lastCol = String.fromCharCode(65 + Math.max(0, s.grid_cols - 1));

  const patch = async (delta: Partial<PointerSettings>) => {
    try {
      const updated = await bridgeApi.updatePointerSettings({ ...s, ...delta });
      setSnap((prev) => (prev ? { ...prev, settings: updated } : prev));
      onStateChanged();
    } catch (err) {
      onToast(String(err));
    }
  };

  const injectButtonLabel = (() => {
    if (snap.mic_injecting) return "Injecting...";
    switch (snap.active_injection_route) {
      case "direct-live":
        return "Inject Silently (Direct Live)";
      case "lsposed-mic":
        return "Inject Silently (LSPosed Mic)";
      case "pc-speaker":
        return "Speak via Selected Speaker";
      default:
        return "Inject Instructions";
    }
  })();

  const routeBadge = (() => {
    switch (snap.active_injection_route) {
      case "direct-live":
        return { text: "DIRECT LIVE • SILENT NATIVE", color: "#34c759" };
      case "lsposed-mic":
        return { text: "LSPOSED • SILENT MIC HOOK", color: "#34c759" };
      case "pc-speaker":
        return { text: "PC SPEAKER → PHONE MIC", color: "#5b8cff" };
      default:
        return { text: "UNROOTED PHONE • PICK SPEAKER OR GEM", color: "#f59e0b" };
    }
  })();

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        data-glow=""
        style={{ width: "min(700px, 95vw)" }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="panel-header">
          <div className="panel-title">
            <Crosshair size={14} color="var(--accent-text)" />
            Pointer Guidance Mode (Optional)
            <span className="os-tag" style={{ marginLeft: 6 }}>
              {isPrecision
                ? "0–100 Precision Ruler (10,000 spots)"
                : `Alpha Grid ${s.grid_cols}×${s.grid_rows} (A–${lastCol} / 1–${s.grid_rows})`}
            </span>
          </div>
          <button className="btn-sm" onClick={onClose}>
            <X size={14} /> Close
          </button>
        </div>

        <div className="panel-body" style={{ display: "flex", flexDirection: "column", gap: 10 }}>
          {/* Master Enable + Auto-Mute */}
          <div className="device-row" style={{ padding: "11px 14px" }}>
            <div>
              <div style={{ fontWeight: 700, fontSize: 13 }}>
                Screen Highlight Overlay (Click-Through)
              </div>
              <div style={{ fontSize: 11, color: "var(--text-muted)", marginTop: 2 }}>
                Off by default. Draws pinpoint highlights over your monitor while clicks pass straight
                through (<code>Ctrl+Shift+G</code>).
              </div>
            </div>
            <button
              className={s.enabled ? "btn-ok" : "btn-accent"}
              style={{ whiteSpace: "nowrap", flexShrink: 0 }}
              onClick={async () => {
                const next = !s.enabled;
                await patch({ enabled: next });
                onToast(
                  next
                    ? isPrecision
                      ? "Pointer Mode enabled (0–100 Precision Ruler)"
                      : `Pointer Mode enabled (${s.grid_cols}×${s.grid_rows} Alpha Grid)`
                    : "Pointer Mode disabled — audio restored",
                );
              }}
            >
              <Crosshair size={13} />
              {s.enabled ? "Pointer ON" : "Enable Pointer"}
            </button>
          </div>

          {/* Coordinate System & Mute Controls */}
          <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
            <div className="device-row">
              <div>
                <div style={{ fontWeight: 600, fontSize: 12 }}>
                  <Grid size={12} style={{ display: "inline", marginRight: 5 }} />
                  Targeting Mode
                </div>
                <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  {isPrecision
                    ? "0–100 outer rulers + dotted guides (points anywhere, 99% clear)"
                    : `Alpha ${s.grid_cols}×${s.grid_rows} grid + between-cell support`}
                </div>
              </div>
              <div style={{ display: "flex", gap: 4, flexShrink: 0 }}>
                <button
                  className={`btn-sm ${isPrecision ? "btn-active" : ""}`}
                  style={{ padding: "4px 7px", fontSize: 10 }}
                  onClick={() => patch({ coord_mode: "precision", send_grid_to_ai: true })}
                >
                  0–100
                </button>
                <button
                  className={`btn-sm ${!isPrecision ? "btn-active" : ""}`}
                  style={{ padding: "4px 7px", fontSize: 10 }}
                  onClick={() => patch({ coord_mode: "grid", send_grid_to_ai: true })}
                >
                  Grid
                </button>
              </div>
            </div>

            <div className="device-row">
              <div>
                <div style={{ fontWeight: 600, fontSize: 12 }}>
                  {s.mute_ai_voice ? (
                    <VolumeX size={12} color="var(--accent-text)" style={{ display: "inline", marginRight: 5 }} />
                  ) : (
                    <Volume2 size={12} style={{ display: "inline", marginRight: 5 }} />
                  )}
                  Mute AI Voice (BT &amp; Headset)
                </div>
                <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  Mutes Windows BT Sink + Headset Return while Pointer Mode is ON
                </div>
              </div>
              <button
                className={`btn-sm ${s.mute_ai_voice ? "btn-active" : ""}`}
                style={{ whiteSpace: "nowrap", flexShrink: 0 }}
                onClick={() => patch({ mute_ai_voice: !s.mute_ai_voice })}
              >
                {s.mute_ai_voice ? "MUTED" : "AUDIO ON"}
              </button>
            </div>

            {!isPrecision && (
              <div className="device-row" style={{ gridColumn: "1 / -1" }}>
                <div>
                  <div style={{ fontWeight: 600, fontSize: 12 }}>
                    Alpha Grid Density ({s.grid_cols}×{s.grid_rows})
                  </div>
                  <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                    Supports exact cells (<code>H6</code>), fractional (<code>H6.5</code>), and &ldquo;between H6 and I6&rdquo;
                  </div>
                </div>
                <div style={{ display: "flex", gap: 4, flexShrink: 0 }}>
                  {(["standard", "fine", "ultra"] as const).map((mode) => (
                    <button
                      key={mode}
                      className={`btn-sm ${s.grid_density === mode ? "btn-active" : ""}`}
                      style={{ padding: "4px 8px", fontSize: 10, textTransform: "capitalize" }}
                      onClick={() => patch({ grid_density: mode, send_grid_to_ai: true })}
                    >
                      {mode}
                    </button>
                  ))}
                </div>
              </div>
            )}

            <div className="device-row">
              <div>
                <div style={{ fontWeight: 600, fontSize: 12 }}>Live AI Rule Banner</div>
                <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  Top strip above ruler so AI never forgets or refuses to point
                </div>
              </div>
              <button
                className={`btn-sm ${s.show_ai_banner ? "btn-active" : ""}`}
                onClick={() => patch({ show_ai_banner: !s.show_ai_banner })}
              >
                {s.show_ai_banner ? "ON" : "OFF"}
              </button>
            </div>

            <div className="device-row">
              <div>
                <div style={{ fontWeight: 600, fontSize: 12 }}>Filter Coordinates in Captions</div>
                <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  Strips <code>[[45,32]]</code>, &ldquo;at X 45 Y 32&rdquo; &amp; &ldquo;point at H3&rdquo;
                </div>
              </div>
              <button
                className={`btn-sm ${s.filter_captions ? "btn-active" : ""}`}
                onClick={() => patch({ filter_captions: !s.filter_captions })}
              >
                {s.filter_captions ? "ON" : "OFF"}
              </button>
            </div>

            <div className="device-row">
              <div>
                <div style={{ fontWeight: 600, fontSize: 12 }}>Hide Overlay from Capture</div>
                <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  Prevents AI from seeing its own cobalt highlights (no loop)
                </div>
              </div>
              <button
                className={`btn-sm ${s.hide_from_capture ? "btn-active" : ""}`}
                onClick={() => patch({ hide_from_capture: !s.hide_from_capture })}
              >
                {s.hide_from_capture ? "ON" : "OFF"}
              </button>
            </div>

            <div className="device-row">
              <div>
                <div style={{ fontWeight: 600, fontSize: 12 }}>Direct Live Silent Text Mode</div>
                <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  Text + native tool pointers only in Direct Live (no TTS)
                </div>
              </div>
              <button
                className={`btn-sm ${s.direct_silent_text_only ? "btn-active" : ""}`}
                onClick={() =>
                  patch({ direct_silent_text_only: !s.direct_silent_text_only })
                }
              >
                {s.direct_silent_text_only ? "SILENT" : "VOICE"}
              </button>
            </div>
          </div>

          {/* Honest Instruction Priming & Speaker Selector */}
          <div className="audio-channel" style={{ gap: 8 }}>
            <div className="channel-head" style={{ flexWrap: "wrap", gap: 6 }}>
              <div className="channel-title" style={{ color: "var(--accent-text)" }}>
                <Radio size={13} />
                Prime AI Instructions
                <span
                  style={{
                    fontSize: 9,
                    fontWeight: 700,
                    padding: "2px 6px",
                    borderRadius: 999,
                    border: `1px solid ${routeBadge.color}55`,
                    color: routeBadge.color,
                    background: `${routeBadge.color}18`,
                  }}
                >
                  {routeBadge.text}
                </span>
              </div>
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  className="btn-sm"
                  onClick={() => onCopy(snap.priming_prompt, "Pointer Gem Prompt")}
                  title="Best 100% silent method for unrooted phones: paste once into a Gemini Gem or chat before tapping Live"
                >
                  <Copy size={11} /> Copy Gem Prompt
                </button>
                <button
                  className={`btn-sm ${snap.mic_injecting ? "btn-ok" : "btn-accent"}`}
                  disabled={snap.mic_injecting}
                  style={{ whiteSpace: "nowrap" }}
                  onClick={async () => {
                    try {
                      const msg = await bridgeApi.injectPointerInstructions();
                      onToast(msg);
                    } catch (err) {
                      onToast(String(err));
                    }
                  }}
                >
                  <Sparkles size={11} />
                  {injectButtonLabel}
                </button>
              </div>
            </div>

            {/* Speaker selector for unrooted phone acoustic mic priming */}
            <div style={{ display: "flex", alignItems: "center", gap: 8 }}>
              <label
                style={{
                  fontSize: 11,
                  color: "var(--text-secondary)",
                  whiteSpace: "nowrap",
                  fontWeight: 600,
                }}
              >
                Injection Speaker (Unrooted Phone):
              </label>
              <select
                value={s.inject_output_device ?? ""}
                onChange={(e) =>
                  patch({
                    inject_output_device: e.target.value ? e.target.value : null,
                  })
                }
                style={{ flex: 1, fontSize: 11, padding: "5px 8px" }}
              >
                <option value="">
                  None — Silent Software Only (Direct Live / Rooted LSPosed / Copy Gem Prompt)
                </option>
                {outputDevices.map((dev) => (
                  <option key={dev.name} value={dev.name}>
                    {dev.name} {dev.is_default ? "(Default)" : ""}
                  </option>
                ))}
              </select>
            </div>

            <div
              className="code-line"
              style={{
                fontSize: 11,
                lineHeight: 1.48,
                wordBreak: "normal",
                overflowWrap: "break-word",
              }}
            >
              {snap.priming_prompt}
            </div>

            <div
              style={{
                fontSize: 11,
                color:
                  snap.active_injection_route === "unrooted-blocked"
                    ? "var(--warn)"
                    : "var(--text-muted)",
                display: "flex",
                justifyContent: "space-between",
                gap: 10,
              }}
            >
              <span>{snap.mic_inject_status || snap.active_injection_note}</span>
              <span style={{ whiteSpace: "nowrap", color: "var(--text-muted)" }}>
                Active highlights: {snap.highlights.length}
              </span>
            </div>
          </div>

          {/* Live Test Directive */}
          <div className="audio-channel" style={{ gap: 8 }}>
            <div className="channel-head">
              <div className="channel-title" style={{ color: "var(--success)" }}>
                Test Pinpoint Highlight &amp; Caption Filter
              </div>
              <button
                className="btn-sm"
                onClick={() => bridgeApi.clearPointerHighlights()}
              >
                <Trash2 size={11} /> Clear Screen
              </button>
            </div>
            <div style={{ display: "flex", gap: 6 }}>
              <input
                type="text"
                value={testInput}
                onChange={(e) => setTestInput(e.target.value)}
                placeholder='e.g. Click Save [[48, 38 "Save"]] or Okay, point at 48, 38.'
              />
              <button
                className="btn-sm btn-accent"
                style={{ whiteSpace: "nowrap", flexShrink: 0 }}
                onClick={async () => {
                  if (!s.enabled) {
                    await patch({ enabled: true });
                  }
                  await bridgeApi.testPointerDirective(testInput);
                  onToast("Pinpoint highlight rendered & coordinates stripped from caption");
                }}
              >
                Test Highlight
              </button>
            </div>
          </div>
        </div>
      </div>
    </div>
  );
};
