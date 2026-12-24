import React, { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  GripHorizontal,
  KeyRound,
  Lock,
  Sparkles,
  Trash2,
  Unlock,
  X,
} from "lucide-react";
import { bridgeApi, isTauriRuntime } from "../bridgeApi";
import type { CaptionOverlaySettings, CaptionSnapshot } from "../types";

const FONT_PX: Record<string, number> = {
  sm: 13,
  md: 16,
  lg: 20,
};

export const CaptionOverlayView: React.FC = () => {
  const [snap, setSnap] = useState<CaptionSnapshot | null>(null);
  const [keyOpen, setKeyOpen] = useState(false);
  const [apiKeyDraft, setApiKeyDraft] = useState("");
  const scrollRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    document.documentElement.classList.add("overlay-mode");
    document.body.classList.add("overlay-mode");
    const poll = () => {
      bridgeApi.getCaptionSnapshot().then(setSnap).catch(() => {});
    };
    poll();
    const id = window.setInterval(poll, 160);
    return () => {
      window.clearInterval(id);
      document.documentElement.classList.remove("overlay-mode");
      document.body.classList.remove("overlay-mode");
    };
  }, []);

  useEffect(() => {
    if (scrollRef.current) {
      scrollRef.current.scrollTop = scrollRef.current.scrollHeight;
    }
  }, [snap?.entries.length, snap?.entries[snap.entries.length - 1]?.text]);

  const settings: CaptionOverlaySettings = snap?.settings ?? {
    visible: true,
    font_size: "md",
    opacity: 0.9,
    stt_mode: "local_windows",
    locked: false,
    show_waveform: true,
  };

  const patchSettings = async (patch: Partial<CaptionOverlaySettings>) => {
    const next = { ...settings, ...patch };
    const updated = await bridgeApi.updateCaptionSettings(next);
    setSnap((prev) => (prev ? { ...prev, settings: updated } : prev));
  };

  const startDrag = (e: React.MouseEvent) => {
    if (settings.locked) return;
    const target = e.target as HTMLElement;
    if (target.closest("button, select, input")) return;
    if (isTauriRuntime()) {
      getCurrentWindow().startDragging().catch(() => {});
    }
  };

  const cycleFontSize = () => {
    const order = ["sm", "md", "lg"];
    const idx = order.indexOf(settings.font_size);
    patchSettings({ font_size: order[(idx + 1) % order.length] });
  };

  const cycleOpacity = () => {
    const levels = [0.7, 0.88, 0.98];
    const next = levels.find((l) => l > settings.opacity + 0.03) ?? levels[0];
    patchSettings({ opacity: next });
  };

  const recentEntries = snap?.entries.slice(-3) ?? [];
  const level = Math.min(1, Math.pow(snap?.loopback_rms ?? 0, 0.55));
  const aiSpeaking = Boolean(snap?.ai_speaking);

  return (
    <div
      className={`caption-shell ${aiSpeaking ? "speaking" : ""} ${settings.locked ? "locked" : ""}`}
      style={{
        background: `rgba(10, 15, 24, ${settings.opacity})`,
      }}
      onMouseDown={startDrag}
    >
      <div className="caption-header" data-tauri-drag-region>
        <div className="caption-drag-hint" data-tauri-drag-region>
          <GripHorizontal size={13} color={settings.locked ? "#62738c" : "#22d3ee"} />
          <Sparkles size={11} color={aiSpeaking ? "#22d3ee" : "#62738c"} />
          <span>{aiSpeaking ? "Live AI Speaking" : "MirrorBridge Captions"}</span>
          <div className="caption-wave" aria-hidden="true">
            {[0.45, 0.85, 1.0, 0.72, 0.5].map((mult, idx) => (
              <span
                key={idx}
                style={{
                  height: `${Math.max(4, Math.round(4 + level * 14 * mult))}px`,
                  background: aiSpeaking ? "#22d3ee" : "#334155",
                }}
              />
            ))}
          </div>
        </div>

        <div className="caption-controls">
          <select
            className="caption-select"
            value={settings.stt_mode}
            title="Caption source mode"
            onChange={(e) => {
              const mode = e.target.value;
              patchSettings({ stt_mode: mode });
              if (mode === "gemini_stt" && !snap?.has_stt_api_key) {
                setKeyOpen(true);
              }
            }}
          >
            <option value="local_windows">Win Offline STT</option>
            <option value="gemini_stt">Gemini STT</option>
            <option value="relay_only">Direct / Phone Relay</option>
          </select>

          {settings.stt_mode === "gemini_stt" && (
            <button
              className={`caption-icon-btn ${snap?.has_stt_api_key ? "active" : ""}`}
              title="Set RAM-only Gemini API key for high-accuracy live captions"
              onClick={() => setKeyOpen(!keyOpen)}
            >
              <KeyRound size={11} />
            </button>
          )}

          <button
            className="caption-icon-btn"
            title="Cycle caption text size (S / M / L)"
            onClick={cycleFontSize}
          >
            {settings.font_size.toUpperCase()}
          </button>

          <button
            className="caption-icon-btn"
            title="Cycle background opacity"
            onClick={cycleOpacity}
          >
            {Math.round(settings.opacity * 100)}%
          </button>

          <button
            className={`caption-icon-btn ${settings.locked ? "active" : ""}`}
            title={settings.locked ? "Unlock overlay position" : "Lock overlay position"}
            onClick={() => patchSettings({ locked: !settings.locked })}
          >
            {settings.locked ? <Lock size={11} /> : <Unlock size={11} />}
          </button>

          <button
            className="caption-icon-btn"
            title="Clear captions"
            onClick={() => bridgeApi.clearCaptions()}
          >
            <Trash2 size={11} />
          </button>

          <button
            className="caption-icon-btn close"
            title="Hide floating captions overlay"
            onClick={() => bridgeApi.setCaptionOverlayVisible(false)}
          >
            <X size={12} />
          </button>
        </div>
      </div>

      {keyOpen && (
        <div className="caption-key-bar">
          <input
            type="password"
            placeholder="Paste Gemini API key (RAM-only) for ultra-accurate STT..."
            value={apiKeyDraft}
            onChange={(e) => setApiKeyDraft(e.target.value)}
            onKeyDown={async (e) => {
              if (e.key === "Enter") {
                await bridgeApi.setCaptionSttApiKey(apiKeyDraft);
                setApiKeyDraft("");
                setKeyOpen(false);
              }
            }}
          />
          <button
            className="btn-sm btn-accent"
            onClick={async () => {
              await bridgeApi.setCaptionSttApiKey(apiKeyDraft);
              setApiKeyDraft("");
              setKeyOpen(false);
            }}
          >
            Save
          </button>
        </div>
      )}

      <div
        ref={scrollRef}
        className="caption-body"
        style={{ fontSize: `${FONT_PX[settings.font_size] ?? 16}px` }}
      >
        {recentEntries.length > 0 ? (
          recentEntries.map((entry, idx) => {
            const isLatest = idx === recentEntries.length - 1;
            return (
              <div
                key={entry.id}
                className={`caption-line ${isLatest ? "latest" : "older"} speaker-${entry.speaker}`}
              >
                <span className="caption-speaker">
                  {entry.speaker === "user" ? "YOU" : "AI"}
                </span>
                <span>{entry.text}</span>
              </div>
            );
          })
        ) : (
          <div className="caption-placeholder">
            {snap?.stt_status || "Listening for Live AI speech..."} — drag this popup anywhere on your PC screen.
          </div>
        )}
      </div>
    </div>
  );
};
