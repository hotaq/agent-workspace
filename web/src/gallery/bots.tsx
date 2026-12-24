// Dev-only page: every S33 PR 6b state on the real tokens.css + app.css. Sample data only (made-up bots and chats).
// `npx vite` → /bots.html#main; states: main, two-pins, long, unread, unread-none, default-only,
// unsafe-bots, unsafe-assign, search, search-none, list-hidden, chat, chats-60, chats-archived, folder-skipped, model-differs, no-folder, new-empty, new-filled, new-typed, new-name-long, new-errors, new-full. The build only has index.html, so this never ships.
import { useState } from "react";
import { createRoot } from "react-dom/client";
import "../styles/tokens.css";
import "../styles/app.css";
import { B } from "../copy/bots.ts";
import { T } from "../copy/strings.ts";
import { FolderChip } from "../features/folder/FolderChip.tsx";
import { BackButton, BotHead, BotList, BotNote, type BotRowData, BotsTop, type BotTab, ChatOwner } from "../features/bots/BotsLook.tsx";
import { type BotDraft, type BotErrors, chars, NewBot, nextColour } from "../features/bots/NewBot.tsx";
import { type ChatRow, chatGroup } from "../features/chat/chat.ts";
import { ManagedChatRow } from "../features/chats/ManageChat.tsx";
import { Glyph } from "../ui/icons.tsx";

const no = () => {};
const state = location.hash.slice(1) || "main";
const narrow = innerWidth <= 560;
document.documentElement.dataset.titlebar = "overlay"; // the macOS app's top row, with room for the traffic lights
const alone = state === "default-only" || state.startsWith("unsafe");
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
const now = Date.now();
let n = 0;
const chat = (title: string, days: number, engine: ChatRow["engine"] = "codex"): ChatRow => ({ chat: `c${n++}`, title, engine, createdAt: 0, updatedAt: now / 1000 - days * 86_400 });
const REVIEW = [chat("Review PR 41", 0), chat("Why the build is slow", 1, "claude"), chat("Lint rules for the web folder", 6), chat("First look at the repo", 13)];
const FIRST = [chat("Run the tests", 1), chat("Plan the week", 3, "claude")];
const TOPICS = ["Run the tests", "Plan the week", "Notes from the reading group", "Compare two laptops", "Fix the login page", "Rewrite the cover letter so it is one page", "Bread that rises overnight", "Questions for the interview", "Sort the photo folder", "Explain the error log"];
/** An owner's older chats, all with Default after the update */
const OLD = Array.from({ length: 60 }, (_, i) => chat(i < 10 ? TOPICS[i] : `${TOPICS[i % 10]}, part ${Math.floor(i / 10) + 1}`, i < 3 ? 0 : i < 7 ? 1 : i, i % 3 === 1 ? "claude" : "codex"));
const FOUND: [ChatRow, string][] = [[REVIEW[0], "Code review"], [chat("Reading list for chapter 2", 0, "claude"), "Thesis helper"], [chat("Which report is newer?", 1), "Research"], [chat("Rewrite the cover letter so it is one page", 8, "claude"), "Default"], [chat("Recipes for the trip", 9), "Trip planner"]];

/** The app's own list of rows by day, as Chats.tsx draws it */
function Rows({ chats, archived = false, current = null, end, open = no }: { chats: ChatRow[]; archived?: boolean; current?: string | null; end?: (c: ChatRow) => React.ReactNode; open?: () => void }) {
  return (["today", "yesterday", "earlier"] as const).map((g) => {
    const rows = chats.filter((c) => chatGroup(c.updatedAt, now) === g);
    return rows.length > 0 && (
      <section key={g} aria-label={T.list.group[g]}>
        <h3 className="group label">{T.list.group[g]}</h3>
        <ul>{rows.map((c) => <ManagedChatRow key={c.chat} row={c} claude={c.engine === "claude"} archived={archived} selected={!archived && c.chat === current} busy={false} end={end?.(c)} open={open} edit={async () => {}} />)}</ul>
      </section>
    );
  });
}
const PANEL = <svg viewBox="0 0 18 18" aria-hidden="true"><rect x="2" y="3" width="14" height="12" rx="2" fill="none" stroke="currentColor" strokeWidth="1.6" /><path d="M7 3v12" stroke="currentColor" strokeWidth="1.6" /></svg>;

const LONG: BotRowData = { id: "long", name: "Code review for the web folder and tests", role: "Pull request second look", colour: 3, unread: 120, time: "Yesterday", preview: "A sample line that is longer than the row, so it is cut." };
const start = () => {
  if (state === "unsafe-assign") return [{ ...DEFAULT, id: "all", name: B.allChats, role: "" }];
  if (alone) return [DEFAULT];
  if (state === "unread-none") return BOTS.map((b) => ({ ...b, unread: 0, needs: false }));
  if (state === "two-pins") return BOTS.map((b) => (b.id === "writing" ? { ...b, pinned: false, time: "7:30", preview: "The second draft is shorter." } : b));
  if (state === "long") return [{ ...LONG, id: "long-pin", pinned: true }, LONG, ...BOTS.slice(3)];
  if (state === "new-full") return [...BOTS, ...Array.from({ length: 11 }, (_, i) => ({ ...DEFAULT, id: `s${i}`, name: `Sample ${i + 1}`, colour: ((i % 7) + 1) as BotRowData["colour"] }))];
  return BOTS;
};

