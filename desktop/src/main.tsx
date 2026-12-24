import React from "react";
import ReactDOM from "react-dom/client";
import App from "./App";
import { CaptionOverlayView } from "./components/CaptionOverlayView";
import { PointerOverlayView } from "./components/PointerOverlayView";
import "./index.css";

const params = new URLSearchParams(window.location.search);
const hash = window.location.hash;
const view =
  hash === "#pointer" || params.get("view") === "pointer"
    ? "pointer"
    : hash === "#overlay" || params.get("view") === "overlay"
      ? "overlay"
      : "main";

ReactDOM.createRoot(document.getElementById("root")!).render(
  <React.StrictMode>
    {view === "pointer" ? (
      <PointerOverlayView />
    ) : view === "overlay" ? (
      <CaptionOverlayView />
    ) : (
      <App />
    )}
  </React.StrictMode>,
);
