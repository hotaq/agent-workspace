// S8: the window. A list of bots (S33; their chats in the header's Chats panel) and one ChatPane per chat the screen
// keeps (at most 5).
// Each pane is today's S4/S7 chat, unchanged, given an Api scoped to its chat: so every rule of S4/S7 runs in
// one chat only, and a piece for another chat never reaches it. The list learns from the panes through hooks;
// no hook reads which chat is open (only drawing and focus do), see "Screen state" in docs/stories/S8-saved-chats.md.
import { SETTINGS_DEFAULT, type Settings } from "./settings.ts";
import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";
import type { BotColour } from "../features/bots/BotAvatar.tsx";
import { BotCreate, CLAUDE_DEFAULT } from "../features/bots/BotCreate.tsx";
import { BotHead, BotList, type BotRowData, BotsTop, ChatOwner, type BotTab } from "../features/bots/BotsLook.tsx";
import type { Folder, FolderEdit } from "../features/bots/BotFolders.tsx";
import type { LinksShelf } from "../features/links/LinksScreen.tsx";
import { type Bot, type BotListing, type Deletion, DEFAULT_BOT, botChats, botOf, botRows, refusedFile, shownBots } from "../features/bots/listing.ts";
import { B } from "../copy/bots.ts";
import { ChatPane, type Phase } from "./ChatPane.tsx";
import { ManagedChatRow, archivedChats, type EditChat } from "../features/chats/ManageChat.tsx";
import { Chevron, Glyph } from "../ui/icons.tsx";
import { MemoryPage, orderedMemoryApi } from "../features/memory/MemoryPage.tsx";
import type { Shelf } from "../features/notes/NotesPage.tsx";
import { DRAG } from "./titlebar.ts";
import { focusWithDeferredRing } from "../ui/focus.ts";
import { type FolderList, type FolderRow, placeFolderChats } from "../features/folder/folder.ts";
import { type Api, type ChatRow, type ErrorPayload, chatGroup, titleOf } from "../features/chat/chat.ts";
import { CLAUDE_MODELS, type ClaudeStatus } from "../features/model-picker/providers.ts";
import { type GroupKey, T } from "../copy/strings.ts";
import { S } from "../copy/settings.ts";
import { FAILED_NOTE, LOADING_NOTE, type Paging, fieldKey, noMatchNote, searchKey, searchView, wantsPage } from "../features/chats/search.ts";

/** The Notes page is its own chunk (S18 L3): the window loads it when the Notes button is first pressed */
const NotesPage = lazy(() => import("../features/notes/NotesPage.tsx").then((m) => ({ default: m.NotesPage })));
/** The Links page (S34) is a chunk of its own too, loaded when the Links button is first pressed */
const LinksScreen = lazy(() => import("../features/links/LinksScreen.tsx").then((m) => ({ default: m.LinksScreen })));
/** The Settings page (S27 PR 2) is a chunk of its own too, loaded when the Settings button is first pressed */
const SettingsPage = lazy(() => import("../features/settings/SettingsPage.tsx").then((m) => ({ default: m.SettingsPage })));

/** The Bot settings page (S33 PR 8c), a chunk of its own as well */
const BotSettings = lazy(() => import("../features/bots/BotSettings.tsx").then((m) => ({ default: m.BotSettings })));

/** The screen keeps the turns of at most this many chats (S8 "Screen cap") */
export const MAX_PANES = 5;
export const EMPTY_LIST = T.list.empty;
const NARROW = "(max-width: 560px)";
/** The list button (a panel with its side bar); design/S8-saved-chats/notes.md. New chat: the Chats panel, and ⌘N */
const PANEL_ICON = <svg viewBox="0 0 18 18" aria-hidden="true"><rect x="2" y="3" width="14" height="12" rx="2" fill="none" stroke="currentColor" strokeWidth="1.6" /><path d="M7 3v12" stroke="currentColor" strokeWidth="1.6" /></svg>;
/** On ◫ and +: a mouse press never takes focus (WebKit moves it to the page on mousedown, before the click), so
 *  focus stays where it was, such as in the box while typing (Tester, #57); the keyboard still reaches them */
const keepFocus = (e: React.MouseEvent) => e.preventDefault();

/**
 * A row's end (UX/UI, system B): its mark only, no time. The word is for screen readers, except "Failed", which shows:
 * it differs from the working ■ only by color.
 */
function RowEnd({ state }: { state: "working" | "stopping" | "done" | "error" | null | undefined }) {
  if (!state) return null;
  if (state === "error") return <span className="end error">{T.list.error}<span className="row-mark error" aria-hidden="true" /></span>;
  return (
    <span className="end">
      <span className={`row-mark ${state === "done" ? "done" : "working"}`} aria-hidden="true" />
      <span className="sr">{T.list[state]}</span>
    </span>
  );
}
type Pane = {
  /** Stable for the pane's life: the chat id, or `new-N` for a chat that is not made yet */
  key: string;
  /** The chat id, once Codex made it (a new chat) or from its row (a saved chat) */
  chat: string | null;
  /** A saved chat: its row's title while it opens */
  opening?: string;
  /** The actual folder reported by Codex after the pane starts. */
  folder?: string | null;
  /** Its box text when it last went away (the cap dropped it) */
  draft: string;
  /** A new chat with a sent message: it stays when you leave it */
  sent: boolean;
  /** Codex has saved it (a row opened it, or Codex took one of its turns): then it has a row, and the cap may drop
   *  it. Before that it shows as a temporary row, and the cap never drops it: Codex could not open it again
   *  (Security, #53 final round) */
  saved: boolean;
  claude?: boolean;
  /** An empty pane is choosing Claude or showing the Claude sign-in card. */
  claudeSetup?: boolean;
  /** A sent message waits for it to be ready */
  waiting?: boolean;
  /** A replacement opened by a list action must leave focus in the list. */
  keepListFocus?: boolean;
  /** S33: its bot; none: Default */
  bot?: string;
  /** When it was last opened, for the cap */
  used: number;
};
type Ending = { kind: "done" | "error"; seq: number };

/**
 * The Api one pane sees. `chat_start` makes the chat (`chat_new`) or opens it (`chat_open`); every other command
 * gets `chat`; pieces of other chats are dropped. `chat_close` is the window's, not a pane's (see App).
 */
export function scopedApi(api: Api, pane: { chat: string | null; folder?: string | null; bot?: Pick<Bot, "id"> & Partial<Bot> }, made: (chat: string, old?: string | null, claude?: boolean) => void): Api {
  /** S10 `pane.folder`: unset: the last folder (Rust picks it, if it still passes); null: text only; else that folder */
  const newArgs = () => (pane.folder === undefined ? { last: true } : pane.folder === null ? undefined : { folder: pane.folder });
  /** S33: a bot's chat takes the bot's engine, model and folder (Rust); never the last folder */
  const botArgs = () => ({ bot: pane.bot!.id, ...(pane.folder === null ? { noFolder: true } : pane.folder !== undefined ? { folder: pane.folder } : {}) });
  /** M1: a bot's chat is made only once the bot is known (the list may not have answered; a refused file names no bot),
   *  so its engine is never guessed and it is never made as Default's */
  const knownBot = async () => {
    const l = await api.invoke<BotListing>("bot_list").catch(() => null);
    if (l?.unsafe) throw { kind: "bot_unsafe" };
    const found = l?.bots.find((b) => b.id === pane.bot!.id);
    if (!found) throw { kind: "bots_unavailable" };
    pane.bot = found;
  };
  /** Superseded initial `chat_new` resolves through `chat_release` instead of overwriting a concurrent provider switch. */
  let startGen = 0;
  return {
    invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
      if (cmd === "chat_close") return Promise.resolve(undefined as T);
      if (cmd === "chat_start") {
        const retry = args?.retrySignIn === true ? { retrySignIn: true } : undefined;
        if (pane.chat !== null) return api.invoke<T>("chat_open", { chat: pane.chat, ...retry });
        const mine = ++startGen;
        const make = () => {
          const fresh = pane.bot ? botArgs() : newArgs();
          return api.invoke<{ chat: string; folder?: string; folderSkipped?: unknown; ownFolder?: boolean }>("chat_new", retry ? { ...fresh, ...retry } : fresh);
        };
        const unknown = pane.bot !== undefined && pane.bot.name === undefined;
        return (unknown ? knownBot().then(make) : make()).then((r) => {
          if (mine !== startGen) {
            api.invoke("chat_release", { chat: r.chat }).catch(() => {});
            return undefined as T;
          }
          pane.chat = r.chat;
          const claude = pane.bot?.engine === "claude";
          if (claude) made(r.chat, null, true);
          else made(r.chat);
          const model = claude && (CLAUDE_MODELS.some(([id]) => id === pane.bot?.model) ? pane.bot!.model : CLAUDE_DEFAULT);
          return { chat: r.chat, loaded: false, turns: [], lastTurn: 0, folder: r.folder, ...(claude && { engine: "claude", model }), ...(r.folderSkipped !== undefined && { folderSkipped: r.folderSkipped }), ...(r.ownFolder && { ownFolder: true }) } as T;
        });
      }
      if (cmd.startsWith("claude_")) return api.invoke<T>(cmd, args);
      if (cmd === "chat_new_claude") {
        // `swap`: an empty Claude chat takes another Claude model: Rust makes the new chat and lets the empty one go in
        // this call (`replace`), as for Codex; `made` then lets the pane's old key go
        // S17: `folder`: the new chat works in that folder (Rust checks it; an empty chat that holds it goes in the same call)
        ++startGen;
        const folder = typeof args?.folder === "string" ? args.folder : null;
        const swap = (args?.swap === true || folder !== null) && pane.chat !== null ? { replace: pane.chat } : undefined;
        const own = args?.ownFolder === true; // S35: the bot's folder again, whatever it has now
        // a replaced chat hands its bot on (Rust reads it)
        const bot = swap || !pane.bot ? {} : { bot: pane.bot.id, ...(pane.folder === null && folder === null && !own ? { noFolder: true } : {}) };
        return api.invoke<{ chat: string; folder?: string }>("chat_new", { engine: "claude", model: args?.model, ...(folder !== null ? { folder } : {}), ...(own ? { ownFolder: true } : {}), ...bot, ...swap }).then((r) => {
          const old = pane.chat;
          pane.chat = r.chat;
          pane.folder = own ? r.folder ?? null : folder;
          made(r.chat, old, true);
          return r as T;
        });
      }
      if (cmd === "chat_new_codex") {
        // S16: an empty Claude chat goes back to Codex: Rust makes a text Codex chat and lets the empty Claude one go in
        // the same call (`replace`), so a failure leaves the Claude chat as it was; `made` then lets the pane's old key go
        ++startGen;
        const old = pane.chat;
        return api.invoke<{ chat: string }>("chat_new", { replace: old }).then((r) => {
          pane.chat = r.chat;
          pane.folder = null;
          made(r.chat, old, false);
          return r as T;
        });
      }
      if (cmd === "chat_refolder") {
        // S10: a new chat with no message yet moves to another folder (or none): the new chat is made first (Rust
        // checks the folder), then `made` lets the old one go, so a refused folder leaves the chat as it was. `made`
        // lets it go, not this, as the pane may have been unloaded or dropped meanwhile (Tester, #76 round 1)
        ++startGen;
        if (args?.own === true) {
          // S35: a chat in the bot's own folder, made now (Default's first message; a bot's chat back on Codex)
          const model = typeof args.model === "string" ? args.model : null;
          const whose = model !== null ? { engine: "claude", model, replace: pane.chat } : pane.bot ? { bot: pane.bot.id, engine: "codex" } : {};
          return api.invoke<{ chat: string; folder?: string }>("chat_new", { ...whose, ownFolder: true }).then((r) => {
            const old = pane.chat;
            pane.chat = r.chat;
            pane.folder = r.folder ?? null;
            made(r.chat, old, model !== null);
            return r as T;
          });
        }
        const want = typeof args?.folder === "string" ? args.folder : null;
        if (typeof args?.model === "string") {
          // S17: a Claude chat moves to a folder (or none): Rust makes the Claude chat and lets the empty one go in one call
          return api.invoke<{ chat: string; folder?: string }>("chat_new", { engine: "claude", model: args.model, replace: pane.chat, ...(want === null ? {} : { folder: want }) }).then((r) => {
            const old = pane.chat;
            pane.chat = r.chat;
            pane.folder = want;
            made(r.chat, old, true);
            return { folder: r.folder ?? null } as T;
          });
        }
        const bot = pane.bot && { bot: pane.bot.id, engine: "codex", ...(want === null ? { noFolder: true } : {}) };
        return api.invoke<{ chat: string; folder?: string }>("chat_new", want === null && !bot ? undefined : { ...(want !== null && { folder: want }), ...bot }).then((r) => {
          const old = pane.chat;
          pane.chat = r.chat;
          pane.folder = want;
          made(r.chat, old);
          return { folder: r.folder ?? null } as T;
        });
      }
      if (cmd === "chat_check_account") {
        const chat = pane.chat;
        return api.invoke<T>(cmd, { chat }).catch((error) => {
          if (pane.chat === chat) throw error;
          return undefined as T; // the replacement chat handles its own sign-in
        });
      }
      if (cmd === "chat_choose_folder") return api.invoke<T>(cmd);
      return api.invoke<T>(cmd, { ...args, chat: pane.chat });
    },
    listen<T>(event: string, handler: (e: { payload: T }) => void) {
      return api.listen<T>(event, (e) => {
        const chat = (e.payload as { chat?: unknown } | null)?.chat;
        if (pane.chat !== null && chat === pane.chat) handler(e);
      });
    },
  };
}

