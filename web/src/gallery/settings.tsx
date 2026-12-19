// Dev-only page: every S27 PR 2 state of Settings › MCP servers on the real tokens.css + app.css. Sample data only
// (made-up servers). `npx vite` → /settings.html#list; states: empty, list, failed, add, error, url, edit, replace,
// declined, gone. The build only has index.html, so this never ships.
import { createRoot } from "react-dom/client";
import "../styles/tokens.css";
import "../styles/app.css";
import { T } from "../copy/strings.ts";
import { S } from "../copy/settings.ts";
import { Mark } from "../ui/Brand.tsx";
import { type McpServer, McpServers, ServerForm } from "../features/settings/McpLook.tsx";

const no = () => {};
const NOTES: McpServer = { name: "demo-notes", status: "running" };
const WEATHER: McpServer = { name: "demo-weather", status: "off" };
const CALENDAR: McpServer = { name: "demo-calendar", status: "on" };
const FILES: McpServer = { name: "demo-files", status: "failed", why: "start" };
const state = location.hash.slice(1) || "list";
const Close = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;

const calls = { onName: no, onKind: no, onTarget: no, onArgs: no, onVar: no, onAddVar: no, onRemoveVar: no, onCancel: no, onSubmit: no };
const add = (err: boolean, url = false) => (
  <ServerForm {...calls} mode="add" name={err ? "demo notes" : "demo-notes"} kind={url ? "url" : "program"} canSubmit={!err}
    target={url ? "https://mcp.example.com/demo" : err ? "/usr/local/bin/demo-note" : "/usr/local/bin/demo-notes"} args="--stdio"
    vars={[{ name: url ? "Authorization" : "DEMO_API_KEY", value: "sample-value" }]}
    errors={err ? { name: "name_invalid", target: "program_missing" } : undefined} />
);
const edit = (replacing: boolean, declined = false) => (
  <ServerForm {...calls} mode="edit" name="demo-notes" kind="program" target={replacing ? "/usr/local/bin/demo-notes" : ""} args={replacing ? "--stdio" : ""}
    vars={[]} saved={{ target: !replacing, vars: ["DEMO_API_KEY"] }} canSubmit={replacing} onReplace={no} onRemove={no}
    errors={declined ? { form: "declined" } : undefined} />
);

function Body() {
  const list = { onToggle: no, onEdit: no, onRemove: no, onUndo: no, onAdd: no };
  switch (state) {
    case "empty": return <McpServers {...list} servers={[]} />;
    case "failed": return <McpServers {...list} servers={[FILES, NOTES, WEATHER]} />;
    case "add": return <McpServers {...list} servers={[WEATHER]} form={add(false)} />;
    case "error": return <McpServers {...list} servers={[WEATHER]} form={add(true)} />;
    case "url": return <McpServers {...list} servers={[WEATHER]} form={add(false, true)} />;
    case "edit": return <McpServers {...list} servers={[NOTES, WEATHER]} editing="demo-notes" form={edit(false)} />;
    case "replace": return <McpServers {...list} servers={[NOTES, WEATHER]} editing="demo-notes" form={edit(true)} />;
    case "declined": return <McpServers {...list} servers={[NOTES, WEATHER]} editing="demo-notes" form={edit(true, true)} />;
    case "gone": return <McpServers {...list} servers={[{ ...NOTES, gone: true }, CALENDAR, WEATHER]} />;
    default: return <McpServers {...list} servers={[NOTES, CALENDAR, WEATHER]} />;
  }
}

createRoot(document.getElementById("root")!).render(
  <section className="pane mem settings" aria-label={S.page}>
    <header>
      <h1><Mark />{T.app}</h1><span className="chat-name">{S.page}</span>
      <button type="button" className="icon memory-close" aria-label={S.close}>{Close}</button>
    </header>
    <main><div className="col"><Body /></div></main>
  </section>,
);
