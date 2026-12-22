// Dev-only page: every S33 PR 6b state on the real tokens.css + app.css. Sample data only (made-up bots and chats).
// `npx vite` → /bots.html#main; states: main, two-pins, long, unread, unread-none, default-only, unsafe, folder-skipped, model-differs,
// no-folder, new-empty, new-filled, new-typed, new-name-long, new-errors, new-full. The build only has index.html, so this never ships.
import { useState } from "react";
import { createRoot } from "react-dom/client";
import "../styles/tokens.css";
import "../styles/app.css";
import { B } from "../copy/bots.ts";
import { T } from "../copy/strings.ts";
import { FolderChip } from "../features/folder/FolderChip.tsx";
import { BackButton, type BotChat, BotHead, BotList, BotNote, type BotRowData, BotsTop, type BotTab } from "../features/bots/BotsLook.tsx";
import { type BotDraft, type BotErrors, chars, NewBot } from "../features/bots/NewBot.tsx";
import { Glyph } from "../ui/icons.tsx";

const no = () => {};
const state = location.hash.slice(1) || "main";
const narrow = innerWidth <= 560;
const DEFAULT: BotRowData = { id: "default", name: "Default", role: "General", colour: 8, preview: "Ran the tests: 41 passed, 0 failed.", time: "Yesterday" };
const BOTS: BotRowData[] = [
  { id: "research", name: "Research", role: "Research", colour: 2, pinned: true },
  { id: "review", name: "Code review", role: "Code", colour: 3, pinned: true },
  { id: "writing", name: "Writing", role: "Writing", colour: 7, pinned: true },
  { id: "thesis", name: "Thesis helper", role: "Thesis", colour: 6, unread: 2, time: "9:40", preview: "Chapter 2 cites two papers that disagree on the sample size." },
  { id: "bugs", name: "Bug triage", role: "Bugs", colour: 4, unread: 1, needs: true, time: "8:15", preview: "Run the login test?" },
  { id: "cards", name: "Flashcards", role: "Study", colour: 5, time: "8:05", preview: "12 cards are due today in Biology." },
  DEFAULT,
  { id: "data", name: "Data check", role: "Data", colour: 1, time: "Dec 18", preview: "Two columns have empty cells." },
  { id: "trip", name: "Trip planner", role: "Planning", colour: 1, time: "Dec 17", preview: "Three days, one bag." },
];
const REVIEW: BotChat[] = [
  { id: "a", title: "Review PR 41", time: "9:52" },
  { id: "b", title: "Why the build is slow", time: "Yesterday", unread: true },
  { id: "c", title: "Lint rules for the web folder", time: "Dec 16" },
  { id: "d", title: "First look at the repo", time: "Dec 9" },
];
const FIRST: BotChat[] = [{ id: "a", title: "Run the tests", time: "Yesterday" }, { id: "b", title: "Plan the week", time: "Dec 19" }];

const LONG: BotRowData = { id: "long", name: "Code review for the web folder and tests", role: "Pull request second look", colour: 3, unread: 120, time: "Yesterday", preview: "A sample line that is longer than the row, so it is cut." };
const start = () => {
  if (state === "default-only" || state === "unsafe") return [DEFAULT];
  if (state === "unread-none") return BOTS.map((b) => ({ ...b, unread: 0, needs: false }));
  if (state === "two-pins") return BOTS.map((b) => (b.id === "writing" ? { ...b, pinned: false, time: "7:30", preview: "The second draft is shorter." } : b));
  if (state === "long") return [{ ...LONG, id: "long-pin", pinned: true }, LONG, ...BOTS.slice(3)];
  if (state === "new-full") return [...BOTS, ...Array.from({ length: 11 }, (_, i) => ({ ...DEFAULT, id: `s${i}`, name: `Sample ${i + 1}`, colour: ((i % 8) + 1) as BotRowData["colour"] }))];
  return BOTS;
};

function Sidebar({ creating }: { creating: boolean }) {
  const alone = state === "default-only" || state === "unsafe";
  const [bots, setBots] = useState(start);
  const [tab, setTab] = useState<BotTab>(state.startsWith("unread") ? "unread" : "all");
  const [query, setQuery] = useState("");
  return (
    <nav className="chats bots" aria-label={B.list}>
      <BotsTop query={query} onQuery={setQuery} onNew={no} creating={creating} canCreate={state !== "unsafe"} />
      <BotList bots={bots} current={creating ? null : alone ? "default" : "review"} tab={tab} unsafe={state === "unsafe"} onTab={setTab} onOpen={no} onRetry={no}
        onPin={(id, pinned) => setBots((all) => all.map((b) => (b.id === id ? { ...b, pinned } : b)))} />
      <div className="chats-bottom">
        <button type="button" className="icon" aria-label="Memory"><Glyph name="note" /></button>
        <button type="button" className="icon" aria-label="Settings"><Glyph name="settings" /></button>
      </div>
    </nav>
  );
}