/** One pane: its scoped Api lives as long as it does */
/** `behind`: the drawer is open over this pane: it is inert (no focus, no clicks, hidden from screen readers) until the
 *  drawer closes (Engineering Lead, S9) */
function PaneHost({ api, pane, active, behind, released, toolbar, made, hooks, onMemory, onOpenRules, allowClaude, claudeStatus, onClaudeStatus, onRefreshClaude, head, botInfo, defaultFolder }: { /** S35: Default's own folder, from the bot list */ defaultFolder?: string; head?: React.ReactNode; botInfo?: Bot; allowClaude: boolean; claudeStatus: ClaudeStatus | null; onClaudeStatus: (s: ClaudeStatus) => void; onRefreshClaude: (force?: boolean) => void; api: Api; pane: Pane; active: boolean; behind: boolean; released: boolean; toolbar: React.ReactNode; made: (key: string, chat: string, old: string | null, claude?: boolean) => void; hooks: React.ComponentProps<typeof ChatPane>["hooks"]; onMemory: (folder: string | null, chat?: string, bot?: string) => void; onOpenRules: (bot?: string) => void }) {
  const [scoped] = useState(() => scopedApi(api, { chat: pane.chat, folder: pane.folder, bot: botInfo ?? (pane.bot ? { id: pane.bot } : undefined) }, (chat, old, claude) => made(pane.key, chat, old ?? null, claude)));
  return (
    <section className="pane" hidden={!active} inert={behind || undefined} data-chat={pane.chat ?? undefined}>
      <ChatPane api={scoped} claude={pane.claude} allowClaude={allowClaude} claudeStatus={claudeStatus} onClaudeStatus={onClaudeStatus} onRefreshClaude={onRefreshClaude} active={active} opening={pane.opening} draft={pane.draft} toolbar={toolbar} hooks={hooks} head={head} bot={botInfo} defaultHome={pane.bot === undefined ? { path: defaultFolder } : undefined} onMemory={(folder) => onMemory(folder, pane.chat ?? undefined, pane.bot)} onOpenRules={() => onOpenRules(pane.bot)} keepListFocus={pane.keepListFocus} released={released} />
    </section>
  );
}

const nowSec = () => Math.floor(Date.now() / 1000);

