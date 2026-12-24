import React, { useEffect, useState } from "react";
import {
  Copy,
  Crosshair,
  Grid,
  Radio,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import { bridgeApi } from "../bridgeApi";
import type { PointerSettings, PointerSnapshot } from "../types";

interface Props {
  onClose: () => void;
  onCopy: (text: string, label: string) => void;
  onToast: (msg: string) => void;
}

export const PointerModeModal: React.FC<Props> = ({
  onClose,
  onCopy,
  onToast,
}) => {
  const [snap, setSnap] = useState<PointerSnapshot | null>(null);
  const [testInput, setTestInput] = useState<string>(
    'Okay, point at H6, click the highlighted button here.',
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
  const patch = async (delta: Partial<PointerSettings>) => {
    try {
      const updated = await bridgeApi.updatePointerSettings({ ...s, ...delta });
      setSnap((prev) => (prev ? { ...prev, settings: updated } : prev));
    } catch (err) {
      onToast(String(err));
    }
  };

  const lastCol = String.fromCharCode(65 + Math.max(0, s.grid_cols - 1));

  return (
    <div className="modal-backdrop" onClick={onClose}>
      <div
        className="modal-card"
        style={{ width: "min(680px, 94vw)" }}
        onClick={(e) => e.stopPropagation()}
      >
        <div className="panel-header">
          <div className="panel-title">
            <Crosshair size={14} color="#22d3ee" />
            Pointer Guidance Mode (Optional)
            <span className="os-tag" style={{ marginLeft: 6 }}>
              Dynamic {s.grid_cols}×{s.grid_rows} Grid (A–{lastCol} / 1–{s.grid_rows})
            </span>
          </div>
          <button className="btn-sm" onClick={onClose}>
            <X size={14} /> Close
          </button>
        </div>

        <div className="panel-body" style={{ display: "flex", flexDirection: "column", gap: 12 }}>
          <div className="device-row" style={{ padding: "12px 14px" }}>
            <div>
              <div style={{ fontWeight: 700, fontSize: 13 }}>
                Screen Highlight Overlay (Click-Through)
              </div>
              <div style={{ fontSize: 11, color: "var(--text-muted)", marginTop: 2 }}>
                Off by default. Draws animated highlights directly over your monitor while clicks pass
                straight through to apps underneath (<code>Ctrl+Shift+G</code>).
              </div>
            </div>
            <button
              className={s.enabled ? "btn-ok" : "btn-accent"}
              style={{ whiteSpace: "nowrap", flexShrink: 0 }}
              onClick={async () => {
                await patch({ enabled: !s.enabled });
                onToast(
                  !s.enabled
                    ? `Pointer Mode enabled (${s.grid_cols}×${s.grid_rows} dynamic grid)`
                    : "Pointer Mode disabled",
                );
              }}
            >
              <Crosshair size={13} />
              {s.enabled ? "Pointer ON" : "Enable Pointer"}
            </button>
          </div>

          {/* Core Toggles */}
          <div style={{ display: "grid", gridTemplateColumns: "1fr 1fr", gap: 8 }}>
            <div className="device-row">
              <div>
                <div style={{ fontWeight: 600, fontSize: 12 }}>
                  <Grid size={12} style={{ display: "inline", marginRight: 5 }} />
                  Grid Precision ({s.grid_cols}×{s.grid_rows})
                </div>
                <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  4-edge outer rulers on AI stream — invisible on PC monitor
                </div>
              </div>
              <div style={{ display: "flex", gap: 4, flexShrink: 0 }}>
                {(["standard", "fine", "ultra"] as const).map((mode) => (
                  <button
                    key={mode}
                    className={`btn-sm ${s.grid_density === mode ? "btn-active" : ""}`}
                    style={{ padding: "4px 7px", fontSize: 10, textTransform: "capitalize" }}
                    onClick={() => patch({ grid_density: mode, send_grid_to_ai: true })}
                  >
                    {mode}
                  </button>
                ))}
              </div>
            </div>

            <div className="device-row">
              <div>
                <div style={{ fontWeight: 600, fontSize: 12 }}>Live AI Rule Banner</div>
                <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  Top strip on AI frame so AI never forgets or refuses to point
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
                  Strips <code>[[H6]]</code> &amp; spoken &ldquo;point at H6&rdquo; from captions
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
                  Prevents AI from seeing its own cyan highlights (no loop)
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
                <div style={{ fontWeight: 600, fontSize: 12 }}>Reference Grid on AI Stream</div>
                <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  Toggle outer coordinate rulers &amp; gridlines on outbound JPEG
                </div>
              </div>
              <button
                className={`btn-sm ${s.send_grid_to_ai ? "btn-active" : ""}`}
                onClick={() => patch({ send_grid_to_ai: !s.send_grid_to_ai })}
              >
                {s.send_grid_to_ai ? "ON" : "OFF"}
              </button>
            </div>

            <div className="device-row">
              <div>
                <div style={{ fontWeight: 600, fontSize: 12 }}>Direct Live Silent Text Mode</div>
                <div style={{ fontSize: 11, color: "var(--text-muted)" }}>
                  Text + visual pointers only in Direct Live (skips AI voice TTS)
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

          {/* Silent Instruction Injection */}
          <div className="audio-channel" style={{ gap: 8 }}>
            <div className="channel-head">
              <div className="channel-title" style={{ color: "#22d3ee" }}>
                <Radio size={13} />
                Prime AI With Dynamic Grid Instructions
              </div>
              <div style={{ display: "flex", gap: 6 }}>
                <button
                  className="btn-sm"
                  onClick={() => onCopy(snap.priming_prompt, "Pointer Priming Prompt")}
                >
                  <Copy size={11} /> Copy Gem Prompt
                </button>
                <button
                  className={`btn-sm ${snap.mic_injecting ? "btn-ok" : "btn-accent"}`}
                  disabled={snap.mic_injecting}
                  onClick={async () => {
                    try {
                      const msg = await bridgeApi.injectPointerInstructions();
                      onToast(msg);
                    } catch (err) {
                      onToast(String(err));
                    }
                  }}
                  title="Synthesizes instructions locally to 16 kHz PCM and streams into the AI mic channel silently (muted on your headset)"
                >
                  <Sparkles size={11} />
                  {snap.mic_injecting ? "Injecting..." : "Inject Silently via Mic"}
                </button>
              </div>
            </div>

            <div
              className="code-line"
              style={{
                fontSize: 11,
                lineHeight: 1.5,
                wordBreak: "normal",
                overflowWrap: "break-word",
              }}
            >
              {snap.priming_prompt}
            </div>

            <div style={{ fontSize: 11, color: "var(--text-muted)", display: "flex", justifyContent: "space-between" }}>
              <span>
                {snap.mic_inject_status ||
                  "Streams silent synthesized voice directly to AI mic channel (you hear nothing on PC headset)."}
              </span>
              <span>Active highlights: {snap.highlights.length}</span>
            </div>
          </div>

          {/* Live Test Directive */}
          <div className="audio-channel" style={{ gap: 8 }}>
            <div className="channel-head">
              <div className="channel-title" style={{ color: "#34d399" }}>
                Test Dynamic Highlight &amp; Caption Filter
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
                placeholder='e.g. Click Save [[C4 "Save"]] or [[B2:D3 "Sidebar"]]'
              />
              <button
                className="btn-sm btn-accent"
                style={{ whiteSpace: "nowrap", flexShrink: 0 }}
                onClick={async () => {
                  if (!s.enabled) {
                    await patch({ enabled: true });
                  }
                  await bridgeApi.testPointerDirective(testInput);
                  onToast("Highlight rendered on screen & coordinates stripped from caption");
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
