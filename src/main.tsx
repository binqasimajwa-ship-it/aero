import React from "react";
import ReactDOM from "react-dom/client";
import { getCurrentWindow } from "@tauri-apps/api/window";
import App from "./App";
import { Launcher } from "./launcher/Launcher";
import { Overlay } from "./overlay/Overlay";
import "./index.css";

type WindowTarget = "main" | "launcher" | "overlay";

/**
 * All Tauri windows (the dashboard `main`, the floating `launcher` and the
 * desktop presence `overlay`) load the same frontend. The window label decides
 * which experience mounts. A browser preview can open the launcher or overlay
 * with `?window=launcher` / `?window=overlay`.
 */
function resolveWindow(): WindowTarget {
  const param = new URLSearchParams(window.location.search).get("window");
  if (param === "launcher") return "launcher";
  if (param === "overlay") return "overlay";
  if ("__TAURI_INTERNALS__" in window) {
    try {
      const label = getCurrentWindow().label;
      if (label === "launcher") return "launcher";
      if (label === "overlay") return "overlay";
    } catch {
      /* fall through to the dashboard */
    }
  }
  return "main";
}

const target = resolveWindow();
document.documentElement.classList.toggle("launcher-window", target === "launcher");
document.documentElement.classList.toggle("overlay-window", target === "overlay");
document.title = target === "launcher" ? "AERO Launcher" : target === "overlay" ? "AERO Overlay" : "AERO";

ReactDOM.createRoot(document.getElementById("root") as HTMLElement).render(
  <React.StrictMode>
    {target === "launcher" ? <Launcher /> : target === "overlay" ? <Overlay /> : <App />}
  </React.StrictMode>,
);
