import { createRoot } from "react-dom/client";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import "./tokens.css";
import "./app.css";
import { App } from "./Chats.tsx";

createRoot(document.getElementById("root")!).render(<App api={{ invoke, listen }} />);
