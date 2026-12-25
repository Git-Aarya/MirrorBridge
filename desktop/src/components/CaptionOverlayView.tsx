import React, { useEffect, useRef, useState } from "react";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { Trash2, X } from "lucide-react";
import { bridgeApi, isTauriRuntime } from "../bridgeApi";
import type { CaptionOverlaySettings, CaptionSnapshot } from "../types";

const FONT_PX: Record<string, number> = {
  sm: 14,
  md: 17,
  lg: 21,
};

export const CaptionOverlayView: React.FC = () => {
  const [snap, setSnap] = useState<CaptionSnapshot | null>(null);
  const scrollRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    document.documentElement.classList.add("overlay-mode");
    document.body.classList.add("overlay-mode");
    const poll = () => {
      bridgeApi.getCaptionSnapshot().then(setSnap).catch(() => {});
    };
    poll();
    const id = window.setInterval(poll, 120);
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
    opacity: 0.78,
    locked: false,
  };

  const patchSettings = async (patch: Partial<CaptionOverlaySettings>) => {
    const next = { ...settings, ...patch };
    const updated = await bridgeApi.updateCaptionSettings(next);
    setSnap((prev) => (prev ? { ...prev, settings: updated } : prev));
  };

  const startDrag = (e: React.MouseEvent) => {
    if (settings.locked) return;
    const target = e.target as HTMLElement;
    if (target.closest("button")) return;
    if (isTauriRuntime()) {
      getCurrentWindow().startDragging().catch(() => {});
    }
  };

  const cycleFontSize = () => {
    const order = ["sm", "md", "lg"];
    const idx = order.indexOf(settings.font_size);
    patchSettings({ font_size: order[(idx + 1) % order.length] });
  };

  const recentEntries = snap?.entries.slice(-2) ?? [];
  const hasText = recentEntries.length > 0;

  return (
    <div
      className={`caption-minimal ${hasText ? "has-text" : "empty"}`}
      style={{
        background: hasText
          ? `rgba(15, 16, 19, ${settings.opacity})`
          : "rgba(15, 16, 19, 0.34)",
      }}
      onMouseDown={startDrag}
      data-tauri-drag-region
    >
      {/* Hover-only whisper controls — invisible until mouse enters */}
      <div className="caption-hover-actions">
        <button
          className="caption-mini-btn"
          title="Cycle text size (S / M / L)"
          onClick={cycleFontSize}
        >
          A
        </button>
        {hasText && (
          <button
            className="caption-mini-btn"
            title="Clear text"
            onClick={() => bridgeApi.clearCaptions()}
          >
            <Trash2 size={10} />
          </button>
        )}
        <button
          className="caption-mini-btn close"
          title="Hide overlay"
          onClick={() => bridgeApi.setCaptionOverlayVisible(false)}
        >
          <X size={11} />
        </button>
      </div>

      <div
        ref={scrollRef}
        className="caption-minimal-body"
        style={{ fontSize: `${FONT_PX[settings.font_size] ?? 17}px` }}
        data-tauri-drag-region
      >
        {hasText ? (
          recentEntries.map((entry, idx) => {
            const isLatest = idx === recentEntries.length - 1;
            return (
              <div
                key={entry.id}
                className={`caption-minimal-line ${isLatest ? "latest" : "older"}`}
                data-tauri-drag-region
              >
                {entry.text}
              </div>
            );
          })
        ) : (
          <div className="caption-minimal-idle" data-tauri-drag-region>
            •••
          </div>
        )}
      </div>
    </div>
  );
};
