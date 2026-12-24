import React, { useEffect, useState } from "react";
import { bridgeApi } from "../bridgeApi";
import type { PointerHighlight } from "../types";

export const PointerOverlayView: React.FC = () => {
  const [highlights, setHighlights] = useState<PointerHighlight[]>([]);
  const [nowMs, setNowMs] = useState<number>(() => Date.now());

  useEffect(() => {
    document.documentElement.classList.add("overlay-mode", "pointer-mode");
    document.body.classList.add("overlay-mode", "pointer-mode");
    const poll = () => {
      bridgeApi
        .getPointerSnapshot()
        .then((snap) => {
          setHighlights(snap.highlights);
          setNowMs(Date.now());
        })
        .catch(() => {});
    };
    poll();
    const id = window.setInterval(poll, 120);
    return () => {
      window.clearInterval(id);
      document.documentElement.classList.remove("overlay-mode", "pointer-mode");
      document.body.classList.remove("overlay-mode", "pointer-mode");
    };
  }, []);

  return (
    <div className="pointer-canvas">
      {highlights.map((h) => {
        const remaining = h.expires_at_ms - nowMs;
        const fading = remaining < 1100;
        const labelBelow = h.y < 0.13;
        const isRing = h.style === "ring";

        return (
          <div
            key={h.id}
            className={`pointer-target ${isRing ? "style-ring" : "style-box"} ${fading ? "fading" : ""}`}
            style={{
              left: `${(h.x * 100).toFixed(3)}%`,
              top: `${(h.y * 100).toFixed(3)}%`,
              width: `${(h.width * 100).toFixed(3)}%`,
              height: `${(h.height * 100).toFixed(3)}%`,
            }}
          >
            {isRing ? (
              <div className="pointer-ring-core">
                <span className="pointer-ring-pulse" />
                <span className="pointer-ring-dot" />
              </div>
            ) : (
              <>
                <span className="pointer-corner tl" />
                <span className="pointer-corner tr" />
                <span className="pointer-corner bl" />
                <span className="pointer-corner br" />
              </>
            )}

            {h.label && (
              <div className={`pointer-callout ${labelBelow ? "below" : "above"}`}>
                <span className="pointer-callout-dot" />
                <span>{h.label}</span>
              </div>
            )}
          </div>
        );
      })}
    </div>
  );
};
