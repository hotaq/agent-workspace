// S8: the window. A list of saved chats (layout A) and one ChatPane per chat the screen keeps (at most 5).
// Each pane is today's S4/S7 chat, unchanged, given an Api scoped to its chat: so every rule of S4/S7 runs in
// one chat only, and a piece for another chat never reaches it. The list learns from the panes through hooks;
// no hook reads which chat is open (only drawing and focus do), see "Screen state" in docs/stories/S8-saved-chats.md.
import { SETTINGS_DEFAULT, type Settings } from "./settings.ts";
import { lazy, Suspense, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { ChatPane, type Phase } from "./ChatPane.tsx";
import { ManagedChatRow, archivedChats, type EditChat } from "../features/chats/ManageChat.tsx";
import { Chevron, Glyph } from "../ui/icons.tsx";
import { MemoryPage, orderedMemoryApi } from "../features/memory/MemoryPage.tsx";
import type { Shelf } from "../features/notes/NotesPage.tsx";
import { DRAG } from "./titlebar.ts";
import { focusWithDeferredRing } from "../ui/focus.ts";
import { type FolderList, type FolderRow, placeFolderChats } from "../features/folder/folder.ts";
import { type Api, type ChatRow, type ErrorPayload, chatGroup, titleOf } from "../features/chat/chat.ts";
import type { ClaudeStatus } from "../features/model-picker/providers.ts";
import { type GroupKey, T } from "../copy/strings.ts";
import { S } from "../copy/settings.ts";
import { FAILED_NOTE, LOADING_NOTE, type Paging, fieldKey, noMatchNote, searchKey, searchView, wantsPage } from "../features/chats/search.ts";

/** The Notes page is its own chunk (S18 L3): the window loads it when the Notes button is first pressed */
const NotesPage = lazy(() => import("../features/notes/NotesPage.tsx").then((m) => ({ default: m.NotesPage })));
/** The Settings page (S27 PR 2) is a chunk of its own too, loaded when the Settings button is first pressed */
const SettingsPage = lazy(() => import("../features/settings/SettingsPage.tsx").then((m) => ({ default: m.SettingsPage })));

/** The screen keeps the turns of at most this many chats (S8 "Screen cap") */
export const MAX_PANES = 5;
/** The bottom bar's new-chat row (S9 direction 1): also the new chat Codex has not saved yet (one at a time) */
export const NEW_ROW = T.list.newChat;
export const EMPTY_LIST = T.list.empty;
const NARROW = "(max-width: 560px)";
/** The list button (a panel with its side bar); design/S8-saved-chats/notes.md. No + since S9 (owner, round 4): ✎ New chat in the
 *  list's bottom bar, and ⌘N */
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
const CLEAR_ICON = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;
const SEARCH_ICON = <svg viewBox="0 0 18 18" aria-hidden="true"><circle cx="8" cy="8" r="4.8" fill="none" stroke="currentColor" strokeWidth="1.6" /><path d="M11.6 11.6L15 15" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;
const PEN_ICON = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M3.5 14.5l.8-3.2 7.9-7.9 2.4 2.4-7.9 7.9-3.2.8z" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" /></svg>;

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
  /** When it was last opened, for the cap */
  used: number;
};
type Ending = { kind: "done" | "error"; seq: number };

/**
 * The Api one pane sees. `chat_start` makes the chat (`chat_new`) or opens it (`chat_open`); every other command
 * gets `chat`; pieces of other chats are dropped. `chat_close` is the window's, not a pane's (see App).
 */