function Sidebar({ creating }: { creating: boolean }) {
  const [bots, setBots] = useState(start);
  const [tab, setTab] = useState<BotTab>(state.startsWith("unread") ? "unread" : "all");
  const [query, setQuery] = useState(state === "search" ? "re" : state === "search-none" ? "invoice" : "");
  const key = query.trim().toLowerCase();
  const hits = FOUND.filter(([c]) => c.title.toLowerCase().includes(key));
  const found = key === "" ? undefined : {
    bots: bots.filter((b) => `${b.name}\n${b.role}`.toLowerCase().includes(key)),
    chats: hits.length > 0 ? <Rows chats={hits.map(([c]) => c)} end={(c) => <ChatOwner bot={hits.find(([h]) => h === c)![1]} />} /> : null,
  };
  if (found && found.bots.length + hits.length === 0) found.chats = <p className="list-note">{B.noMatch(query)}</p>;
  return (
    <nav className="chats bots" aria-label={B.list}>
      <BotsTop query={query} onQuery={setQuery} onNew={no} creating={creating} canCreate={!state.startsWith("unsafe")}>
        {!narrow && <button type="button" className="icon list-hide" aria-label={T.list.hide} title={T.list.hideTitle}>{PANEL}</button>}
      </BotsTop>
      <BotList bots={bots} current={creating ? null : alone ? bots[0].id : state.startsWith("chats-") ? DEFAULT.id : "review"} tab={tab} found={found}
        unsafe={state === "unsafe-bots" ? "bots.json" : state === "unsafe-assign" ? "assign.json" : undefined} hidden={state === "unsafe-bots" ? 14 : 0} onTab={setTab} onOpen={no} onRetry={no}
        onPin={(id, pinned) => setBots((all) => all.map((b) => (b.id === id ? { ...b, pinned } : b)))} />
      <div className="chats-bottom">
        <button type="button" className="icon memory-entry" aria-label="Memory" title="Memory"><Glyph name="file" /></button>
        <button type="button" className="icon memory-entry notes-entry" aria-label={T.notes.page} title={T.notes.page}><Glyph name="note" /></button>
        <button type="button" className="icon memory-entry notes-entry" aria-label={T.links.page} title={T.links.page}><Glyph name="links" /></button>
        <button type="button" className="icon memory-entry notes-entry settings-entry" aria-label="Settings" title="Settings"><Glyph name="settings" /></button>
      </div>
    </nav>
  );
}

function Chat() {
  const blank = ["folder-skipped", "model-differs", "no-folder"].includes(state);
  const many = state.startsWith("chats-") || state === "unsafe-assign";
  const bot = alone || many ? start()[0].id === "all" ? start()[0] : DEFAULT : BOTS[1];
  const [chats, setChats] = useState(many ? OLD.slice(0, 40) : alone ? FIRST : REVIEW);
  const [archived, setArchived] = useState(state === "chats-archived");
  return (
    <section className="pane" aria-label={bot.name}>
      <header>
        {state === "list-hidden" && <button type="button" className="icon list-toggle" aria-label={T.list.toggle}>{PANEL}</button>}
        <BotHead bot={bot} title={blank ? null : chats[0].title} count={many ? 60 : chats.length} archived={archived} archivedCount={3} more={!archived && many && chats.length < 60}
          onNew={no} onMore={() => setChats(OLD)} onArchived={setArchived} onBack={narrow ? no : undefined}>
          {(close) => <Rows chats={archived ? OLD.slice(20, 23) : chats} archived={archived} current={blank ? null : chats[0].chat} open={close} />}
        </BotHead>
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

const EMPTY: BotDraft = { name: "", role: "General", colour: nextColour(BOTS.map((b) => b.colour)), instructions: "", engine: "codex", model: "", effort: null };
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
const right = creating || ["folder-skipped", "model-differs", "no-folder", "chat", "list-hidden"].includes(state) || state.startsWith("chats-");
createRoot(document.getElementById("root")!).render(
  <div className="shell" data-narrow={narrow || undefined} data-lights={narrow || state === "list-hidden" ? "header" : "list"}>
    {/* drawn here only: macOS draws them over the real window */}
    <svg className="lights" viewBox="0 0 54 14" width="54" height="14" aria-hidden="true" style={{ position: "absolute", zIndex: 9, left: 12, top: 13 }}><circle cx="7" cy="7" r="6" fill="#ff5f57" /><circle cx="27" cy="7" r="6" fill="#febc2e" /><circle cx="47" cy="7" r="6" fill="#28c840" /></svg>
    {(narrow ? !right : state !== "list-hidden") && <Sidebar creating={creating} />}
    {(!narrow || right) && (creating ? <Create /> : <Chat />)}
  </div>,
);