function Chat() {
  const alone = state === "default-only" || state === "unsafe";
  const blank = ["folder-skipped", "model-differs", "no-folder"].includes(state);
  const bot = alone ? DEFAULT : BOTS[1];
  return (
    <section className="pane" aria-label={bot.name}>
      <header>
        <BotHead bot={bot} chats={alone ? FIRST : REVIEW} chat={blank ? null : "a"} onOpen={no} onNew={no} onBack={narrow ? no : undefined} />
      </header>
      <main>
        {blank ? <div className="col blank"><h2>{bot.name}</h2><p>Sample instructions: point at the line, say why, suggest one fix.</p></div>
          : <div className="col"><p>Sample answer. The chat itself does not change in this PR.</p></div>}
      </main>
      <footer>
        {state === "folder-skipped" && <BotNote text={B.folderSkipped("demo-app", T.folder.inUse("Claude"))} />}
        {state === "model-differs" && <BotNote text={B.modelDiffers("GPT-6.1-Sol", bot.name, "GPT-6-Codex")} />}
        {blank && <FolderChip folder={state === "model-differs" ? "/work/demo-app" : null} known="/work/demo-app" fixed={false} busy={false} error={null} note={B.botFolder(bot.name)} onPick={no} />}
        <div className="box">
          <label className="sr" htmlFor="box">Message</label>
          <textarea id="box" rows={1} placeholder={T.placeholder.ready} />
          <button type="button" className="btn send" aria-label="Send" disabled><svg viewBox="0 0 16 16" aria-hidden="true"><path d="M8 13V3M4 7l4-4 4 4" fill="none" stroke="currentColor" strokeWidth="1.8" /></svg></button>
        </div>
      </footer>
    </section>
  );
}

const EMPTY: BotDraft = { name: "", role: "General", colour: 1, instructions: "", engine: "codex", model: "", effort: null };
const FILLED: BotDraft = { ...EMPTY, name: "Code review", role: "Code", colour: 3, instructions: "Read the diff first. Point at the line, say why, suggest one fix.\nKeep it short.", model: "sol", effort: "medium" };
const DRAFTS: Record<string, { draft: BotDraft; errors?: BotErrors }> = {
  "new-filled": { draft: FILLED },
  "new-typed": { draft: { ...FILLED, name: "Bug triage", role: "Bugs", colour: 4 } },
  "new-name-long": { draft: { ...FILLED, name: "Code review for the web folder and its tests" }, errors: { name: "name_long" } },
  "new-errors": { draft: { ...FILLED, name: "  ", role: "Reviewer of pull requests", instructions: "Read the diff first. ".repeat(101) }, errors: { name: "name_empty", role: "role_long", instructions: "instructions_long" } },
};
const MODELS = { codex: [{ id: "sol", name: "GPT-6.1-Sol" }, { id: "mini", name: "GPT-6.1-Mini" }], claude: [{ id: "opus", name: "Opus 5.5" }, { id: "sonnet", name: "Sonnet 5.5" }] };

function Create() {
  const [draft, setDraft] = useState(DRAFTS[state]?.draft ?? EMPTY);
  const errors = DRAFTS[state]?.errors;
  return (
    <section className="pane mem settings" aria-label={B.newBot}>
      <header>{narrow ? <><BackButton onBack={no} /><span className="chat-name">{B.newBot}</span></> : <>
        <span className="chat-name">{B.newBot}</span>
        <button type="button" className="icon memory-close" aria-label={B.create.close}><svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg></button>
      </>}</header>
      <main><div className="col">
        <NewBot draft={draft} errors={errors} models={MODELS[draft.engine]} efforts={draft.model ? ["low", "medium", "high"] : []} lastModel={draft.engine === "codex"}
          canSubmit={!errors && chars(draft.name.trim()) > 0} full={state === "new-full" ? 20 : undefined} onSubmit={no} onCancel={no}
          onChange={(change) => setDraft((d) => ({ ...d, ...change, ...(change.engine && { model: change.engine === "claude" ? "opus" : "" }) }))} />
      </div></main>
    </section>
  );
}

const creating = state.startsWith("new-");
/** The narrow window shows one of the two: the list, or the chat or page */
const right = creating || ["folder-skipped", "model-differs", "no-folder", "chat"].includes(state);
createRoot(document.getElementById("root")!).render(
  <div className="shell" data-narrow={narrow || undefined}>
    {(!narrow || !right) && <Sidebar creating={creating} />}
    {(!narrow || right) && (creating ? <Create /> : <Chat />)}
  </div>,
);
