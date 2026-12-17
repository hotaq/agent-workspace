import { createRoot } from "react-dom/client";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "../styles/tokens.css";
import "../styles/app.css";
import { App } from "./Chats.tsx";
import { overlayTitlebar } from "./titlebar.ts";
import { loadSettings } from "./settings.ts";

if (overlayTitlebar(window)) document.documentElement.dataset.titlebar = "overlay";

void loadSettings(invoke).then((settings) =>
  createRoot(document.getElementById("root")!).render(<App api={{ invoke, listen }} allowClaude={isTauri()} settings={settings} />),
);