/** `maxPanes`: the cap (tests use a smaller one) */
export function App({ api, maxPanes = MAX_PANES, allowClaude = false, settings = SETTINGS_DEFAULT }: { api: Api; maxPanes?: number; allowClaude?: boolean; settings?: Settings }) {
  const [rows, setRows] = useState<ChatRow[]>([]);
  /** Latest Claude availability for the window so opening the model menu never waits on "Checking Claude…" */
  const [claudeStatus, setClaudeStatusState] = useState<ClaudeStatus | null>(null);
  const claudeSeq = useRef(0);
  const claudeInFlight = useRef(false);
  const appMounted = useRef(true);
  const setClaudeStatus = useCallback((s: ClaudeStatus) => {
    ++claudeSeq.current;
    setClaudeStatusState(s);
  }, []);
  const refreshClaudeStatus = useCallback((force = true) => {
    if (!allowClaude || claudeInFlight.current) return;
    claudeInFlight.current = true;
    const mine = ++claudeSeq.current;
    api.invoke<ClaudeStatus>("claude_status", force ? { refresh: true } : undefined).then(
      (s) => {
        claudeInFlight.current = false;
        if (appMounted.current && mine === claudeSeq.current) setClaudeStatusState(s);
      },
      () => {
        claudeInFlight.current = false;
        if (appMounted.current && mine === claudeSeq.current) setClaudeStatusState("failed");
      },
    );
  }, [api, allowClaude]);
  const [archives, setArchives] = useState<ChatRow[]>([]);
  /** A deleted chat had a part Codex did not list (it may still be in Codex) */
  const [deleteNote, setDeleteNote] = useState(false);
  const [archiveView, setArchiveView] = useState(false);
  const [archiveState, setArchiveState] = useState<"loading" | "ready" | "partial">("loading");
  const archiveRequest = useRef(0);
  const archiveStarted = useRef(false);
  const archiveEdits = useRef(new Map<string, ChatRow | null>());
  const hiddenActive = useRef(new Set<string>());
  const renamed = useRef(new Map<string, string>());
  const neighbor = useRef<{ chat?: string; archived: boolean; showRing: boolean; inPanel: boolean } | null>(null);
  const archiveViewRef = useRef(false);
  archiveViewRef.current = archiveView;
  const [next, setNext] = useState<string | null>(null);
  const [listState, setListState] = useState<"loading" | "ok" | ErrorPayload>("loading");
  const [panes, setPanes] = useState<Pane[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  const openRef = useRef(open);
  openRef.current = open;
  const [phases, setPhases] = useState<Record<string, Phase>>({});
  /** Panes with an approval card up (see PaneHooks.onAsking) */
  const [asking, setAsking] = useState<Record<string, boolean>>({});
  /** Panes that may be dropped now (see PaneHooks.onQuiet) */
  const [quiet, setQuiet] = useState<Record<string, boolean>>({});
  /** Panes with nothing running or about to send (see PaneHooks.onIdle), and panes whose Stop waits for Codex */
  const [idle, setIdle] = useState<Record<string, boolean>>({});
  const [halting, setHalting] = useState<Record<string, boolean>>({});
  const [endings, setEndings] = useState<Record<string, Ending>>({});
  const [seen, setSeen] = useState<Record<string, number>>({});
  /** S33: what `bot_list` said; null until it did (Default alone is shown then) */
  const [listing, setListing] = useState<BotListing | null>(null);
  const [listFailed, setListFailed] = useState(false);
  const listingRef = useRef(listing);
  listingRef.current = listing;
  const [tab, setTab] = useState<BotTab>("all");
  /** S33: this session's own folds, over `layout.json`'s `closed` ("": Unassigned, which only the session keeps) */
  const [folded, setFolded] = useState<Record<string, boolean>>({});
  /** The chats `bot_chats` answered, by bot */
  const [asked, setAsked] = useState<Record<string, { rows: ChatRow[]; next: string | null; total: number; busy?: boolean }>>({});
  /** The header's Chats panel: held here, so it stays open when the chat under it is deleted */
  const panel = useState(false);
  const setPanel = panel[1];
  /** The New bot page */
  const [creating, setCreating] = useState(false);
  const createReturn = useRef<boolean | null>(null);
  const phasesRef = useRef<Record<string, Phase>>({});
  const onScreenRef = useRef<string | null>(null);
  const botGen = useRef(0);
  /** Bots the owner made (Default is not one) */
  const ownBots = (l: BotListing | null) => (l?.bots ?? []).filter((b) => b.id !== DEFAULT_BOT && !b.deleting);
  const hasBots = (listing?.bots ?? []).some((b) => b.id !== DEFAULT_BOT);
  /** A refused file that is not bots.json: no one knows whose a chat is, so every chat is under one row */
  const allChats = listing?.unsafe !== undefined && listing.unsafe !== "bots.json";
  const botFor = (r: { bot?: string }) => (allChats ? DEFAULT_BOT : botOf(r));
  const narrowQuery = typeof window.matchMedia === "function" ? window.matchMedia(NARROW) : null;
  const [narrow, setNarrow] = useState(() => narrowQuery?.matches ?? false);
  const [listShown, setListShown] = useState(() => !(narrowQuery?.matches ?? false) && settings.sidebarOpen);
  /** The list beside the chat (wide windows) as the user left it: kept in Rust's settings file, so it stays across runs */
  const listPref = useRef(settings.sidebarOpen);
  const remember = (open: boolean) => {
    if (narrowRef.current) return; // the drawer is not the wide list: it neither writes nor changes the wide choice
    listPref.current = open;
    api.invoke("settings_set", { patch: { sidebarOpen: open } }).catch(() => {});
  };
  const seq = useRef(0);
  const newCount = useRef(0);
  const panesRef = useRef(panes);
  panesRef.current = panes;
  const drafts = useRef(new Map<string, string>());
  /** pane key → chat id; kept after a pane goes, for its last `onKeep` */
  const chatOfKey = useRef(new Map<string, string>());
  /** pane key → the latest message sent in a new chat Codex has not saved: its row's title once Codex takes that
   *  turn (Tester, #53: a message stopped before Codex took it never names the row) */
  const sentText = useRef(new Map<string, string>());
  const listRef = useRef<HTMLElement>(null);
  const shellRef = useRef<HTMLDivElement>(null);
  /** S33: `bot` adds that bot's tab; `from` is the settings page it was opened from, where closing goes back */
  const [memory, setMemory] = useState<{ folder: string | null; chat?: string; bot?: { id: string; name: string }; from?: string; show?: string } | null>(null);
  const [botReturn, setBotReturn] = useState<boolean>();
  const memoryApi = useMemo(() => orderedMemoryApi(api), [api]);
  const memoryButton = useRef<HTMLButtonElement>(null);
  const memoryReturn = useRef<boolean | null>(null);
  /** S18 L3: the Notes page, the other page beside Memory (one of the two at a time) */
  const [notesOpen, setNotesOpen] = useState(false);
  /** notes being written, kept in memory when the Notes page closes so they are there when it opens again (type import only: the page stays a lazy chunk) */
  const [noteShelf] = useState<Shelf>(() => ({ drafts: new Map(), open: null }));
  const notesButton = useRef<HTMLButtonElement>(null);
  const notesReturn = useRef<boolean | null>(null);
  /** S34: the Links page, in the same place */
  const [linksOpen, setLinksOpen] = useState(false);
  const [linksShelf] = useState<LinksShelf>(() => ({ data: null, running: false, asked: 0, dismissed: new Set() }));
  const linksButton = useRef<HTMLButtonElement>(null);
  const linksReturn = useRef<boolean | null>(null);
  /** S27 PR 2: the Settings page (MCP servers), the third page beside Memory and Notes (one at a time) */
  const [settingsOpen, setSettingsOpen] = useState(false);
  const settingsButton = useRef<HTMLButtonElement>(null);
  const settingsReturn = useRef<boolean | null>(null);
  /** S33 PR 8c: the bot whose settings page is open, and the deletes asked in this run */
  const [botPage, setBotPage] = useState<string | null>(null);
  const botPageRef = useRef(botPage);
  botPageRef.current = botPage;
  const [deletions, setDeletions] = useState<Record<string, Deletion>>({});
  const leaveGuard = useRef<(() => Promise<boolean>) | null>(null);
  /** Out of the bot's settings or Memory, once what is typed there is saved; a refusal keeps the page, and in a narrow
   *  window closes the chat list, which would hide the reason */
  const leaving = (go: () => void) => {
    if (!leaveGuard.current) return go();
    void leaveGuard.current().then((ok) => ok ? go() : closeDrawerNow());
  };
  const leavingRef = useRef(leaving);
  leavingRef.current = leaving;
  const page = memory !== null || notesOpen || linksOpen || settingsOpen || creating || botPage !== null;
  const openCreate = () => {
    setBotPage(null);
    setMemory(null);
    setNotesOpen(false);
    setLinksOpen(false);
    setSettingsOpen(false);
    setPanel(false);
    setCreating(true);
    closeSearch();
    if (narrow) setListShown(false);
  };
  const closeCreate = (showRing: boolean) => {
    createReturn.current = showRing;
    setListShown(true);
    setCreating(false);
  };
  const openSettings = () => {
    setBotPage(null);
    setMemory(null);
    setNotesOpen(false);
    setLinksOpen(false);
    setCreating(false);
    setSettingsOpen(true);
    closeSearch();
    if (narrow) setListShown(false);
  };
  const closeSettings = (showRing: boolean) => {
    settingsReturn.current = showRing;
    closeSearch();
    setListShown(true);
    setSettingsOpen(false);
  };
  const openLinks = () => {
    setBotPage(null);
    setMemory(null);
    setNotesOpen(false);
    setSettingsOpen(false);
    setCreating(false);
    setLinksOpen(true);
    closeSearch();
    if (narrow) setListShown(false);
  };
  const closeLinks = (showRing: boolean) => {
    linksReturn.current = showRing;
    closeSearch();
    setListShown(true);
    setLinksOpen(false);
  };
  const openNotes = () => {
    setBotPage(null);
    setMemory(null);
    setSettingsOpen(false);
    setCreating(false);
    setNotesOpen(true);
    setLinksOpen(false);
    closeSearch();
    if (narrow) setListShown(false);
  };
  const closeNotes = (showRing: boolean) => {
    notesReturn.current = showRing;
    closeSearch();
    setListShown(true);
    setNotesOpen(false);
  };
  /** `show`: the memory the page opens at */
  const openMemory = (folder: string | null, chat?: string, bot?: string, from?: string, show?: string) => {
    setToRules(false);
    setBotPage(null);
    setNotesOpen(false);
    setLinksOpen(false);
    setSettingsOpen(false);
    setCreating(false);
    const own = ownBots(listingRef.current).find((b) => b.id === bot);
    setMemory({ folder, chat, bot: own && { id: own.id, name: own.name }, from, show });
    closeSearch();
    if (narrow) setListShown(false);
  };
  const returnToMemoryIcon = (showRing: boolean) => {
    memoryReturn.current = showRing;
    closeSearch();
    setListShown(true);
  };
  const closeMemory = (showRing: boolean) => {
    if (memory?.from !== undefined) {
      closeSearch();
      setBotReturn(showRing);
      setBotPage(memory.from);
    } else returnToMemoryIcon(showRing);
    setMemory(null);
  };
  /** S36: "Open rules" opened the settings page: it lands on Rules. Any other way in leaves it as it was */
  const [toRules, setToRules] = useState(false);
  const openBotSettings = (id: string, rules = false) => {
    setToRules(rules);
    setMemory(null);
    setNotesOpen(false);
    setLinksOpen(false);
    setSettingsOpen(false);
    setCreating(false);
    setPanel(false);
    setBotReturn(undefined);
    setBotPage(id);
    loadBots(); // S35: a chat opened since the last read may have made the bot's folder
    closeSearch();
    if (narrow) setListShown(false);
  };
  const focusBotRow = (id: string, showRing: boolean) => {
    const row = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-bot]") ?? [])].find((e) => e.dataset.bot === id);
    if (row) focusWithDeferredRing(row, { showRing, preventScroll: false });
  };
  const closeBotPage = (showRing: boolean) => leaving(() => {
    const id = botPageRef.current!;
    closeSearch();
    flushSync(() => {
      setListShown(true);
      setBotPage(null);
    });
    focusBotRow(id, showRing);
  });
  /** The list button in the open chat's header */
  const toggleRef = useRef<HTMLButtonElement>(null);
  /** The list was hidden while focus was in it: focus goes to the list button once it is drawn */
  const refocus = useRef(false);
  /** Hides the list (◫, ⌘\, Esc on the drawer). Focus in the list would else fall to the page: it moves to the list
   *  button, which opens the list again */
  const hideList = () => {
    if (listRef.current?.contains(document.activeElement)) refocus.current = true; // focus elsewhere (the box) stays
    setListShown(false);
    remember(false);
  };
  const hideRef = useRef(hideList);
  hideRef.current = hideList;
  const rememberRef = useRef(remember);
  rememberRef.current = remember;
  // S9 search (logic in search.ts; the field's place and look wait for the owner's mock)
  const [query, setQuery] = useState("");
  const queryRef = useRef(query);
  queryRef.current = query;
  /** Loading the rest of the list for a search failed (cleared by Try again, or by clearing the field) */
  const [searchFailed, setSearchFailed] = useState(false);
  const searchRef = useRef<HTMLInputElement>(null);
  /** ⌘F asked for the field: it is focused once the list is drawn */
  const wantField = useRef(false);
  const [, setFindTick] = useState(0);
  /** A page after the first is on its way (the search's or Show older chats): only one at a time */
  const pageBusy = useRef(false);
  /** Bumped when the first page loads again: a later page asked for before it is dropped */
  const listGen = useRef(0);
  /** Bumped when the field is cleared: a search's page that fails marks only the search that asked for it (Tester, #61) */
  const searchGen = useRef(0);
  /** A page after the first settled: the search asks for its next page again (pageBusy is a ref, not state) */
  const [, setPageDone] = useState(0);
  /** S10: saved folder chats (and saved Claude chats) not placed in the list yet (older than the last loaded page), and
   *  whether the Codex text-only list has every page; `foldersShort`: listing them ran out of time or failed */
  const foldersLeft = useRef<ChatRow[]>([]);
  const listComplete = useRef(false);
  const foldersAsked = useRef<"no" | "asked" | "done">("no");
  const listsGen = useRef(0);
  const [foldersShort, setFoldersShort] = useState(false);
  /** The folder chats were asked for and have not come yet: a search does not say "No chats match" before (Tester, #76) */
  const [foldersPending, setFoldersPending] = useState(false);
  const placeFolders = () => {
    if (foldersLeft.current.length === 0) return;
    setRows((rs) => {
      const placed = placeFolderChats(rs, foldersLeft.current, listComplete.current);
      foldersLeft.current = placed.left;
      return placed.rows;
    });
  };
  /** S10: the app's saved folder chats join the list (once; again on Try again if it failed) */
  const loadFolders = () => {
    if (foldersAsked.current !== "no") return;
    foldersAsked.current = "asked";
    setFoldersPending(true);
    const gen = listsGen.current;
    api.invoke<FolderList>("chat_folders").then(
      (list) => {
        if (gen !== listsGen.current) return;
        foldersAsked.current = list?.partial === true ? "no" : "done"; // partial: Try again asks for all of them again
        // merged with what an earlier, partial answer found: a retry that finds less forgets none (Tester T3); rows
        // already in the list are skipped
        const got = (Array.isArray(list?.chats) ? list.chats : [])
          .filter((r) => !hiddenActive.current.has(r.chat))
          .map((r) => ({ ...r, title: renamed.current.get(r.chat) ?? r.title }));
        const fresh = new Set(got.map((f) => f.chat));
        foldersLeft.current = [...foldersLeft.current.filter((f) => !fresh.has(f.chat)), ...got];
        setFoldersShort(list?.partial === true);
        setFoldersPending(false);
        placeFolders();
      },
      (e: ErrorPayload) => {
        if (gen !== listsGen.current) return;
        foldersAsked.current = "no";
        setFoldersPending(false);
        if (e?.kind !== "unsafe") setFoldersShort(true); // `unsafe`: no folder chats on this system
      },
    );
  };
  /** The note's Try again: the folder chats are asked for again, the text-only list stays */
  const retryFolders = () => {
    setFoldersShort(false);
    loadFolders();
  };

  /** I36: a bot file was refused, or fixed: which chats Rust lists changed, so every list is read again and no old row
   *  stays (a hidden chat would still show; a chat read with no bot would stay Default's) */
  const reloadLists = () => {
    setRows([]);
    setAsked({});
    setArchives([]);
    archiveEdits.current.clear();
    archiveRequest.current++;
    archiveStarted.current = false;
    setArchiveState("loading");
    listsGen.current++;
    foldersAsked.current = "no";
    foldersLeft.current = [];
    setNext(null);
    loadList();
  };
  const latestReload = useRef(reloadLists);
  latestReload.current = reloadLists;

  /** A pane's id for marks and rows: its chat once known */
  const idOf = (p: Pane) => p.chat ?? p.key;
  const paneOf = (key: string) => panesRef.current.find((p) => p.key === key);

  /** The first page (no cursor), or the page at `cursor`. A later page that fails while a search is open shows the
   *  search's fail line, whose Try again asks for that page again; a search's page that fails after its search was
   *  cleared marks nothing (the next search asks again); Show older chats failing with no search open is the list's */
  const loadList = useCallback(
    (cursor?: string, search = false) => {
      if (cursor && pageBusy.current) return;
      if (cursor) pageBusy.current = true;
      else {
        setListState("loading");
        loadFolders();
      }
      const gen = cursor ? listGen.current : ++listGen.current;
      const asked = searchGen.current;
      const settled = () => {
        if (!cursor) return;
        pageBusy.current = false;
        setPageDone((n) => n + 1);
      };
      api.invoke<{ chats: ChatRow[]; next: string | null }>("chat_list", cursor ? { cursor } : {}).then(
        (page) => {
          settled();
          if (gen !== listGen.current) return;
          const got = page.chats
            .filter((r) => !hiddenActive.current.has(r.chat))
            .map((r) => ({ ...r, title: renamed.current.get(r.chat) ?? r.title }));
          // the first page also holds every saved Claude chat, whatever its age: each waits for its place by time
          const claude = got.filter((r) => r.engine === "claude");
          const seenNow = new Set(claude.map((r) => r.chat));
          foldersLeft.current = [...foldersLeft.current.filter((r) => !seenNow.has(r.chat)), ...claude];
          setRows((rs) => {
            const have = new Set(rs.map((r) => r.chat));
            return [...rs, ...got.filter((r) => r.engine !== "claude" && !have.has(r.chat))];
          });
          setNext(page.next ?? null);
          listComplete.current = (page.next ?? null) === null;
          placeFolders(); // after this page: the folder chats that belong in it
          setListState("ok");
        },
        (e: ErrorPayload) => {
          settled();
          if (gen !== listGen.current) return;
          const searching = searchKey(queryRef.current) !== "";
          if (cursor && searching && (!search || asked === searchGen.current)) setSearchFailed(true);
          else if (!search) setListState(e ?? { kind: "internal", message: "" });
        },
      );
    },
    [api],
  );

  /** At ≤ 560 px: closes the drawer before the next line runs, so the chat behind it is no longer inert and its box can
   *  take focus at once (a focus() on an inert box does nothing) */
  const closeDrawerNow = () => {
    if (narrow) flushSync(() => setListShown(false));
  };
  /** Focus for the open chat once the drawer is gone, never the page: its box; while the box is off (the chat is still
   *  opening, or it could not open) its error's action (Try again), else the list button (Tester, #60) */
  const focusPane = () => {
    const pane = shellRef.current?.querySelector<HTMLElement>("section.pane:not([hidden])");
    const ways = [pane?.querySelector("textarea"), pane?.querySelector(".err button.act"), pane?.querySelector("header .list-toggle"), pane?.querySelector(".bot-chats-btn")];
    ways.find((el): el is HTMLTextAreaElement | HTMLButtonElement => !!el && !(el as HTMLButtonElement).disabled)?.focus();
  };
  /** The row of a chat the screen knows: listed, archived, a bot's page of chats, or a bot's newest */
  const knownRow = (chat: string): ChatRow | undefined =>
    rows.find((r) => r.chat === chat) ?? archives.find((r) => r.chat === chat)
    ?? Object.values(asked).flatMap((a) => a.rows).find((r) => r.chat === chat)
    ?? listing?.bots.find((b) => b.latest?.chat === chat)?.latest;
  /** Opens `chat` (a row) or a new chat (`null`) of `botId`, else of the open chat's bot */
  const show = (chat: string | null, title?: string, keepDrawer = false, botId?: string) => {
    if (!keepDrawer) { setMemory(null); setNotesOpen(false); setLinksOpen(false); setSettingsOpen(false); setCreating(false); setBotPage(null); setPanel(false); }
    let list = panesRef.current;
    const current = list.find((p) => p.key === open);
    const row = chat === null ? undefined : knownRow(chat);
    // I46: a refused assign.json hides whose chats are whose, but the open chat knows its bot: ask for that bot (Rust
    // refuses it), never make the new chat Default's
    const own = chat === null && allChats ? current?.bot : undefined;
    const asked = chat !== null ? botFor(row ?? {}) : own ?? botId ?? (current ? botFor(current) : DEFAULT_BOT);
    // a bot being deleted takes no new chat: New chat is Default's then
    const bot = chat === null && listingRef.current?.bots.find((b) => b.id === asked)?.deleting ? DEFAULT_BOT : asked;
    // one new chat Codex has not saved at a time for each bot (S9, Engineering Lead): New chat or ⌘N goes back to it
    const unsaved = list.find((p) => !p.saved && p.opening === undefined && botFor(p) === bot);
    const resetClaude = chat === null && bot === DEFAULT_BOT && unsaved && !unsaved.sent && (unsaved.claude || unsaved.claudeSetup);
    const target = chat === null ? (resetClaude ? undefined : unsaved) : list.find((p) => p.chat === chat);
    if (chat === null && target?.key === open) {
      // picking the open chat's row closes the drawer and changes nothing else; focus goes to its box, never to the
      // page (a mouse press on a row moves focus off the box in WebKit; Tester, #61)
      closeDrawerNow();
      focusPane();
      return;
    }
    const now = performance.now() + list.length; // strictly later than any earlier use
    // an unsent new chat goes away when you leave it (Codex never saved it)
    const leaving = list.find((p) => p.key === open);
    if (leaving && leaving !== target && !leaving.sent && !leaving.waiting && leaving.opening === undefined && phases[leaving.key] !== "working") {
      list = list.filter((p) => p !== leaving);
      drop(leaving);
    }
    let key: string;
    if (target) {
      key = target.key;
      list = list.map((p) => (p === target ? { ...p, used: now, keepListFocus: keepDrawer } : p));
    } else {
      key = chat ?? `new-${++newCount.current}`;
      const pane: Pane = { key, chat, claude: row?.engine === "claude", bot: bot === DEFAULT_BOT ? undefined : bot, opening: chat === null ? undefined : (title ?? ""), folder: resetClaude ? null : undefined, draft: chat === null ? "" : (drafts.current.get(chat) ?? ""), sent: false, saved: chat !== null, used: now, keepListFocus: keepDrawer };
      list = [...list, pane];
      if (chat !== null) chatOfKey.current.set(key, chat);
      list = trim(list, key);
    }
    panesRef.current = list; // read at once by `made` and the next `show`, also before React renders (same batch)
    setPanes(list);
    setOpen(key);
    const id = target ? idOf(target) : (chat ?? key);
    setSeen((s) => ({ ...s, [id]: endings[id]?.seq ?? 0 }));
    if (target?.key !== open) {
      if (narrow && !keepDrawer) setListShown(false);
      return;
    }
    // the open saved chat again (its row, or Enter in the search field): nothing changes but where focus is; it goes to
    // its box, never to the page (at 420 the row it was on goes with the drawer; Engineering Lead, #61 follow-up)
    closeDrawerNow();
    focusPane();
  };
  const latest = useRef(show);
  latest.current = show;

  const loadArchives = useCallback(() => {
    archiveStarted.current = true;
    const request = ++archiveRequest.current;
    setArchiveState("loading");
    archivedChats(api).then(({ rows: loaded, partial }) => {
      if (request !== archiveRequest.current) return;
      setArchives((previous) => {
        const byId = new Map((partial ? previous : []).map((r) => [r.chat, r]));
        for (const row of loaded) byId.set(row.chat, row);
        for (const [chat, row] of archiveEdits.current) {
          if (row) byId.set(chat, row);
          else byId.delete(chat);
        }
        return [...byId.values()].sort((a, b) => b.updatedAt - a.updatedAt);
      });
      setArchiveState(partial ? "partial" : "ready");
    }, () => {
      if (request === archiveRequest.current) setArchiveState("partial");
    });
  }, [api]);

  useEffect(() => {
    if (listState === "ok" && !foldersPending && !archiveStarted.current) loadArchives();
  }, [foldersPending, listState, loadArchives]);
  useEffect(() => () => { archiveRequest.current++; archiveStarted.current = false; }, [api]);

  const editChat = async (row: ChatRow, action: EditChat, archived: boolean) => {
    setDeleteNote(false);
    const args = { chat: row.chat };
    if (action.kind === "rename") {
      const title = await api.invoke<string>("chat_rename", { ...args, name: action.name });
      renamed.current.set(row.chat, title);
      setRows((list) => list.map((r) => r.chat === row.chat ? { ...r, title } : r));
      patchAsked((list) => list.map((r) => r.chat === row.chat ? { ...r, title } : r));
      if (hasBots) loadBots();
      return;
    }
    try {
      await api.invoke(`chat_${action.kind}`, action.kind === "delete" ? { ...args, archived } : args);
    } catch (e) {
      // S18 L4 (I7): Rust removed the chat here, but Codex did not list a part of it: the chat goes, and the list says so
      if (action.kind !== "delete" || (e as ErrorPayload | null)?.kind !== "not_listed") throw e;
      setDeleteNote(true);
    }
    if (archiveViewRef.current === archived) {
      const drawer = shellRef.current?.querySelector<HTMLElement>(".chats-of");
      const inPanel = !!drawer?.contains(document.activeElement);
      const buttons = [...((inPanel ? drawer : listRef.current)?.querySelectorAll<HTMLElement>("[data-managed-chat]") ?? [])];
      const index = buttons.findIndex((b) => b.dataset.managedChat === row.chat);
      const focused = document.activeElement;
      if (focused instanceof HTMLElement && buttons[index]?.contains(focused)) {
        neighbor.current = {
          chat: (buttons[index + 1] ?? buttons[index - 1])?.dataset.managedChat,
          archived,
          showRing: focused.dataset.ring !== "off",
          inPanel,
        };
      }
    }
    if (action.kind === "unarchive") {
      hiddenActive.current.delete(row.chat);
      setRows((list) => [...list.filter((r) => r.chat !== row.chat), row].sort((a, b) => b.updatedAt - a.updatedAt));
    } else {
      hiddenActive.current.add(row.chat);
      foldersLeft.current = foldersLeft.current.filter((r) => r.chat !== row.chat);
      setRows((list) => list.filter((r) => r.chat !== row.chat));
      patchAsked((list) => list.filter((r) => r.chat !== row.chat));
      const pane = panesRef.current.find((p) => p.chat === row.chat);
      if (pane) {
        gone.current.add(pane.key);
        released.current.add(pane.key); // Rust already released it
        if (action.kind === "delete") chatOfKey.current.delete(pane.key);
        sentText.current.delete(pane.key);
        const list = panesRef.current.filter((p) => p !== pane);
        panesRef.current = list;
        setPanes(list);
        if (openRef.current === pane.key) latest.current(null, undefined, true, botFor(pane));
      }
      if (action.kind === "delete") drafts.current.delete(row.chat);
    }
    archiveEdits.current.set(row.chat, action.kind === "archive" ? row : null);
    setArchives((list) => {
      const remaining = list.filter((r) => r.chat !== row.chat);
      return action.kind === "archive" ? [...remaining, row].sort((a, b) => b.updatedAt - a.updatedAt) : remaining;
    });
    if (hasBots) loadBots();
  };
  const patchAsked = (change: (rows: ChatRow[]) => ChatRow[]) =>
    setAsked((all) => Object.fromEntries(Object.entries(all).map(([bot, a]) => {
      const rows = change(a.rows);
      return [bot, { ...a, rows, total: a.total - (a.rows.length - rows.length) }];
    })));

  useLayoutEffect(() => {
    const target = neighbor.current;
    if (!target) return;
    neighbor.current = null;
    const list = target.inPanel ? shellRef.current?.querySelector<HTMLElement>(".chats-of") : listRef.current;
    const row = [...(list?.querySelectorAll<HTMLElement>("[data-managed-chat]") ?? [])]
      .find((item) => item.dataset.managedChat === target.chat);
    // no chat left beside it: the panel's New chat (archived: its way back), or the search field
    const button = row?.querySelector<HTMLElement>(".row") ?? list?.querySelector<HTMLElement>(target.inPanel ? ":scope > .row" : "input[type=search]");
    if (button) focusWithDeferredRing(button, { preventScroll: false, showRing: target.showRing });
  }, [rows, archives]);

  /** `bot_list` again: at launch, when a reply ends and when the list changes, never for each piece of a reply. The
   *  chat on screen is read, and a running one is not unread yet, so Rust is told before it counts. */
  const loadBots = useCallback((ended?: string) => {
    const mine = ++botGen.current;
    const read = new Set(panesRef.current.flatMap((p) => (p.saved && p.chat && p.chat !== ended && phasesRef.current[p.key] === "working" ? [p.chat] : [])));
    if (onScreenRef.current) read.add(onScreenRef.current);
    const marks = ownBots(listingRef.current).length > 0 ? [...read] : [];
    return Promise.allSettled(marks.map((chat) => api.invoke("bot_seen", { chat })))
      .then(() => api.invoke<BotListing>("bot_list"))
      .then((l) => {
        if (mine !== botGen.current || !appMounted.current || !Array.isArray(l?.bots)) return false;
        if (listingRef.current && listingRef.current.unsafe !== l.unsafe) latestReload.current();
        listingRef.current = l;
        setListing(l);
        setListFailed(false);
        return true;
      }, () => { if (mine === botGen.current && appMounted.current) setListFailed(true); return false; });
  }, [api]);
  const pin = (bot: string, pinned: boolean) => api.invoke<string[]>("bot_pin", { bot, pinned }).then(
    (pins) => {
      if (Array.isArray(pins)) setListing((l) => l && { ...l, pins });
      return true;
    },
    () => {
      void loadBots();
      return false;
    },
  );
  /** `bot_save` answered: the row follows at once, then Rust's list */
  const onBotSaved = (made: Bot) => {
    setListing((l) => l && { ...l, bots: l.bots.map((b) => (b.id === made.id ? { ...made, latest: b.latest, chats: b.chats, unread: b.unread } : b)) });
    void loadBots();
  };
  /** The panes of a bot being deleted go: Rust has closed their sessions, and it takes no more messages */
  const dropBotPanes = (bot: string) => {
    const mine = panesRef.current.filter((p) => p.bot === bot);
    if (mine.length === 0) return;
    for (const pane of mine) {
      gone.current.add(pane.key);
      released.current.add(pane.key);
      chatOfKey.current.delete(pane.key);
      sentText.current.delete(pane.key);
      if (pane.chat) drafts.current.delete(pane.chat);
    }
    panesRef.current = panesRef.current.filter((p) => p.bot !== bot);
    setPanes(panesRef.current);
    if (mine.some((p) => p.key === openRef.current)) latest.current(null, undefined, true, DEFAULT_BOT);
  };
  const deleteBot = (bot: string) => {
    setDeletions((all) => ({ ...all, [bot]: { busy: true, codex: all[bot]?.codex } }));
    api.invoke<{ deleted: boolean; chatsLeft: number; why: string[] }>("bot_delete", { bot }).then(
      (r) => {
        dropBotPanes(bot);
        if (!r.deleted) {
          // once said, the Codex line stays until the delete is finished (I71, I77)
          setDeletions((all) => ({ ...all, [bot]: { left: r.chatsLeft, why: r.why, codex: all[bot]?.codex || r.why.includes("not_listed") } }));
          latestReload.current(); // some of its chats are gone
          void loadBots();
          return;
        }
        const onPage = botPageRef.current === bot;
        flushSync(() => {
          setDeletions(({ [bot]: _, ...rest }) => rest);
          setListing((l) => l && { ...l, bots: l.bots.filter((b) => b.id !== bot), pins: l.pins.filter((p) => p !== bot) });
          listingRef.current = listingRef.current && { ...listingRef.current, bots: listingRef.current.bots.filter((b) => b.id !== bot) };
          if (onPage) {
            setBotPage(null);
            setListShown(true);
          }
        });
        latestReload.current();
        void loadBots();
        if (!onPage) return;
        latest.current(null, undefined, true, DEFAULT_BOT);
        focusBotRow(DEFAULT_BOT, false);
      },
      // nothing changed, or it stopped half way: the list says which (the bot's "deleting" mark), if it can be read
      () => void loadBots().then((checked) => setDeletions((all) => ({ ...all, [bot]: { failed: true, checked, codex: all[bot]?.codex } }))),
    );
  };
  /** One folder change. The list moves when Rust has written it; a refusal leaves it as it was, and `BotList` says so */
  const editFolders = (edit: FolderEdit) => api.invoke<Folder[]>("bot_folder", { edit }).then(
    (folders) => {
      setListing((l) => l && { ...l, folders });
      loadBots(); // a `bot_list` asked for before the change does not put it back
      return folders;
    },
    (e) => {
      loadBots();
      throw e;
    },
  );
  /** Folded at once and written behind: a failed write keeps it folded for this session, with no notice */
  const fold = (id: string, closed: boolean) => {
    if (closedFolders.includes(id) === closed) return;
    setFolded((all) => ({ ...all, [id]: closed }));
    if (id) void api.invoke("bot_folder", { edit: { do: "fold", folder: id, closed } }).catch(() => {}); // "": Unassigned is not in the file
  };
  /** A page of one bot's chats, older than the list's first page too */
  const loadChats = (bot: string, cursor?: string) => {
    if (allChats) return; // Rust can't say whose a chat is
    if (cursor) setAsked((all) => (all[bot] ? { ...all, [bot]: { ...all[bot], busy: true } } : all));
    const gen = listsGen.current; // I48: an answer asked for before the lists were read again is dropped
    api.invoke<{ chats: ChatRow[]; next: string | null; total: number }>("bot_chats", { bot, ...(cursor && { cursor }) }).then(
      (page) => {
        if (gen !== listsGen.current || !Array.isArray(page?.chats)) return;
        const got = page.chats.map((r) => ({ ...r, title: renamed.current.get(r.chat) ?? r.title }));
        setAsked((all) => ({ ...all, [bot]: { rows: cursor ? [...(all[bot]?.rows ?? []), ...got] : got, next: page.next ?? null, total: page.total } }));
      },
      () => cursor && setAsked((all) => (all[bot] ? { ...all, [bot]: { ...all[bot], busy: false } } : all)),
    );
  };
  /** Every chat of a bot the screen knows, newest first */
  const chatsOf = (bot: string) => {
    const latest = listing?.bots.find((b) => b.id === bot)?.latest;
    return botChats([...(latest ? [latest] : []), ...(asked[bot]?.rows ?? [])], rows.filter((r) => botFor(r) === bot), hiddenActive.current);
  };

  /** Pane keys Codex was told to let go of (unloaded while hidden and idle, or dropped by the cap) */
  const released = useRef(new Set<string>());
  /** Pane keys taken off the screen: a `chat_new` that answers for one later is released at once */
  const gone = useRef(new Set<string>());
  /** A pane leaves the screen: Codex lets its chat go, once. Its chat id is read from refs, not from the rendered
   *  pane, so a `chat_new` that answered in the same React batch is still released (Tester, #53 round 2). */
  const drop = (p: Pane) => {
    gone.current.add(p.key);
    const chat = p.chat ?? chatOfKey.current.get(p.key);
    if (chat !== undefined && !released.current.has(p.key)) api.invoke("chat_release", { chat }).catch(() => {});
    if (chat !== undefined) released.current.add(p.key);
  };
  /** The cap: while more than MAX_PANES, drop the least recently opened quiet chat that is not `keep` */
  const trim = (list: Pane[], keep: string | null) => {
    while (list.length > maxPanes) {
      const old = list.filter((p) => p.key !== keep && p.saved && quiet[p.key] === true).sort((a, b) => a.used - b.used)[0];
      if (!old) break; // every other chat still has work or text in flight: it goes once one is quiet
      list = list.filter((p) => p !== old);
      drop(old);
    }
    return list;
  };
  // A chat became quiet while there were too many (they were all busy when the last one opened): drop one now
  useEffect(() => {
    if (panes.length <= maxPanes) return;
    const trimmed = trim(panes, open);
    if (trimmed.length < panes.length) setPanes(trimmed);
  });
  // Unloading (story: "a chat is closed in Codex when it is idle and not open"): a hidden chat that is idle is
  // released once; the screen keeps its turns and box text, and its next send opens it in Codex again. Its pane is told
  // (`released`): its suggestion cards close, as Rust drops them (S11)
  // a Claude chat only once it is saved: before that it could not be opened again
  const letGo = (p: Pane) => (!p.claude || p.saved) && p.key !== open && idle[p.key] === true && p.chat !== null;
  useEffect(() => {
    for (const p of panes) {
      const off = letGo(p);
      if (off && !released.current.has(p.key)) {
        released.current.add(p.key);
        api.invoke("chat_release", { chat: p.chat }).catch(() => {});
      } else if (!off) released.current.delete(p.key);
    }
  });

  // Launch: the list, Claude availability (when allowed), and a new empty chat (decision 3: nothing is resumed)
  useEffect(() => {
    appMounted.current = true;
    loadList();
    loadBots();
    refreshClaudeStatus(false);
    latest.current(null);
    const onHide = () => api.invoke("chat_close").catch(() => {});
    window.addEventListener("pagehide", onHide);
    return () => {
      appMounted.current = false;
      window.removeEventListener("pagehide", onHide);
    };
  }, [api, loadList, loadBots, refreshClaudeStatus]);

  useEffect(() => {
    if (!narrowQuery) return;
    const onChange = () => {
      setNarrow(narrowQuery.matches);
      setListShown(!narrowQuery.matches && listPref.current);
    };
    narrowQuery.addEventListener("change", onChange);
    return () => narrowQuery.removeEventListener("change", onChange);
  }, [narrowQuery]);

  // ⌘N new chat, ⌘\ the list. Esc closes the drawer only, before the chat sees it (capture), so one Esc never also stops.
  useEffect(() => {
    const onKey = (e: KeyboardEvent) => {
      if (e.target instanceof Element && e.target.closest("[data-chat-action]")) return;
      const mod = e.metaKey || e.ctrlKey;
      if (mod && !e.shiftKey && !e.altKey && (e.key === "n" || e.key === "N")) {
        e.preventDefault();
        setArchiveView(false);
        leavingRef.current(() => latest.current(null));
      } else if (mod && !e.shiftKey && !e.altKey && (e.key === "f" || e.key === "F")) {
        // the search field: the list is shown first (the drawer opens at ≤ 560 px); in the field, the field selects
        e.preventDefault();
        setArchiveView(false);
        wantField.current = true;
        setListShown(true);
        setFindTick((t) => t + 1);
      } else if (mod && e.key === "\\") {
        e.preventDefault();
        if (shownRef.current) hideRef.current();
        else (setListShown(true), rememberRef.current(true));
      }
    };
    const onEsc = (e: KeyboardEvent) => {
      if (e.target instanceof Element && e.target.closest("[data-chat-action]")) return;
      if (e.target === searchRef.current && searchRef.current !== null) return; // the field's own Esc (S9)
      if (document.querySelector(".bot-list[data-dragging]")) return; // S33: Esc ends the drag, not the drawer
      if (e.key === "Escape" && narrowRef.current && shownRef.current) {
        e.preventDefault();
        e.stopPropagation();
        hideRef.current();
      }
    };
    window.addEventListener("keydown", onKey);
    window.addEventListener("keydown", onEsc, true);
    return () => {
      window.removeEventListener("keydown", onKey);
      window.removeEventListener("keydown", onEsc, true);
    };
  }, []);
  const narrowRef = useRef(narrow);
  narrowRef.current = narrow;
  const shownRef = useRef(listShown);
  shownRef.current = listShown;

  // Drawing the open chat after a new ending: it was seen (the only place, with `show`, that reads `open`)
  const openId = (() => {
    if (page) return null;
    const p = panes.find((x) => x.key === open);
    return p ? idOf(p) : null;
  })();
  useLayoutEffect(() => {
    if (openId === null) return;
    const e = endings[openId];
    if (e && e.seq > (seen[openId] ?? 0)) setSeen((s) => ({ ...s, [openId]: e.seq }));
  }, [openId, endings, seen]);

  // S33 unread: a saved chat is read when it comes on screen and when it leaves. Not before the first bot (I35)
  const onScreen = openId !== null && hasBots && panes.some((p) => p.key === open && p.saved) ? openId : null;
  onScreenRef.current = onScreen;
  useEffect(() => {
    if (onScreen === null) return;
    const read = () => void api.invoke("bot_seen", { chat: onScreen }).catch(() => {});
    const bot = botFor(knownRow(onScreen) ?? {});
    if (listingRef.current?.bots.find((b) => b.id === bot)?.unread) loadBots(); // tells Rust first, then counts again
    else read();
    return () => {
      if (!hiddenActive.current.has(onScreen)) read();
    };
  }, [api, onScreen, loadBots]); // eslint-disable-line react-hooks/exhaustive-deps -- once per chat on screen

  // The list was hidden from inside it: focus on the list button
  useEffect(() => {
    if (listShown || !refocus.current) return;
    refocus.current = false;
    toggleRef.current?.focus();
  }, [listShown]);

  // On ordinary drawer opens use the active row.
  useEffect(() => {
    if (!narrow || !listShown || memoryReturn.current !== null || notesReturn.current !== null || linksReturn.current !== null || settingsReturn.current !== null || createReturn.current !== null) return;
    const nav = listRef.current;
    const target = nav?.querySelector<HTMLElement>(page ? "[aria-current='page']" : "[aria-current='true']")
      ?? nav?.querySelector<HTMLElement>(".bot-row, .bot-tile") ?? nav?.querySelector<HTMLElement>("button");
    if (target) {
      if (page) return focusWithDeferredRing(target);
      target.focus();
    }
  }, [page, narrow, listShown]);

  // Back from a page: focus on what opened it, once the list is drawn
  useEffect(() => {
    if (!listShown || memoryReturn.current === null || !memoryButton.current) return;
    const showRing = memoryReturn.current;
    memoryReturn.current = null;
    return focusWithDeferredRing(memoryButton.current, { showRing });
  }, [memory, listShown]);
  useEffect(() => {
    if (!listShown || notesReturn.current === null || !notesButton.current) return;
    const showRing = notesReturn.current;
    notesReturn.current = null;
    return focusWithDeferredRing(notesButton.current, { showRing });
  }, [notesOpen, listShown]);
  useEffect(() => {
    if (!listShown || linksReturn.current === null || !linksButton.current) return;
    const showRing = linksReturn.current;
    linksReturn.current = null;
    return focusWithDeferredRing(linksButton.current, { showRing });
  }, [linksOpen, listShown]);
  useEffect(() => {
    if (!listShown || settingsReturn.current === null || !settingsButton.current) return;
    const showRing = settingsReturn.current;
    settingsReturn.current = null;
    return focusWithDeferredRing(settingsButton.current, { showRing });
  }, [settingsOpen, listShown]);
  useEffect(() => {
    const plus = listRef.current?.querySelector<HTMLElement>(`.bots-top [aria-label="${B.newBot}"]`);
    if (!listShown || creating || createReturn.current === null || !plus) return;
    const showRing = createReturn.current;
    createReturn.current = null;
    return focusWithDeferredRing(plus, { showRing });
  }, [creating, listShown]);

  // ⌘F: the field, once the list is drawn (after the drawer's own focus above)
  useEffect(() => {
    if (wantField.current && searchRef.current) {
      wantField.current = false;
      searchRef.current.focus();
    }
  });

  // Searching: the rest of the list loads, a page at a time, while the field has text (story "What it searches")
  // S10: while the folder chats have not come, not every chat is known yet ("more"; wantsPage asks for no page then)
  const paging: Paging = searchFailed ? "failed" : listState === "ok" && next === null && !foldersPending ? "all" : "more";
  useEffect(() => {
    // no page while the folder chats are asked for: the search waits for them first (Tester T3)
    if (listState === "ok" && !foldersPending && wantsPage(query, next, paging, pageBusy.current)) loadList(next!, true);
  });

  /** Hooks of one pane. They change state by the pane's key and never read `open`. */
  const hooksFor = (key: string) => ({
    onPhase: (p: Phase) => {
      // Codex came back (Restart Codex in any chat): a list that failed is asked for again, once per start
      if (p === "ready" && phasesRef.current[key] === "starting" && typeof listState === "object") loadList();
      phasesRef.current = { ...phasesRef.current, [key]: p };
      setPhases((ps) => ({ ...ps, [key]: p }));
    },
    onFolder: (folder: string | null) => setPane(key, { folder }),
    onWaiting: (waiting: boolean) => setPane(key, { waiting }),
    onClaudeSetup: (claudeSetup: boolean) => setPane(key, { claudeSetup }),
    onEngine: () => {
      const chat = paneOf(key)?.chat;
      if (chat) setRows((rs) => rs.map((r) => (r.chat === chat ? { ...r, now: "claude" as const } : r)));
    },
    onQuiet: (q: boolean) => setQuiet((qs) => ({ ...qs, [key]: q })),
    onIdle: (q: boolean) => setIdle((qs) => ({ ...qs, [key]: q })),
    onStopping: (q: boolean) => setHalting((qs) => ({ ...qs, [key]: q })),
    onAsking: (q: boolean) => setAsking((qs) => ({ ...qs, [key]: q })),
    onEnding: (kind: "done" | "error") => {
      const pane = paneOf(key);
      const id = pane ? idOf(pane) : key;
      const s = ++seq.current;
      setEndings((es) => ({ ...es, [id]: { kind, seq: s } }));
      if (kind === "done") bump(id);
      if (hasBots) loadBots(id);
    },
    onSent: (text: string) => {
      const pane = paneOf(key);
      if (!pane || pane.chat === null) return;
      const chat = pane.chat;
      if (!pane.saved) sentText.current.set(key, text); // the latest send names the row (an earlier one may be not_sent)
      if (!pane.sent) setPane(key, { sent: true });
      bump(chat);
    },
    onSaved: () => {
      const pane = paneOf(key);
      if (!pane || pane.chat === null || pane.saved) return;
      const chat = pane.chat;
      const title = titleOf(sentText.current.get(key) ?? "");
      if (pane.claude && !title) return;
      sentText.current.delete(key);
      setPane(key, { saved: true });
      setRows((rs) => (rs.some((r) => r.chat === chat) ? touch(rs, chat) : [{ chat, title, createdAt: nowSec(), updatedAt: nowSec(), ...(pane.claude && { engine: "claude" as const }), ...(pane.bot && { bot: pane.bot }) }, ...rs]));
      if (hasBots) loadBots();
    },
    onKeep: (draft: string) => {
      const chat = chatOfKey.current.get(key);
      if (chat) drafts.current.set(chat, draft);
    },
    onOpenError: (kind: string) => {
      const pane = paneOf(key);
      if (kind === "missing" && pane?.chat) {
        const chat = pane.chat;
        setRows((rs) => rs.filter((r) => r.chat !== chat));
        patchAsked((rs) => rs.filter((r) => r.chat !== chat));
      }
    },
  });
  /** `chat` changed now; one that only a bot's page of chats held joins the list */
  const bump = (chat: string) => {
    const old = knownRow(chat);
    setRows((rs) => (rs.some((r) => r.chat === chat) || !old ? touch(rs, chat) : [{ ...old, updatedAt: nowSec() }, ...rs]));
  };
  /** Changes one pane, also in the ref (read at once by other hooks, before React renders) */
  const setPane = (key: string, change: Partial<Pane>) => {
    panesRef.current = panesRef.current.map((p) => (p.key === key ? { ...p, ...change } : p));
    setPanes((ps) => ps.map((p) => (p.key === key ? { ...p, ...change } : p)));
  };
  // a chat opened while `assign.json` was refused was not told its bot: its row, read again, says it
  useEffect(() => {
    for (const p of panesRef.current) {
      const bot = rows.find((r) => r.chat === p.chat)?.bot;
      if (bot && bot !== DEFAULT_BOT && bot !== p.bot) setPane(p.key, { bot });
    }
  }, [rows]); // eslint-disable-line react-hooks/exhaustive-deps -- reads the panes through their ref
  /** Codex made the pane's chat. `old`: the chat it replaces (S10, a new chat moved to another folder) */
  const made = (key: string, chat: string, old: string | null = null, claude?: boolean) => {
    const prev = chatOfKey.current.get(key);
    chatOfKey.current.set(key, chat);
    if (gone.current.has(key)) {
      // the new chat was left before Codex made it: nothing on screen keeps it, so Codex lets it go (Tester, #53).
      // A moved chat's old one went when the pane went; the new one is another chat and goes too (Tester, #76)
      if (!released.current.has(key) || (prev !== undefined && prev !== chat)) api.invoke("chat_release", { chat }).catch(() => {});
      released.current.add(key);
      return;
    }
    // the old chat goes (only a new chat with nothing sent moves, while open: leaving it drops it, so it is gone above)
    if (old !== null && old !== chat) api.invoke("chat_release", { chat: old }).catch(() => {});
    setPane(key, { chat, claude });
    // I47: a bot the list didn't know (a failed or refused list) has just made a chat: read the list again for its name
    const bot = paneOf(key)?.bot;
    if (bot && (listingRef.current?.unsafe !== undefined || !listingRef.current?.bots.some((b) => b.id === bot))) loadBots();
  };

  // Drawing
  const now = Date.now();
  const openPane = panes.find((p) => p.key === open);
  const curBot = openPane ? botFor(openPane) : DEFAULT_BOT;
  // the new chats Codex has not saved (one for each bot): the current bot's shows its mark on the panel's New chat
  const unsaved = panes.filter((p) => !p.saved && p.opening === undefined);
  const fresh = unsaved.find((p) => botFor(p) === curBot);
  const paneByChat = new Map(panes.flatMap((p) => (p.chat ? [[p.chat, p] as const] : [])));
  const markOf = (id: string): Ending["kind"] | null => {
    const e = endings[id];
    return e && id !== openId && e.seq > (seen[id] ?? 0) ? e.kind : null;
  };
  // the marks that wait: on rows, and on a new chat whose first send failed while hidden (Tester, #53)
  const marked = [
    ...rows.filter((r) => phases[paneByChat.get(r.chat)?.key ?? ""] !== "working").map((r) => markOf(r.chat)),
    ...unsaved.filter((p) => phases[p.key] !== "working").map((p) => markOf(idOf(p))),
  ].filter((m) => m !== null);
  const shownMarks = new Set(marked);
  const freshMark = fresh ? markOf(idOf(fresh)) : null;
  const anyMark = marked.length > 0;
  // the button says which marks wait, as the rows do (● Done, ■ Failed)
  const listLabel =
    T.list.toggle +
    (shownMarks.has("done") && shownMarks.has("error") ? T.list.marksBoth : shownMarks.has("error") ? T.list.marksError : shownMarks.has("done") ? T.list.marksDone : "");
  const found = searchView(rows, query, paging);
  // only groups with a row: a search hides the empty headings
  const dated = (list: ChatRow[], draw: (r: ChatRow) => React.ReactNode) => {
    const groups: [GroupKey, ChatRow[]][] = [];
    for (const r of list) {
      const g = chatGroup(r.updatedAt, now);
      const last = groups.at(-1);
      if (last?.[0] === g) last[1].push(r);
      else groups.push([g, [r]]);
    }
    return groups.map(([g, rs]) => (
      <section key={g} aria-label={T.list.group[g]}>
        <h3 className="group label">{T.list.group[g]}</h3>
        <ul>{rs.map(draw)}</ul>
      </section>
    ));
  };
  const chatRow = (r: ChatRow, archived: boolean, openIt: () => void, owner?: React.ReactNode) => {
    const pane = paneByChat.get(r.chat);
    const working = pane ? phases[pane.key] === "working" : false;
    const end = <RowEnd state={working ? (pane && halting[pane.key] ? "stopping" : "working") : markOf(r.chat)} />;
    return (
      <ManagedChatRow key={`${archived}-${r.chat}`} row={r} archived={archived} selected={!page && !archived && r.chat === openId}
        claude={r.engine === "claude"} now={r.now === "claude"} busy={working} open={openIt} edit={(action) => editChat(r, action, archived)}
        end={archived ? null : owner ? <>{owner}{end}</> : end} />
    );
  };

  // the bots. Before the first one, Default's count is the screen's own marks (Rust is not told what was read, I35)
  const closedFolders = [{ id: "", closed: false }, ...(listing?.folders ?? [])].filter((f) => folded[f.id] ?? f.closed).map((f) => f.id);
  const bots = botRows(listing, (bot) => chatsOf(bot)[0], now, (id) => "busy" in (deletions[id] ?? {})).map((b) => {
    const mine = panes.filter((p) => botFor(p) === b.id);
    const needs = mine.some((p) => asking[p.key]);
    const working = mine.some((p) => phases[p.key] === "working" && !asking[p.key]);
    return { ...b, needs, working, ...(!hasBots && { unread: marked.length }) };
  });
  // M1, I32: a bot not in the list is never called Default: no name until `bot_list` answers, then "Unknown bot"
  const rowOf = (id: string): BotRowData => bots.find((b) => b.id === id)
    ?? (allChats ? bots[0]! : { id, name: listing || listFailed ? B.unknownBot : "", role: "", colour: 8 as BotColour });
  const head = rowOf(curBot);
  const shownSettings = botPage === null ? undefined : shownBots(listing).find((b) => b.id === botPage);
  const botHits = hasBots ? bots.filter((b) => searchKey(`${b.name} ${b.role}`).includes(searchKey(query))) : [];
  /** A bot's row: its newest chat (one it has sent to and Codex has not saved is newer), else a new one */
  const openBot = (id: string) => leaving(() => {
    if (rowOf(id).gone) return openBotSettings(id); // only the delete box is left of it
    const waiting = unsaved.some((p) => p.sent && botFor(p) === id);
    const newest = waiting ? undefined : chatsOf(id)[0];
    setArchiveView(false);
    show(newest?.chat ?? null, newest?.title, false, id);
  });
  /** From the Chats panel: the panel goes, focus goes to the chat */
  const openFromPanel = (close: () => void, chat: string | null, title?: string) => {
    close();
    flushSync(() => show(chat, title, false, curBot));
    focusPane();
  };
  const current = openPane?.chat ? knownRow(openPane.chat) : undefined;
  const own = asked[curBot];
  const panelRows = chatsOf(curBot);
  const count = own?.next ? own.total : Math.max(panelRows.length, !own && next !== null ? (listing?.bots.find((b) => b.id === curBot)?.chats ?? 0) : 0);
  const archivedRows = archives.filter((r) => botFor(r) === curBot);
  const botHead = (
    <BotHead bot={head} title={current ? current.title || T.list.newChat : openPane?.opening ?? null} count={count} shown={panel}
      archived={archiveView} archivedCount={archiveState === "ready" ? archivedRows.length : undefined}
      more={!archiveView && (own ? own.next !== null : next !== null)} busy={own ? own.busy : foldersPending}
      newEnd={fresh && <RowEnd state={phases[fresh.key] === "working" ? (halting[fresh.key] ? "stopping" : "working") : freshMark} />}
      onShow={() => loadChats(curBot)}
      onNew={() => { setArchiveView(false); openFromPanel(() => setPanel(false), null); }}
      onMore={() => (own ? own.next !== null && loadChats(curBot, own.next) : next !== null && !foldersPending && loadList(next))}
      onArchived={(to) => {
        if (to && !archiveStarted.current) loadArchives();
        setArchiveView(to);
      }}>
      {(close) => archiveView ? <>
        {archiveState === "loading" && <p className="list-note">{T.manage.loading}</p>}
        {archiveState === "ready" && archivedRows.length === 0 && <p className="list-note">{T.manage.empty}</p>}
        {archiveState === "partial" && <div className="list-note" role="alert">
          <p>{T.manage.failed}</p><button type="button" className="act" onClick={loadArchives}>{T.error.retry}</button>
        </div>}
        {dated(archivedRows, (r) => chatRow(r, true, () => openFromPanel(close, r.chat, r.title)))}
      </> : <>
        {/* not "No saved chats yet" while some folder chats couldn't be listed (Tester #80) */}
        {listState === "ok" && count === 0 && !foldersShort && !foldersPending && <p className="list-note">{EMPTY_LIST}</p>}
        {dated(panelRows, (r) => chatRow(r, false, () => openFromPanel(close, r.chat, r.title)))}
      </>}
    </BotHead>
  );
  const onCreated = (bot: Bot) => {
    const old = listingRef.current ?? { bots: [], pins: [], hidden: 0, broken: [], partial: false };
    const l = { ...old, bots: [...(old.bots.length > 0 ? old.bots : shownBots(null)), { ...bot, chats: 0, unread: 0 }] };
    flushSync(() => {
      listingRef.current = l;
      setListing(l);
      show(null, undefined, false, bot.id);
    });
    focusPane();
    loadBots();
  };

  /** Ends the search session: the field is empty, or holds only spaces (`text`, kept; the filter trims them: Tester,
   *  #61 round 2). A page of the ended session that fails later marks nothing. */
  const clearSearch = (text = "") => {
    searchGen.current++;
    setQuery(text);
    setSearchFailed(false);
  };
  const closeSearch = () => clearSearch();
  const onFieldKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    const what = fieldKey({ key: e.key, metaKey: e.metaKey, ctrlKey: e.ctrlKey, altKey: e.altKey, shiftKey: e.shiftKey, isComposing: e.nativeEvent.isComposing }, query);
    // every Esc stays in the field, also one with a modifier or an input method's own: it never stops a turn (Tester, #61)
    if (e.key === "Escape") e.stopPropagation();
    if (what === null) return;
    // the field's keys stay in it: an Esc here never reaches the chat (no Stop) nor the drawer's own Esc
    e.preventDefault();
    e.stopPropagation();
    // the first row shown: a bot, or a found chat
    const first = listRef.current?.querySelector<HTMLElement>(".bot-list .bot-row, .bot-list .bot-tile, .bot-list button.row") ?? null;
    if (what === "select") e.currentTarget.select();
    else if (what === "clear") clearSearch();
    else if (what === "leave") {
      if (memory) (closeSearch(), focusWithDeferredRing(memoryButton.current!, { showRing: true }));
      else if (notesOpen) closeNotes(true);
      else if (linksOpen) closeLinks(true);
      else if (settingsOpen) closeSettings(true);
      else if (creating) closeCreate(true);
      else {
        closeSearch();
        closeDrawerNow(); // the drawer would cover the box
        focusPane();
      }
    } else if (what === "open_first") first?.click();
    else first?.focus();
  };

  const toolbar = (
    <>
      {(!listShown || narrow) && (
        <button type="button" ref={toggleRef} className={narrow ? "icon list-toggle bot-back" : "icon list-toggle"} aria-label={listLabel} aria-expanded={listShown} onClick={() => (setListShown((v) => !v), remember(!listShown))} title={T.list.toggleTitle}>
          {narrow ? <Chevron to="right" /> : PANEL_ICON}
          {anyMark && <span className="dot" aria-hidden="true" />}
        </button>
      )}
    </>
  );

  return (
    // which top row is at the window's left edge, under the traffic lights (S9 overlay title bar): the list's while it
    // is beside the chat, else the open chat's header (at ≤ 560 px the drawer covers the header while open)
    <div className="shell" data-narrow={narrow || undefined} data-lights={listShown && !narrow ? "list" : "header"} ref={shellRef}>
      {/* a click on the scrim closes the drawer as Esc does: focus goes to the list button, never the page (Tester, #60) */}
      {listShown && narrow && <div className="scrim" aria-hidden="true" onClick={() => ((refocus.current = true), setListShown(false))} />}
      {listShown && (
        <nav className={narrow ? "chats bots drawer" : "chats bots"} aria-label={T.list.nav} ref={listRef}>
          {/* the list's part of the window's top row (S9 overlay title bar): the traffic lights on its left, ◫ at its right
              edge; pressing it moves the window */}
          <BotsTop query={query} onQuery={(text) => {
            if (searchKey(text) !== "") return setQuery(text);
            clearSearch(text);
            if (text === "") searchRef.current?.focus(); // × is gone once the field is empty
          }} onNew={() => leaving(openCreate)} creating={creating} canCreate={listing?.unsafe === undefined && !listing?.broken.includes("mcp.json")} field={searchRef} onFieldKey={onFieldKey}>
            {/* hides the list as ⌘\ does, and closes the drawer as the scrim does */}
            <button type="button" className="icon list-hide" aria-label={T.list.hide} title={T.list.hideTitle} onMouseDown={keepFocus} onClick={hideList}>
              {PANEL_ICON}
            </button>
          </BotsTop>
          {deleteNote && <p className="list-note" role="status">{T.manage.notListed}</p>}
          {listState === "loading" && rows.length === 0 && <p className="list-note">{T.list.loading}</p>}
          {typeof listState === "object" && (
            <div className="list-note" role="alert">
              <p>{T.list.failed}{listState.path && <> <code className="path">{listState.path}</code></>}</p>
              <button type="button" className="act" onClick={() => loadList()}>{T.error.retry}</button>
            </div>
          )}
          {foldersShort && (
            <div className="list-note folders-short">
              <p>{T.list.foldersPartial}</p>
              <button type="button" className="act" onClick={retryFolders}>{T.error.retry}</button>
            </div>
          )}
          <BotList bots={bots} current={botPage ?? (page ? null : curBot)} tab={tab} unsafe={refusedFile(listing)} hidden={listing?.hidden} broken={listing?.broken} failed={listFailed} loading={!listing}
            onTab={setTab} onOpen={openBot} onPin={(id, pinned) => void pin(id, pinned)} onSettings={listing ? (id) => leaving(() => openBotSettings(id)) : undefined} onRetry={() => void loadBots()} folders={listing?.folders} closed={closedFolders} onFold={fold} onFolder={editFolders}
            found={found.on ? { bots: botHits, chats: <>
              {found.note === "loading" && listState === "ok" && <p className="list-note">{LOADING_NOTE}</p>}
              {found.note === "no_match" && botHits.length === 0 && <p className="list-note">{foldersShort ? T.search.noMatchShort(query) : hasBots ? B.noMatch(query) : noMatchNote(query)}</p>}
              {dated(found.rows, (r) => chatRow(r, false, () => leaving(() => show(r.chat, r.title)), (hasBots || botFor(r) !== DEFAULT_BOT) && rowOf(botFor(r)).name !== "" && <ChatOwner bot={rowOf(botFor(r)).name} />))}
              {found.note === "failed" && typeof listState !== "object" && (
                <div className="list-note" role="alert">
                  <p>{FAILED_NOTE}</p>
                  <button type="button" className="act" onClick={() => setSearchFailed(false)}>{T.error.retry}</button>
                </div>
              )}
            </> } : undefined} />
          <p className="sr" role="status">{foldersShort && found.note === "no_match" ? T.search.noMatchShort(query) : found.status}</p>
          <div className="chats-bottom">
            <button type="button" ref={memoryButton} className="icon memory-entry" aria-label="Memory" title="Memory"
              aria-current={memory ? "page" : undefined} onClick={() => leaving(() => openMemory(openPane?.folder ?? null, openPane?.chat ?? undefined, openPane?.bot))}>
              <Glyph name="file" />
            </button>
            <button type="button" ref={notesButton} className="icon memory-entry notes-entry" aria-label={T.notes.page} title={T.notes.page}
              aria-current={notesOpen ? "page" : undefined} onClick={() => leaving(openNotes)}>
              <Glyph name="note" />
            </button>
            <button type="button" ref={linksButton} className="icon memory-entry notes-entry" aria-label={T.links.page} title={T.links.page}
              aria-current={linksOpen ? "page" : undefined} onClick={() => leaving(openLinks)}>
              <Glyph name="links" />
            </button>
            {allowClaude && (
              <button type="button" ref={settingsButton} className="icon memory-entry notes-entry settings-entry" aria-label={S.page} title={S.page}
                aria-current={settingsOpen ? "page" : undefined} onClick={() => leaving(openSettings)}>
                <Glyph name="settings" />
              </button>
            )}
          </div>
        </nav>
      )}
      {panes.map((p) => (
        <PaneHost allowClaude={allowClaude} claudeStatus={claudeStatus} onClaudeStatus={setClaudeStatus} onRefreshClaude={refreshClaudeStatus} key={p.key} api={api} pane={p} active={!page && p.key === open} behind={narrow && listShown} released={letGo(p)} toolbar={!page && p.key === open ? toolbar : null} head={!page && p.key === open ? botHead : undefined} botInfo={ownBots(listing).find((b) => b.id === p.bot)} defaultFolder={listing?.bots.find((b) => b.id === DEFAULT_BOT)?.ownFolder} made={made} hooks={hooksFor(p.key)} onMemory={openMemory} onOpenRules={(id) => leaving(() => openBotSettings(id ?? DEFAULT_BOT, true))} />
      ))}
      {memory && <MemoryPage key={`${memory.folder ?? ""}\n${memory.bot?.id ?? ""}`} api={memoryApi} folder={memory.folder} chat={memory.chat}
        bot={memory.bot && { id: memory.bot.id, name: ownBots(listing).find((b) => b.id === memory.bot!.id)?.name ?? memory.bot.name }}
        fromSettings={memory.from !== undefined} show={memory.show} bots={listing && bots.flatMap((row) => (row.gone ? [] : ownBots(listing).find((b) => b.id === row.id) ?? []))}
        botsFailed={listFailed} unsafe={refusedFile(listing)} reload={() => loadBots()} guard={leaveGuard}
        toolbar={toolbar} behind={narrow && listShown} onClose={(ring) => leaving(() => closeMemory(ring))} titleOf={(chat) => rows.find((r) => r.chat === chat)?.title ?? null} />}
      {notesOpen && (
        <Suspense fallback={null}>
          <NotesPage api={api} toolbar={toolbar} behind={narrow && listShown} onClose={closeNotes} shelf={noteShelf} />
        </Suspense>
      )}
      {linksOpen && (
        <Suspense fallback={null}>
          <LinksScreen api={api} shelf={linksShelf} bots={listing?.bots ?? []} unsaved={() => [...noteShelf.drafts.values()].flatMap((d) => (d.id ? [d.id] : []))} toolbar={toolbar} narrow={narrow} behind={narrow && listShown} onClose={closeLinks}
            onOpenNote={(id) => leaving(() => { noteShelf.open = null; noteShelf.show = id; openNotes(); })}
            onOpenMemory={(id) => leaving(() => openMemory(null, undefined, undefined, undefined, id))} />
        </Suspense>
      )}
      {creating && <BotCreate api={api} used={ownBots(listing).map((b) => b.color as BotColour)} count={ownBots(listing).length} narrow={narrow}
        toolbar={narrow ? null : toolbar} behind={narrow && listShown} onCreated={onCreated} onClose={closeCreate} />}
      {settingsOpen && (
        <Suspense fallback={null}>
          <SettingsPage api={api} toolbar={toolbar} behind={narrow && listShown} onClose={closeSettings} />
        </Suspense>
      )}
      {shownSettings && (
        <Suspense fallback={null}>
          <BotSettings key={shownSettings.id} api={api} bot={shownSettings} bots={listing!.bots} deletion={deletions[shownSettings.id]} narrow={narrow}
            toolbar={narrow ? null : toolbar} behind={narrow && listShown} allowClaude={allowClaude} guard={leaveGuard}
            place={{
              pinned: listing!.pins.includes(shownSettings.id), pinsFull: bots.filter((b) => b.pinned).length >= 3, maxPins: 3,
              pin: bots.length > 1 && !listing!.broken.includes("layout.json") ? (pinned) => pin(shownSettings.id, pinned) : undefined,
              folders: listing!.folders ?? [], in: listing!.folders?.find((f) => f.bots.includes(shownSettings.id))?.id ?? null,
              move: !listing!.broken.includes("layout.json") ? (folder) => editFolders({ do: "move", bot: shownSettings.id, folder }) : undefined,
            }}
            returnFocus={botReturn} toRules={toRules} onSaved={onBotSaved} onDelete={() => deleteBot(shownSettings.id)} onClose={closeBotPage}
            onMemory={() => leaving(() => {
              // Default's page opens what every chat shares, as before; a bot's opens its own tab beside its work folder
              const id = shownSettings.id;
              const folder = id === DEFAULT_BOT ? null : listingRef.current?.bots.find((b) => b.id === id)?.folder || null;
              openMemory(folder, undefined, id, id);
            })} />
        </Suspense>
      )}
    </div>
  );
}

/** `chat` changed now: its time updates and it moves to the top */
function touch(rows: ChatRow[], chat: string): ChatRow[] {
  const row = rows.find((r) => r.chat === chat);
  return row ? [{ ...row, updatedAt: nowSec() }, ...rows.filter((r) => r !== row)] : rows;
}
