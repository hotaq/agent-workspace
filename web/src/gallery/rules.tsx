// Dev-only page: every S36 rule state on the real tokens.css + app.css. Sample data only.
// `npx vite` → /rules.html#ask (one chat line: a key of LINES), #new (the four lines the owner has not seen in a picture),
// or a key of SECTIONS (Bot settings; default and empty are Default's page). The build only has index.html, so this never ships.
import { createRoot } from "react-dom/client";
import "../styles/tokens.css";
import "../styles/app.css";
import "../features/bots/bots.css";
import "../features/bots/botsettings.css";
import { R } from "../copy/rules.ts";
import { BS } from "../copy/botsettings.ts";
import { type RuleLineView, RuleLine, type RulePanel, type RuleRow, RulesSection } from "../features/rules/RulesLook.tsx";

const no = () => {};
const BOT = "Code reviewer";
const TH = "ต่อไปตอบเป็นภาษาไทยเสมอ", EN = "ต่อไปตอบเป็นภาษาอังกฤษเสมอ", LINES_RULE = "บอกชื่อไฟล์และเลขบรรทัดของทุกปัญหา", ASK_FIRST = "อย่าแก้โค้ดให้เองจนกว่าจะสั่ง";
const OVER = "ต่อไปตอบเป็นภาษาไทยเสมอ ใช้คำง่ายๆ ที่คนไม่เขียนโค้ดก็เข้าใจ บอกชื่อไฟล์และเลขบรรทัดของทุกปัญหา เรียงจากเรื่องสำคัญก่อน อย่าแก้โค้ดให้เองจนกว่าจะสั่ง และถ้าไม่แน่ใจตรงไหนให้ถามก่อนลงมือทำทุกครั้ง แล้วสรุปท้ายคำตอบสั้นๆ ว่าควรแก้อะไรก่อน";

const why = (w: Extract<RuleLineView, { kind: "problem" }>["why"]): RuleLineView => ({ kind: "problem", why: w });
const LINES: Record<string, RuleLineView> = {
  ask: { kind: "ask", text: TH },
  edit: { kind: "edit", text: "บอกเหตุผลสั้นๆ ทุกครั้งที่ตั้งชื่อตัวแปรหรือฟังก์ชัน" },
  long: { kind: "edit", text: OVER },
  swap: { kind: "swap", old: TH, text: EN },
  added: { kind: "added", text: TH },
  removed: { kind: "removed", text: TH },
  notadded: { kind: "notAdded", text: TH },
  replaced: { kind: "replaced", text: EN },
  back: { kind: "back", text: TH },
  kept: { kind: "kept", text: TH },
  already: { kind: "already", text: TH },
  toolong: why("tooLong"),
  "outside-ask": { kind: "ask", text: TH },
  "outside-edit": { kind: "edit", text: TH },
  "outside-swap": { kind: "swap", old: TH, text: EN },
  full: why("full"),
  stale: why("stale"),
  without: why("startedWithout"),
  unreadable: why("unreadable"),
  secret: why("secret"),
  hidden: why("hidden"),
  notundone: why("notUndone"),
};

const rows = (...texts: string[]): RuleRow[] => texts.map((text, i) => ({ id: `r${i}`, text }));
const THREE = rows(TH, LINES_RULE, ASK_FIRST);
const SECTIONS: Record<string, { rows: RuleRow[] | null; panel?: RulePanel; isDefault?: boolean }> = {
  settings: { rows: THREE },
  editing: { rows: THREE, panel: { id: "r1", text: LINES_RULE } },
  adding: { rows: THREE, panel: { id: null, text: "" } },
  gone: { rows: THREE.map((r) => (r.id === "r1" ? { ...r, gone: true } : r)) },
  over: { rows: THREE, panel: { id: "r1", text: OVER } },
  "refused-key": { rows: THREE, panel: { id: "r1", text: "ใช้รหัส demo-sample-key ทุกครั้งที่ทดสอบ", error: R.settings.refused.secret } },
  "refused-hidden": { rows: THREE, panel: { id: "r1", text: LINES_RULE, error: R.settings.refused.hidden } },
  twenty: { rows: rows(...Array.from({ length: 10 }, () => [LINES_RULE, ASK_FIRST]).flat()) },
  unread: { rows: null },
  default: { rows: rows(TH, "ตอบสั้นๆ ก่อน แล้วค่อยอธิบายเพิ่ม"), isDefault: true },
  empty: { rows: [], isDefault: true },
};

const line = (key: string) => <RuleLine key={key} line={LINES[key]!} bot={BOT} onAct={no} onText={no} outside={key.startsWith("outside")} />;

function Section({ rows, panel, isDefault }: (typeof SECTIONS)[string]) {
  return (
    <div className="new-bot bot-settings">
      <h2>{isDefault ? "Default" : BOT}</h2>
      <p className="mem-lead">{isDefault ? R.settings.defaultLead : BS.lead}</p>
      <RulesSection bot={isDefault ? "Default" : BOT} rows={rows} panel={panel} onAdd={no} onEdit={no} onUndo={no} onText={no} onDelete={no} onCancel={no} onSave={no} onRetry={no} />
      <h3>{BS.inList}</h3>
      <div className="bot-line"><span className="t">{BS.pin}<small>{BS.pinNote(3)}</small></span><button type="button" className="sw" role="switch" aria-checked={false} aria-label={BS.pin} /></div>
    </div>
  );
}

const root = createRoot(document.getElementById("root")!);
function show() {
  const state = location.hash.slice(1) || "ask";
  const section = SECTIONS[state];
  root.render(
    <section className={section ? "pane mem settings" : "pane"} aria-label={state}>
      <header><h1>{section ? "Bot settings" : BOT}</h1></header>
      <main><div className="col">
        {section ? <Section key={state} {...section} /> : (
          <div className="reply latest"><div className="codex">
            <div className="md"><p>ได้เลย แชตนี้จะตอบเป็นภาษาไทย</p></div>
            {(state === "new" ? ["unreadable", "secret", "hidden", "notundone"] : [state in LINES ? state : "ask"]).map(line)}
          </div></div>
        )}
      </div></main>
    </section>,
  );
}
window.addEventListener("hashchange", show);
show();
