import React, { useEffect, useRef } from "react";

const EASE_FACTOR = 0.15;
const SETTLE_PX = 0.5;
const CURSOR_EFFECTS_QUERY =
  "(hover: hover) and (pointer: fine) and (prefers-reduced-motion: no-preference)";

/**
 * Archytas cursor light & [data-glow] card border tracker.
 * Runs a single pointer listener, idles completely when the cursor stops moving,
 * and disables itself under reduced motion or touch-only inputs.
 */
export const ArchytasLight: React.FC = () => {
  const lightRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (typeof window === "undefined") return;
    if (!window.matchMedia(CURSOR_EFFECTS_QUERY).matches) return;

    const el = lightRef.current;
    if (!el) return;

    // 1. Eased ambient page light
    const target = { x: 0, y: 0 };
    const cur = { x: 0, y: 0 };
    let lightRaf = 0;
    let seen = false;

    const stepLight = () => {
      const dx = target.x - cur.x;
      const dy = target.y - cur.y;
      if (Math.abs(dx) < SETTLE_PX && Math.abs(dy) < SETTLE_PX) {
        cur.x = target.x;
        cur.y = target.y;
        lightRaf = 0;
      } else {
        cur.x += dx * EASE_FACTOR;
        cur.y += dy * EASE_FACTOR;
        lightRaf = requestAnimationFrame(stepLight);
      }
      el.style.setProperty("--lx", `${cur.x}px`);
      el.style.setProperty("--ly", `${cur.y}px`);
    };

    // 2. [data-glow] card rim tracker (observes DOM mutations so modals also glow)
    let px = -1e4;
    let py = -1e4;
    let glowRaf = 0;

    const updateGlowCards = () => {
      glowRaf = 0;
      const cards = document.querySelectorAll<HTMLElement>("[data-glow]");
      for (const card of cards) {
        const r = card.getBoundingClientRect();
        const x = px - r.left;
        const y = py - r.top;
        card.style.setProperty("--mx", `${x}px`);
        card.style.setProperty("--my", `${y}px`);
        const inside = x >= 0 && y >= 0 && x <= r.width && y <= r.height;
        if (inside) card.setAttribute("data-glow-active", "");
        else card.removeAttribute("data-glow-active");
      }
    };

    const scheduleGlow = () => {
      if (!glowRaf) glowRaf = requestAnimationFrame(updateGlowCards);
    };

    const onMove = (e: PointerEvent) => {
      if (e.pointerType !== "mouse") return;
      target.x = e.clientX;
      target.y = e.clientY;
      px = e.clientX;
      py = e.clientY;
      if (!seen) {
        seen = true;
        cur.x = target.x;
        cur.y = target.y;
        el.style.opacity = "1";
      }
      if (!lightRaf) lightRaf = requestAnimationFrame(stepLight);
      scheduleGlow();
    };

    const onOut = (e: PointerEvent) => {
      if (e.relatedTarget) return;
      el.style.opacity = "0";
      px = py = -1e4;
      scheduleGlow();
    };

    const onOver = () => {
      if (seen) el.style.opacity = "1";
    };

    window.addEventListener("pointermove", onMove, { passive: true });
    document.addEventListener("pointerout", onOut);
    document.addEventListener("pointerover", onOver);

    return () => {
      cancelAnimationFrame(lightRaf);
      cancelAnimationFrame(glowRaf);
      window.removeEventListener("pointermove", onMove);
      document.removeEventListener("pointerout", onOut);
      document.removeEventListener("pointerover", onOver);
      document
        .querySelectorAll<HTMLElement>("[data-glow-active]")
        .forEach((c) => c.removeAttribute("data-glow-active"));
    };
  }, []);

  return <div ref={lightRef} aria-hidden="true" className="archytas-page-light" />;
};