export function scopedApi(api: Api, pane: { chat: string | null; folder?: string | null }, made: (chat: string, old?: string | null, claude?: boolean) => void): Api {
  /** S10 `pane.folder`: unset: the last folder (Rust picks it, if it still passes); null: text only; else that folder */
  const newArgs = () => (pane.folder === undefined ? { last: true } : pane.folder === null ? undefined : { folder: pane.folder });
  /** Superseded initial `chat_new` resolves through `chat_release` instead of overwriting a concurrent provider switch. */
  let startGen = 0;
  return {
    invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T> {
      if (cmd === "chat_close") return Promise.resolve(undefined as T);
      if (cmd === "chat_start") {
        const retry = args?.retrySignIn === true ? { retrySignIn: true } : undefined;
        if (pane.chat !== null) return api.invoke<T>("chat_open", { chat: pane.chat, ...retry });
        const mine = ++startGen;
        return api.invoke<{ chat: string; folder?: string }>("chat_new", retry ? { ...newArgs(), ...retry } : newArgs()).then((r) => {
          if (mine !== startGen) {
            api.invoke("chat_release", { chat: r.chat }).catch(() => {});
            return undefined as T;
          }
          pane.chat = r.chat;
          made(r.chat);
          return { chat: r.chat, loaded: false, turns: [], lastTurn: 0, folder: r.folder } as T;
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
        return api.invoke<{ chat: string; folder?: string }>("chat_new", { engine: "claude", model: args?.model, ...(folder !== null ? { folder } : {}), ...swap }).then((r) => {
          const old = pane.chat;
          pane.chat = r.chat;
          pane.folder = folder;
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
        return api.invoke<{ chat: string; folder?: string }>("chat_new", want === null ? undefined : { folder: want }).then((r) => {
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
function PaneHost({ api, pane, active, behind, released, toolbar, made, hooks, onMemory, allowClaude, claudeStatus, onClaudeStatus, onRefreshClaude }: { allowClaude: boolean; claudeStatus: ClaudeStatus | null; onClaudeStatus: (s: ClaudeStatus) => void; onRefreshClaude: (force?: boolean) => void; api: Api; pane: Pane; active: boolean; behind: boolean; released: boolean; toolbar: React.ReactNode; made: (key: string, chat: string, old: string | null, claude?: boolean) => void; hooks: React.ComponentProps<typeof ChatPane>["hooks"]; onMemory: (folder: string | null) => void }) {
  const [scoped] = useState(() => scopedApi(api, { chat: pane.chat, folder: pane.folder }, (chat, old, claude) => made(pane.key, chat, old ?? null, claude)));
  return (
    <section className="pane" hidden={!active} inert={behind || undefined} data-chat={pane.chat ?? undefined}>
      <ChatPane api={scoped} claude={pane.claude} allowClaude={allowClaude} claudeStatus={claudeStatus} onClaudeStatus={onClaudeStatus} onRefreshClaude={onRefreshClaude} active={active} opening={pane.opening} draft={pane.draft} toolbar={toolbar} hooks={hooks} onMemory={onMemory} keepListFocus={pane.keepListFocus} released={released} />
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
  const neighbor = useRef<{ chat?: string; archived: boolean; showRing: boolean } | null>(null);
  const archivesButton = useRef<HTMLButtonElement>(null);
  const archiveBack = useRef<HTMLButtonElement>(null);
  const archiveViewRef = useRef(false);
  archiveViewRef.current = archiveView;
  const [next, setNext] = useState<string | null>(null);
  const [listState, setListState] = useState<"loading" | "ok" | ErrorPayload>("loading");
  const [panes, setPanes] = useState<Pane[]>([]);
  const [open, setOpen] = useState<string | null>(null);
  const openRef = useRef(open);
  openRef.current = open;
  const [phases, setPhases] = useState<Record<string, Phase>>({});
  /** Panes that may be dropped now (see PaneHooks.onQuiet) */
  const [quiet, setQuiet] = useState<Record<string, boolean>>({});
  /** Panes with nothing running or about to send (see PaneHooks.onIdle), and panes whose Stop waits for Codex */
  const [idle, setIdle] = useState<Record<string, boolean>>({});
  const [halting, setHalting] = useState<Record<string, boolean>>({});
  const [endings, setEndings] = useState<Record<string, Ending>>({});
  const [seen, setSeen] = useState<Record<string, number>>({});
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
  const [memory, setMemory] = useState<{ folder: string | null } | null>(null);
  const memoryApi = useMemo(() => orderedMemoryApi(api), [api]);
  const memoryButton = useRef<HTMLButtonElement>(null);
  const memoryReturn = useRef<boolean | null>(null);
  /** S18 L3: the Notes page, the other page beside Memory (one of the two at a time) */
  const [notesOpen, setNotesOpen] = useState(false);
  /** notes being written, kept in memory when the Notes page closes so they are there when it opens again (type import only: the page stays a lazy chunk) */
  const [noteShelf] = useState<Shelf>(() => ({ drafts: new Map(), open: null }));
  const notesButton = useRef<HTMLButtonElement>(null);
  const notesReturn = useRef<boolean | null>(null);
  /** S27 PR 2: the Settings page (MCP servers), the third page beside Memory and Notes (one at a time) */
  const [settingsOpen, setSettingsOpen] = useState(false);
  const settingsButton = useRef<HTMLButtonElement>(null);
  const settingsReturn = useRef<boolean | null>(null);
  const page = memory !== null || notesOpen || settingsOpen;
  const openSettings = () => {
    setMemory(null);
    setNotesOpen(false);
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
  const openNotes = () => {
    setMemory(null);
    setSettingsOpen(false);
    setNotesOpen(true);
    closeSearch();
    if (narrow) setListShown(false);
  };
  const closeNotes = (showRing: boolean) => {
    notesReturn.current = showRing;
    closeSearch();
    setListShown(true);
    setNotesOpen(false);
  };
  const openMemory = (folder: string | null) => {
    setNotesOpen(false);
    setSettingsOpen(false);
    setMemory({ folder });
    closeSearch();
    if (narrow) setListShown(false);
  };
  const returnToMemoryIcon = (showRing: boolean) => {
    memoryReturn.current = showRing;
    closeSearch();
    setListShown(true);
  };
  const closeMemory = (showRing: boolean) => {
    returnToMemoryIcon(showRing);
    setMemory(null);
  };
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
  /** The bottom bar shows the search field (🔍 or ⌘F) instead of ✎ New chat and 🔍; Esc on it empty, or ×, turns it back */
  const [searchOpen, setSearchOpen] = useState(false);
  const findRef = useRef<HTMLButtonElement>(null);
  /** × closed the field: focus goes to 🔍 once it is drawn again */
  const wantFind = useRef(false);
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
    api.invoke<FolderList>("chat_folders").then(
      (list) => {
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
    const ways = [pane?.querySelector("textarea"), pane?.querySelector(".err button.act"), pane?.querySelector("header .list-toggle")];
    ways.find((el): el is HTMLTextAreaElement | HTMLButtonElement => !!el && !(el as HTMLButtonElement).disabled)?.focus();
  };
  /** Opens `chat` (a row) or a new chat (`null`) */
  const show = (chat: string | null, title?: string, keepDrawer = false) => {
    if (!keepDrawer) { setMemory(null); setNotesOpen(false); setSettingsOpen(false); }
    let list = panesRef.current;
    // one new chat Codex has not saved at a time (S9, Engineering Lead): ✎ or ⌘N goes back to it, as its row does
    const unsaved = list.find((p) => !p.saved && p.opening === undefined);
    const resetClaude = chat === null && unsaved && !unsaved.sent && (unsaved.claude || unsaved.claudeSetup);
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
      const pane: Pane = { key, chat, claude: rows.some((r) => r.chat === chat && r.engine === "claude"), opening: chat === null ? undefined : (title ?? ""), folder: resetClaude ? null : undefined, draft: chat === null ? "" : (drafts.current.get(chat) ?? ""), sent: false, saved: chat !== null, used: now, keepListFocus: keepDrawer };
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
      const buttons = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-managed-chat]") ?? [])];
      const index = buttons.findIndex((b) => b.dataset.managedChat === row.chat);
      const focused = document.activeElement;
      if (focused instanceof HTMLElement && buttons[index]?.contains(focused)) {
        neighbor.current = {
          chat: (buttons[index + 1] ?? buttons[index - 1])?.dataset.managedChat,
          archived,
          showRing: focused.dataset.ring !== "off",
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
      const pane = panesRef.current.find((p) => p.chat === row.chat);
      if (pane) {
        gone.current.add(pane.key);
        released.current.add(pane.key); // Rust already released it
        if (action.kind === "delete") chatOfKey.current.delete(pane.key);
        sentText.current.delete(pane.key);
        const list = panesRef.current.filter((p) => p !== pane);
        panesRef.current = list;
        setPanes(list);
        if (openRef.current === pane.key) latest.current(null, undefined, true);
      }
      if (action.kind === "delete") drafts.current.delete(row.chat);
    }
    archiveEdits.current.set(row.chat, action.kind === "archive" ? row : null);
    setArchives((list) => {
      const remaining = list.filter((r) => r.chat !== row.chat);
      return action.kind === "archive" ? [...remaining, row].sort((a, b) => b.updatedAt - a.updatedAt) : remaining;
    });
  };

  useLayoutEffect(() => {
    const target = neighbor.current;
    if (!target) return;
    neighbor.current = null;
    const row = [...(listRef.current?.querySelectorAll<HTMLElement>("[data-managed-chat]") ?? [])]
      .find((item) => item.dataset.managedChat === target.chat);
    const button = row?.querySelector<HTMLElement>(".row") ?? (target.archived ? archiveBack.current : archivesButton.current);
    if (button) focusWithDeferredRing(button, { preventScroll: false, showRing: target.showRing });
  }, [rows, archives]);

  const archiveNav = useRef(false);
  useLayoutEffect(() => {
    if (!archiveNav.current) return;
    archiveNav.current = false;
    (archiveView ? archiveBack : archivesButton).current?.focus();
  }, [archiveView]);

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
    refreshClaudeStatus(false);
    latest.current(null);
    const onHide = () => api.invoke("chat_close").catch(() => {});
    window.addEventListener("pagehide", onHide);
    return () => {
      appMounted.current = false;
      window.removeEventListener("pagehide", onHide);
    };
  }, [api, loadList, refreshClaudeStatus]);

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
        latest.current(null);
      } else if (mod && !e.shiftKey && !e.altKey && (e.key === "f" || e.key === "F")) {
        // the search field: the list is shown first (the drawer opens at ≤ 560 px); in the field, the field selects
        e.preventDefault();
        setArchiveView(false);
        wantField.current = true;
        setListShown(true);
        setSearchOpen(true);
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

  // The list was hidden from inside it: focus on the list button
  useEffect(() => {
    if (listShown || !refocus.current) return;
    refocus.current = false;
    toggleRef.current?.focus();
  }, [listShown]);

  // On ordinary drawer opens use the active row.
  useEffect(() => {
    if (!narrow || !listShown || memoryReturn.current !== null || notesReturn.current !== null || settingsReturn.current !== null) return;
    const nav = listRef.current;
    const target = nav?.querySelector<HTMLElement>(page ? "[aria-current='page']" : "[aria-current='true']")
      ?? nav?.querySelector<HTMLElement>("button");
    if (target) {
      if (page) return focusWithDeferredRing(target);
      target.focus();
    }
  }, [page, narrow, listShown]);

  // The Memory icon is drawn again once Search is closed.
  useEffect(() => {
    if (searchOpen || !listShown || memoryReturn.current === null || !memoryButton.current) return;
    const showRing = memoryReturn.current;
    memoryReturn.current = null;
    return focusWithDeferredRing(memoryButton.current, { showRing });
  }, [memory, listShown, searchOpen]);
  useEffect(() => {
    if (searchOpen || !listShown || notesReturn.current === null || !notesButton.current) return;
    const showRing = notesReturn.current;
    notesReturn.current = null;
    return focusWithDeferredRing(notesButton.current, { showRing });
  }, [notesOpen, listShown, searchOpen]);
  useEffect(() => {
    if (searchOpen || !listShown || settingsReturn.current === null || !settingsButton.current) return;
    const showRing = settingsReturn.current;
    settingsReturn.current = null;
    return focusWithDeferredRing(settingsButton.current, { showRing });
  }, [settingsOpen, listShown, searchOpen]);

  // ⌘F: the field, once the list is drawn (after the drawer's own focus above)
  useEffect(() => {
    if (wantField.current && searchRef.current) {
      wantField.current = false;
      searchRef.current.focus();
    }
    if (wantFind.current && findRef.current) {
      wantFind.current = false;
      findRef.current.focus();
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
    onPhase: (p: Phase) => setPhases((ps) => ({ ...ps, [key]: p })),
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
    onEnding: (kind: "done" | "error") => {
      const pane = paneOf(key);
      const id = pane ? idOf(pane) : key;
      const s = ++seq.current;
      setEndings((es) => ({ ...es, [id]: { kind, seq: s } }));
      if (kind === "done") setRows((rs) => touch(rs, id));
    },
    onSent: (text: string) => {
      const pane = paneOf(key);
      if (!pane || pane.chat === null) return;
      const chat = pane.chat;
      if (!pane.saved) sentText.current.set(key, text); // the latest send names the row (an earlier one may be not_sent)
      if (!pane.sent) setPane(key, { sent: true });
      setRows((rs) => touch(rs, chat));
    },
    onSaved: () => {
      const pane = paneOf(key);
      if (!pane || pane.chat === null || pane.saved) return;
      const chat = pane.chat;
      const title = titleOf(sentText.current.get(key) ?? "");
      if (pane.claude && !title) return;
      sentText.current.delete(key);
      setPane(key, { saved: true });
      setRows((rs) => (rs.some((r) => r.chat === chat) ? touch(rs, chat) : [{ chat, title, createdAt: nowSec(), updatedAt: nowSec(), ...(pane.claude && { engine: "claude" as const }) }, ...rs]));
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
      }
    },
  });
  /** Changes one pane, also in the ref (read at once by other hooks, before React renders) */
  const setPane = (key: string, change: Partial<Pane>) => {
    panesRef.current = panesRef.current.map((p) => (p.key === key ? { ...p, ...change } : p));
    setPanes((ps) => ps.map((p) => (p.key === key ? { ...p, ...change } : p)));
  };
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
  };

  // Drawing
  const now = Date.now();
  const openPane = panes.find((p) => p.key === open);
  // the new chat Codex has not saved (at most one): the ✎ New chat row stands for it until Codex saves it
  const fresh = panes.find((p) => !p.saved && p.opening === undefined);
  const paneByChat = new Map(panes.flatMap((p) => (p.chat ? [[p.chat, p] as const] : [])));
  const markOf = (id: string): Ending["kind"] | null => {
    const e = endings[id];
    return e && id !== openId && e.seq > (seen[id] ?? 0) ? e.kind : null;
  };
  // the marks that wait: on rows, and on the ✎ row (a new chat whose first send failed while hidden; Tester, #53)
  const shownMarks = new Set([
    ...rows.filter((r) => phases[paneByChat.get(r.chat)?.key ?? ""] !== "working").map((r) => markOf(r.chat)),
    ...(fresh && phases[fresh.key] !== "working" ? [markOf(idOf(fresh))] : []),
  ]);
  const freshMark = fresh ? markOf(idOf(fresh)) : null;
  const anyMark = shownMarks.has("done") || shownMarks.has("error");
  // the button says which marks wait, as the rows do (● Done, ■ Failed)
  const listLabel =
    T.list.toggle +
    (shownMarks.has("done") && shownMarks.has("error") ? T.list.marksBoth : shownMarks.has("error") ? T.list.marksError : shownMarks.has("done") ? T.list.marksDone : "");
  const found = searchView(rows, query, paging);
  // only groups with a row: a search hides the empty headings
  const groups: [GroupKey, ChatRow[]][] = [];
  for (const r of archiveView ? archives : found.rows) {
    const g = chatGroup(r.updatedAt, now);
    const last = groups.at(-1);
    if (last?.[0] === g) last[1].push(r);
    else groups.push([g, [r]]);
  }

  /** Ends the search session: the field is empty, or holds only spaces (`text`, kept; the filter trims them: Tester,
   *  #61 round 2). A page of the ended session that fails later marks nothing. */
  const clearSearch = (text = "") => {
    searchGen.current++;
    setQuery(text);
    setSearchFailed(false);
  };
  const openSearch = () => {
    wantField.current = true;
    setSearchOpen(true);
  };
  /** The bar turns back into ✎ New chat and 🔍 */
  const closeSearch = () => {
    clearSearch();
    setSearchOpen(false);
  };
  const onFieldKey = (e: React.KeyboardEvent<HTMLInputElement>) => {
    const what = fieldKey({ key: e.key, metaKey: e.metaKey, ctrlKey: e.ctrlKey, altKey: e.altKey, shiftKey: e.shiftKey, isComposing: e.nativeEvent.isComposing }, query);
    // every Esc stays in the field, also one with a modifier or an input method's own: it never stops a turn (Tester, #61)
    if (e.key === "Escape") e.stopPropagation();
    if (what === null) return;
    // the field's keys stay in it: an Esc here never reaches the chat (no Stop) nor the drawer's own Esc
    e.preventDefault();
    e.stopPropagation();
    const first = listRef.current?.querySelector<HTMLElement>("section button.row") ?? null;
    if (what === "select") e.currentTarget.select();
    else if (what === "clear") clearSearch();
    else if (what === "leave") {
      if (memory) returnToMemoryIcon(true);
      else if (notesOpen) closeNotes(true);
      else if (settingsOpen) closeSettings(true);
      else {
        closeSearch();
        closeDrawerNow(); // the drawer would cover the box
        focusPane();
      }
    } else if (what === "open_first") {
      const r = found.rows[0]; // the first row shown: the first match, or with an empty field the first chat
      if (r) show(r.chat, r.title);
    } else (first ?? listRef.current?.querySelector<HTMLElement>("button.new-row"))?.focus();
  };

  const toolbar = (
    <>
      {(!listShown || narrow) && (
        <button type="button" ref={toggleRef} className="icon list-toggle" aria-label={listLabel} aria-expanded={listShown} onClick={() => (setListShown((v) => !v), remember(!listShown))} title={T.list.toggleTitle}>
          {PANEL_ICON}
          {anyMark && <span className="dot" aria-hidden="true" />}
        </button>
      )}
      {!page && !listShown && !narrow && <span className="chat-name">{rows.find((r) => r.chat === openPane?.chat)?.title ?? openPane?.opening ?? T.list.newChat}</span>}
    </>
  );

  return (
    // which top row is at the window's left edge, under the traffic lights (S9 overlay title bar): the list's while it
    // is beside the chat, else the open chat's header (at ≤ 560 px the drawer covers the header while open)
    <div className="shell" data-narrow={narrow || undefined} data-lights={listShown && !narrow ? "list" : "header"} ref={shellRef}>
      {/* a click on the scrim closes the drawer as Esc does: focus goes to the list button, never the page (Tester, #60) */}
      {listShown && narrow && <div className="scrim" aria-hidden="true" onClick={() => ((refocus.current = true), setListShown(false))} />}
      {listShown && (
        <nav className={narrow ? "chats drawer" : "chats"} aria-label={T.list.nav} ref={listRef}>
          {/* the list's part of the window's top row (S9 overlay title bar): the traffic lights on its left, ◫ at its right
              edge; pressing it moves the window */}
          <div className="chats-top" {...DRAG}>
            {archiveView && <button ref={archiveBack} className="back" type="button" onClick={() => {
              archiveNav.current = true;
              setArchiveView(false);
            }}><Chevron to="right" />{T.manage.archived}</button>}
            {/* hides the list as ⌘\ does, and closes the drawer as the scrim does */}
            <button type="button" className="icon list-hide" aria-label={T.list.hide} title={T.list.hideTitle} onMouseDown={keepFocus} onClick={hideList}>
              {PANEL_ICON}
            </button>
          </div>
          {deleteNote && <p className="list-note" role="status">{T.manage.notListed}</p>}
          {!archiveView && <>
          {listState === "loading" && rows.length === 0 && <p className="list-note">{T.list.loading}</p>}
          {typeof listState === "object" && (
            <div className="list-note" role="alert">
              <p>{T.list.failed}{listState.path && <> <code className="path">{listState.path}</code></>}</p>
              <button type="button" className="act" onClick={() => loadList()}>{T.error.retry}</button>
            </div>
          )}
          {/* not "No saved chats yet" while some folder chats couldn't be listed (Tester #80) */}
          {listState === "ok" && rows.length === 0 && !found.on && !foldersShort && !foldersPending && <p className="list-note">{EMPTY_LIST}</p>}
          {foldersShort && (
            <div className="list-note folders-short">
              <p>{T.list.foldersPartial}</p>
              <button type="button" className="act" onClick={retryFolders}>{T.error.retry}</button>
            </div>
          )}
          {found.note === "loading" && listState === "ok" && <p className="list-note">{LOADING_NOTE}</p>}
          {found.note === "no_match" && <p className="list-note">{foldersShort ? T.search.noMatchShort(query) : noMatchNote(query)}</p>}
          </>}
          {archiveView && archiveState === "loading" && <p className="list-note">{T.manage.loading}</p>}
          {archiveView && archiveState === "ready" && archives.length === 0 && <p className="list-note">{T.manage.empty}</p>}
          {archiveView && archiveState === "partial" && <div className="list-note" role="alert">
            <p>{T.manage.failed}</p><button type="button" className="act" onClick={loadArchives}>{T.error.retry}</button>
          </div>}
          {groups.map(([g, rs]) => (
            <section key={g} aria-label={T.list.group[g]}>
              <h3 className="group label">{T.list.group[g]}</h3>
              <ul>
                {rs.map((r) => {
                  const pane = paneByChat.get(r.chat);
                  const working = pane ? phases[pane.key] === "working" : false;
                  const mark = markOf(r.chat);
                  return (
                    <ManagedChatRow key={`${archiveView}-${r.chat}`} row={r} archived={archiveView} selected={!page && !archiveView && r.chat === openId}
                      claude={r.engine === "claude"} now={r.now === "claude"} busy={working} open={() => show(r.chat, r.title)} edit={(action) => editChat(r, action, archiveView)}
                      end={archiveView ? null : <RowEnd state={working ? (pane && halting[pane.key] ? "stopping" : "working") : mark} />} />
                  );
                })}
              </ul>
            </section>
          ))}
          {!archiveView && <button className="row archived-row" type="button" ref={archivesButton} onClick={() => {
            if (!archiveStarted.current) loadArchives();
            archiveNav.current = true;
            closeSearch();
            setArchiveView(true);
          }}><span className="title">{T.manage.archived}</span>
            {archiveState === "ready" && <span className="n"> · {archives.length}</span>}
          </button>}
          {!archiveView && found.note === "failed" && typeof listState !== "object" && (
            <div className="list-note" role="alert">
              <p>{FAILED_NOTE}</p>
              <button type="button" className="act" onClick={() => setSearchFailed(false)}>{T.error.retry}</button>
            </div>
          )}
          {!archiveView && next !== null && !found.on && (
            // no page while the folder chats are asked for (T3, Tester #80): it waits for them, as the search does
            <button type="button" className="act more" disabled={foldersPending} onClick={() => !foldersPending && loadList(next)}>
              {T.list.more}
            </button>
          )}
          {!archiveView && <p className="sr" role="status">{foldersShort && found.note === "no_match" ? T.search.noMatchShort(query) : found.status}</p>}
          {/* S9 bottom bar (owner, round 4 direction 1). Working markup: its look is UX/UI's (story "Where it sits") */}
          <div className="chats-bottom">
            {searchOpen ? (
              <label className="search">
                <input ref={searchRef} type="search" placeholder={T.search.placeholder} aria-label={T.search.field} title={T.search.openTitle} value={query} onChange={(e) => (searchKey(e.target.value) === "" ? clearSearch(e.target.value) : setQuery(e.target.value))} onKeyDown={onFieldKey} />
                {/* × turns the bar back, as Esc on the empty field does; focus goes to 🔍 */}
                <button type="button" className="icon clear" aria-label={T.search.close} onMouseDown={keepFocus} onClick={() => ((wantFind.current = true), closeSearch())}>
                  {CLEAR_ICON}
                </button>
              </label>
            ) : (
              <>
                {/* new chat, and the new chat Codex has not saved yet (one at a time): its marks show here */}
                <button type="button" className="row new-row" aria-current={!page && fresh && fresh.key === open ? "true" : undefined} title={T.list.newChatTitle} onClick={() => { setArchiveView(false); show(null); }}>
                  <span className="pen" aria-hidden="true">{PEN_ICON}</span>
                  <span className="title">{NEW_ROW}</span>
                  <span className="keys" aria-hidden="true">{T.list.newChatKeys}</span>
                  {fresh && <RowEnd state={phases[fresh.key] === "working" ? (halting[fresh.key] ? "stopping" : "working") : freshMark} />}
                </button>
                <button type="button" ref={memoryButton} className="icon memory-entry" aria-label="Memory" title="Memory"
                  aria-current={memory ? "page" : undefined} onClick={() => openMemory(openPane?.folder ?? null)}>
                  <Glyph name="file" />
                </button>
                <button type="button" ref={notesButton} className="icon memory-entry notes-entry" aria-label={T.notes.page} title={T.notes.page}
                  aria-current={notesOpen ? "page" : undefined} onClick={openNotes}>
                  <Glyph name="note" />
                </button>
                {allowClaude && (
                  <button type="button" ref={settingsButton} className="icon memory-entry notes-entry settings-entry" aria-label={S.page} title={S.page}
                    aria-current={settingsOpen ? "page" : undefined} onClick={openSettings}>
                    <Glyph name="settings" />
                  </button>
                )}
                <button type="button" ref={findRef} className="icon find" aria-label={T.search.open} title={T.search.openTitle} onMouseDown={keepFocus} onClick={() => { setArchiveView(false); openSearch(); }}>
                  {SEARCH_ICON}
                </button>
              </>
            )}
          </div>
        </nav>
      )}
      {panes.map((p) => (
        <PaneHost allowClaude={allowClaude} claudeStatus={claudeStatus} onClaudeStatus={setClaudeStatus} onRefreshClaude={refreshClaudeStatus} key={p.key} api={api} pane={p} active={!page && p.key === open} behind={narrow && listShown} released={letGo(p)} toolbar={!page && p.key === open ? toolbar : null} made={made} hooks={hooksFor(p.key)} onMemory={openMemory} />
      ))}
      {memory && <MemoryPage key={memory.folder ?? ""} api={memoryApi} folder={memory.folder}
        toolbar={toolbar} behind={narrow && listShown} onClose={closeMemory} titleOf={(chat) => rows.find((r) => r.chat === chat)?.title ?? null} />}
      {notesOpen && (
        <Suspense fallback={null}>
          <NotesPage api={api} toolbar={toolbar} behind={narrow && listShown} onClose={closeNotes} shelf={noteShelf} />
        </Suspense>
      )}
      {settingsOpen && (
        <Suspense fallback={null}>
          <SettingsPage api={api} toolbar={toolbar} behind={narrow && listShown} onClose={closeSettings} />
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
