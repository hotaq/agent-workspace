import { useEffect, useId, useLayoutEffect, useRef, useState, type MutableRefObject, type ReactNode } from "react";
import { Mark } from "../../ui/Brand.tsx";
import { type Api, type ErrorPayload } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { baseName } from "../folder/folder.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import { DRAG } from "../../app/titlebar.ts";
import { B } from "../../copy/bots.ts";
import { BotAvatar, type BotColour } from "../bots/BotAvatar.tsx";
import type { Bot } from "../bots/listing.ts";

/** A reopened page reads after mutations already sent from the previous view. */
export function orderedMemoryApi(api: Api): Api {
  let writes = Promise.resolve();
  const reads = ["memory_list", "memory_model_list", "memory_folders", "memory_preview"];
  return {
    ...api,
    invoke<R>(command: string, args?: Record<string, unknown>) {
      const result = writes.then(() => api.invoke<R>(command, args));
      if (!reads.includes(command)) writes = result.then(() => {}, () => {});
      return result;
    },
  };
}

/** S28: a memory a bot saved also says who saved it, in which chat, when, and whether the chat had read a file or the web (`outside`) */
type Note = { id: string; text: string; updatedAt: number; engine?: "codex" | "claude"; chatId?: string; createdAt?: number; outside?: boolean; pinned?: boolean };
type NoteRow = Note & { deleted?: true };
type Notes = { notes: NoteRow[]; bytes: number; limit: number };
type List = Notes | ErrorPayload;
/** The two stores of one scope, read and written apart; the page shows them as one group */
type Store = "own" | "model";
type Pair = Record<Store, List>;
/** `memory_folders`: the folders that have a memory, and only counts for the rest (never a name) */
type Folders = { folders: string[]; unreadable: number; hidden: number; failed: string[] };
/** A scope key: "all", "bot:<id>" or "folder:<path>" */
type Panel =
  | { kind: "add"; text: string; who: string }
  | { kind: "change" | "check"; key: string; store: Store; note: NoteRow; text: string; pinned: boolean; wasPinned: boolean; rank: number; ask?: boolean };
type Busy = "save" | "delete" | "trust" | "switch" | "undo";
/** S26 PR 3 `memory_preview`: one owner file and its state, decided by the app (text only when `sent`) */
type FileView = {
  name: "AGENTS.md" | "AGENTS.override.md" | "CLAUDE.md";
  state: "sent" | "missing" | "empty" | "link" | "permissions" | "unreadable" | "too_long" | "secret";
  text: string | null;
  cut: boolean;
};
type Preview = { notes: string; codexFile: FileView | null; codexDir: string | null; claudeFile: FileView };

const L = T.memoryPage;
const encoder = new TextEncoder();
const bytes = (text: string) => encoder.encode(text).length;
const oneLine = (text: string) => text.replace(/[\r\n\t]/g, " ");
const noteChars = 500;
/** S32: pins per scope, both stores together (Rust `PINS_PER_SCOPE`) */
const pinMax = 5;
/** Rust keeps 20 memories a bot saved in one scope; say so two before */
const botAlmost = 18;
const scopeArgs = (key: string) => key.startsWith("bot:") ? { bot: key.slice(4) } : { folder: key === "all" ? null : key.slice(7) };
const listed = (list: List | undefined): list is Notes => list !== undefined && "notes" in list;
const failureOf = (pair: Pair) => !listed(pair.own) ? pair.own : !listed(pair.model) ? pair.model : undefined;
const rankOf = (store: Store, n: Note) => n.pinned ? 0 : n.outside ? 3 : store === "own" ? 1 : 2;
/** "Today", or "Dec 12" (with the year when it is not this one) */
const when = (ms: number) => {
  const d = new Date(ms);
  const now = new Date();
  if (d.toDateString() === now.toDateString()) return "Today";
  return d.toLocaleDateString("en", { month: "short", day: "numeric", ...(d.getFullYear() !== now.getFullYear() && { year: "numeric" }) });
};
/** Each folder by its own name; two of the same name add the folders above until they differ. Never a path. */
export function folderNames(paths: string[]): Map<string, string> {
  const parts = paths.map((p) => p.split(/[/\\]/).filter(Boolean));
  return new Map(paths.map((path, i) => {
    const mine = parts[i]!;
    let n = 1;
    while (n < mine.length && parts.some((other, j) => j !== i && other.slice(-n).join("/") === mine.slice(-n).join("/"))) n++;
    return [path, L.folder(mine[mine.length - 1] ?? baseName(path), mine.slice(-n, -1).reverse())];
  }));
}

const hasAtLine = (text: string) => /^\s*@/m.test(text);
/** S26 PR 3 (owner chose direction A): why the app doesn't send the owner's CLAUDE.md. The app reads it, so a failed check sends nothing. */
const claudeNotSent = {
  link: "it’s a symbolic link. Put the file itself here to send it.",
  permissions: "its permissions let other users change it.",
  unreadable: "Thoth couldn’t read it.",
  too_long: "it’s longer than 32 KiB. Shorten it to send it.",
  secret: "it looks like it holds a key or password. Remove that to send the file.",
} as const;
const codexNotShown = { link: "symbolic link", permissions: "permissions", unreadable: "unreadable" } as const;
const NotSent = ({ why }: { why: string }) => <p className="mem-file-line warn"><Glyph name="no" /><span>Not sent: {why}</span></p>;
const PinIcon = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M6.5 2.5h5l-.7 4.3 2.7 2.7v1.5H4.5V9.5l2.7-2.7z" fill="currentColor" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" /><path d="M9 11v4.5" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" /></svg>;
const CloseIcon = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;

function ReadOnlyPreview({ api, folder, chat, bot }: { api: Api; folder: string | null; chat?: string; bot?: string }) {
  const [preview, setPreview] = useState<Preview | "failed" | null>(null);
  useEffect(() => {
    let active = true;
    // a chat says whose it is; with no chat yet the page names the bot
    api.invoke<Preview>("memory_preview", { folder, ...(chat !== undefined ? { chat } : bot !== undefined && { bot }) }).then(
      (value) => { if (active) setPreview(value); },
      () => { if (active) setPreview("failed"); },
    );
    return () => { active = false; };
  }, [api, folder, chat, bot]);
  if (preview === null) return <p role="status">Loading preview…</p>;
  if (preview === "failed") return <p className="mem-err" role="alert">Couldn’t load the preview. Close and reopen it to try again.</p>;
  const { codexFile: codex, claudeFile: claude } = preview;
  return <>
    <h3>Sent by the app to Codex and Claude</h3>
    <pre>
      {"[The app’s own instructions come first. They aren’t repeated here.]"}
      {preview.notes && `\n\n${preview.notes}`}
    </pre>
    {codex && <div className="mem-file">
      <h3>Your Codex file <code>{preview.codexDir ?? "~/.codex"}/{codex.name}</code> · read-only here</h3>
      {codex.state === "sent"
        ? <><p className="mem-file-line">Codex reads it itself at the start of every new chat.</p>
          <pre>{codex.text}{codex.cut && <>{"\n"}<span>… (cut at 32 KiB)</span></>}</pre></>
        : <p className="mem-file-line">Can’t be shown here ({codexNotShown[codex.state as keyof typeof codexNotShown] ?? codex.state}). Codex may still read it.</p>}
    </div>}
    <div className="mem-file">
      <h3>Your Claude file <code>~/.claude/CLAUDE.md</code> · read-only here</h3>
      {claude.state === "sent"
        ? <><p className="mem-file-line">Sent to Claude in every new chat.</p>
          <pre>{claude.text}</pre>
          {hasAtLine(claude.text ?? "") && <p className="mem-file-line hint">Lines starting with @ are sent as plain text. Thoth doesn’t open the files they name.</p>}</>
        : claude.state === "missing" || claude.state === "empty"
          ? <p className="mem-file-line">{claude.state === "empty" ? "The file is empty" : "There’s no file here"}, so nothing from it is sent.</p>
          : <NotSent why={claudeNotSent[claude.state]} />}
    </div>
  </>;
}

/** One list of everything the bots remember, grouped by who uses it (docs/design/memory-simple) */
export function MemoryPage({ api, folder, chat, bot, fromSettings, show, bots, botsFailed, unsafe, reload, guard, toolbar, behind, onClose, titleOf }: {
  api: Api;
  /** The folder of the chat it was opened from: listed first, and a choice in Add even with no memory */
  folder: string | null;
  /** S33: the chat it was opened from: its bot's memory is in the preview */
  chat?: string;
  /** S33: the bot it was opened for (never Default) */
  bot?: { id: string; name: string };
  /** Opened by "Open memory" in that bot's settings */
  fromSettings?: boolean;
  /** Opened by "Open memory" on a Links card: the All chats memory whose row gets the focus */
  show?: string;
  /** The owner's bots in sidebar order, without the ones being deleted; null until `bot_list` answered */
  bots: Bot[] | null;
  botsFailed?: boolean;
  /** The bot file the app can't read (`bot_list`): memory is off */
  unsafe?: string;
  reload: () => Promise<unknown>;
  /** Leaving with unsaved words is refused (as the bot's settings page does) */
  guard: MutableRefObject<(() => Promise<boolean>) | null>;
  /** The title of the chat a memory was saved in (null: it is not in the list) */
  titleOf?: (chat: string) => string | null;
  toolbar?: ReactNode;
  behind: boolean;
  onClose: (showRing: boolean) => void;
}) {
  const uid = useId();
  const [folders, setFolders] = useState<Folders | "failed" | null>(null);
  const [lists, setLists] = useState<Record<string, Pair>>({});
  const [panel, setPanel] = useState<Panel | null>(null);
  const [busy, setBusy] = useState<Busy | null>(null);
  /** The panel's red line; `dead`: the memory or its bot is gone, so only Cancel is left */
  const [error, setError] = useState<{ text: string; dead?: boolean; secret?: boolean } | null>(null);
  const [undoFailed, setUndoFailed] = useState(false);
  /** Said to screen readers: a memory a bot saved was deleted (no Undo line stands there) */
  const [said, setSaid] = useState("");
  const [writeUnsafe, setWriteUnsafe] = useState<string>();
  /** Scopes found gone at Save: no longer a choice in Add */
  const [gone, setGone] = useState<ReadonlySet<string>>(new Set());
  const [revision, setRevision] = useState(0);
  const [preview, setPreview] = useState(false);
  const inFlight = useRef(false);
  const alive = useRef(true);
  const asked = useRef(new Set<string>());
  const loaded = useRef(false);
  const jumped = useRef(false);
  /** Every bot seen, so the group of a bot deleted under an open panel keeps its heading */
  const known = useRef(new Map<string, Bot>());
  const focus = useRef<{ find: () => HTMLElement | null | undefined; showRing: boolean } | null>(null);
  const close = useRef<HTMLButtonElement>(null);
  const main = useRef<HTMLElement>(null);
  const field = useRef<HTMLTextAreaElement>(null);
  const keyed = useRef(false); // the last press came from the keyboard
  const fromPanel = useRef(false); // the last click was on a button that may take its panel away
  const failed = useRef(false); // a write just failed
  const retried = useRef<{ button: HTMLElement; showRing: boolean; back: boolean } | null>(null); // Try again on the whole page
  const held = useRef<Element | null>(null); // what had focus last inside the page

  const el = (id: string) => document.getElementById(`${uid}-${id}`);
  const rowKey = (key: string, store: Store, id: string) => `${key}|${store}|${id}`;
  const rowId = (key: string, store: Store, id: string) => `row-${encodeURIComponent(rowKey(key, store, id))}`;
  const move = (to: string | (() => HTMLElement | null | undefined), showRing: boolean) => {
    focus.current = { find: typeof to === "string" ? () => el(to) : to, showRing };
  };

  for (const b of bots ?? []) known.current.set(b.id, b);
  const found = folders && folders !== "failed" ? folders : null;
  const names = folderNames([...new Set([...(folder ? [folder] : []), ...(found?.folders ?? [])])]);
  const paths = [...names.keys()].sort((a, b) => Number(b === folder) - Number(a === folder) || names.get(a)!.localeCompare(names.get(b)!));
  const keys = ["all", ...(bots ?? []).map((b) => `bot:${b.id}`), ...paths.map((p) => `folder:${p}`)];

  const readFolders = () => api.invoke<Folders>("memory_folders").then(
    (f) => Array.isArray(f?.folders) ? f : "failed" as const,
    () => "failed" as const,
  );
  const read = (command: string, key: string) => api.invoke<Notes>(command, scopeArgs(key)).then(
    (notes): List => notes,
    (e): List => (e as ErrorPayload | null) ?? { kind: "internal", message: "" },
  );
  const readPair = (key: string) => Promise.all([read("memory_list", key), read("memory_model_list", key)]).then(async ([own, model]): Promise<Pair> => {
    // the bot may be gone: ask who the bots are again first, so a deleted one never shows as a failure
    if (alive.current && [own, model].some((l) => !listed(l) && l.kind === "memory_not_allowed")) await reload();
    return { own, model };
  });
  const refresh = (key: string) => readPair(key).then((pair) => { if (alive.current) setLists((all) => ({ ...all, [key]: pair })); });

  useEffect(() => {
    alive.current = true;
    void readFolders().then((f) => { if (alive.current) setFolders(f); });
    return () => { alive.current = false; };
  }, [api]); // eslint-disable-line react-hooks/exhaustive-deps
  // each scope is asked once, as soon as it is known
  useEffect(() => {
    for (const key of keys) {
      if (asked.current.has(key)) continue;
      asked.current.add(key);
      void refresh(key);
    }
  });

  if (bots !== null && folders !== null && keys.every((k) => lists[k])) loaded.current = true;
  const listUnsafe = Object.values(lists).flatMap((p) => [p.own, p.model]).find((l): l is ErrorPayload => !listed(l) && l.kind === "bot_unsafe");
  const unsafeFile = (unsafe ?? writeUnsafe ?? (listUnsafe && (listUnsafe.path ?? "bots.json")))?.split(/[/\\]/).pop();
  const dirty = panel?.kind === "add" ? panel.text.trim() !== ""
    : panel?.kind === "change" && (panel.text !== panel.note.text || panel.pinned !== !!panel.note.pinned);
  // words being written stay on the screen until the owner lets them go
  const off = unsafeFile !== undefined && !dirty;
  const answered = keys.filter((k) => lists[k]);
  const allFailed = loaded.current && answered.every((k) => !listed(lists[k]!.own) && !listed(lists[k]!.model));
  const failedAll = (botsFailed && bots === null) || allFailed;

  const choices = [
    { key: "all", label: L.forEvery },
    ...(bots ?? []).map((b) => ({ key: `bot:${b.id}`, label: L.forBot(b.name) })),
    ...paths.map((p) => ({ key: `folder:${p}`, label: L.forFolder(names.get(p)!) })),
  ].filter((c) => !gone.has(c.key));
  const botKey = bot && `bot:${bot.id}`;

  const groups = [...keys, ...(panel && panel.kind !== "add" && !keys.includes(panel.key) ? [panel.key] : [])].flatMap((key) => {
    const pair = lists[key];
    if (!pair) return [];
    const failure = failureOf(pair);
    const items = (["own", "model"] as const).flatMap((store) => {
      const list = pair[store];
      return listed(list) ? list.notes.map((note) => ({ store, note })) : [];
    });
    const rank = ({ store, note }: (typeof items)[number]) =>
      panel && panel.kind !== "add" && panel.key === key && panel.store === store && panel.note.id === note.id ? panel.rank : rankOf(store, note);
    items.sort((a, b) => rank(a) - rank(b));
    const open = panel !== null && panel.kind !== "add" && panel.key === key;
    if (!items.length && !failure && !open && !(fromSettings && key === botKey)) return [];
    return [{ key, pair, items, failure }];
  });

  const patch = (key: string, store: Store, change: (notes: NoteRow[]) => NoteRow[], grew = 0) => setLists((all) => {
    const list = all[key]?.[store];
    return listed(list) ? { ...all, [key]: { ...all[key]!, [store]: { ...list, notes: change(list.notes), bytes: list.bytes + grew } } } : all;
  });
  const replace = (key: string, store: Store, old: Note, next: Note) =>
    patch(key, store, (notes) => notes.map((n) => n.id === old.id ? next : n), bytes(next.text) - bytes(old.text));

  const write = async (what: Busy, run: () => Promise<void>, fail: (kind: string) => void) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setBusy(what);
    setError(null);
    setSaid("");
    setUndoFailed(false);
    try {
      await run();
      setRevision((n) => n + 1);
    } catch (e) {
      const { kind = "internal", path } = (e ?? {}) as Partial<ErrorPayload>;
      if (kind === "bot_unsafe") setWriteUnsafe(path ?? "bots.json");
      failed.current = true;
      fail(kind);
    } finally {
      inFlight.current = false;
      setBusy(null);
    }
  };
  const failPanel = (kind: string, other: string) => {
    setError(kind === "bot_unsafe" ? { text: B.unsafe }
      : kind === "memory_pin_limit" && other !== L.pinFailed ? { text: L.pinsFull(pinMax) }
      : { text: L.error[kind] ?? other, dead: kind === "memory_not_found" || kind === "memory_not_allowed", secret: kind === "secret_detected" });
    if (kind === "memory_not_allowed") void reload();
  };

  const switchWords = (kind: string) => kind === "memory_unsafe" ? L.switchUnreadable : L.switchFailed;

  /** Another panel: an unchanged one closes, a changed one stays and says why */
  const open = (next: Panel, showRing: boolean) => {
    if (inFlight.current) return;
    if (dirty) return void refuse(showRing);
    setError(null);
    setSaid("");
    setPanel(next);
    move(next.kind === "check" ? "cancel" : "field", showRing);
  };
  const refuse = (showRing: boolean) => {
    setError({ text: L.finishFirst, dead: error?.dead });
    move("field", showRing);
  };
  const openAdd = (showRing: boolean) => open({ kind: "add", text: "", who: fromSettings && botKey && choices.some((c) => c.key === botKey) ? botKey : "all" }, showRing);
  const openNote = (key: string, store: Store, note: NoteRow, showRing: boolean) => open({
    kind: note.outside ? "check" : "change", key, store, note, text: note.text, pinned: !!note.pinned, wasPinned: !!note.pinned, rank: rankOf(store, note),
  }, showRing);
  const cancel = (showRing: boolean) => {
    if (inFlight.current || !panel) return;
    if (panel.kind === "add") move("add", showRing);
    else {
      move(rowId(panel.key, panel.store, panel.note.id), showRing);
      if (error?.dead) void refresh(panel.key);
    }
    setPanel(null);
    setError(null);
  };
  /** Cancel or Esc on "Delete this memory?": back to the panel, on Delete */
  const unask = (showRing: boolean) => {
    if (inFlight.current || !panel || panel.kind === "add") return;
    move("delete", showRing);
    setPanel({ ...panel, ask: false });
    setError(null);
  };

  const saveAdd = (p: Extract<Panel, { kind: "add" }>, showRing: boolean) => {
    // never "every bot" for a choice that is gone: neither `bot` nor `folder` means every chat
    if (!choices.some((c) => c.key === p.who)) return;
    void write("save", async () => {
      const note = await api.invoke<Note>("memory_add", { ...scopeArgs(p.who), text: p.text.trim() });
      move(rowId(p.who, "own", note.id), showRing);
      if (listed(lists[p.who]?.own)) patch(p.who, "own", (notes) => [...notes, note], bytes(note.text));
      else await refresh(p.who);
      setPanel(null);
    }, (kind) => {
      if (kind !== "memory_not_allowed" && kind !== "folder_refused") return failPanel(kind, L.saveFailed);
      setGone((all) => new Set(all).add(p.who));
      void reload();
    });
  };
  const saveChange = (p: Exclude<Panel, { kind: "add" }>, showRing: boolean) => {
    const text = p.text.trim();
    const newText = text !== p.note.text;
    const newPin = p.pinned !== !!p.note.pinned;
    if (!newText && !newPin) return cancel(showRing);
    let saved = false;
    void write("save", async () => {
      let note = p.note;
      if (newText) {
        // an edit by you makes a bot's memory yours: Rust clears the tag
        const next = await api.invoke<Note>(p.store === "model" ? "memory_model_edit" : "memory_edit", { ...scopeArgs(p.key), id: note.id, text });
        replace(p.key, p.store, note, next);
        note = next;
        saved = true;
        setPanel({ ...p, note, text: note.text });
      }
      if (newPin) {
        const next = await api.invoke<Note>("memory_set_pinned", { ...scopeArgs(p.key), id: note.id, pinned: p.pinned });
        replace(p.key, p.store, note, next);
        note = next;
      }
      move(rowId(p.key, p.store, note.id), showRing);
      setPanel(null);
    }, (kind) => failPanel(kind, saved ? L.pinFailed : newText ? L.saveFailed : switchWords(kind)));
  };
  const save = (showRing: boolean) => {
    if (!panel || error?.dead) return;
    const length = [...panel.text].length;
    if (!panel.text.trim() || length > noteChars) return;
    if (panel.kind === "add") saveAdd(panel, showRing);
    else saveChange(panel, showRing);
  };
  const remove = (showRing: boolean) => {
    if (inFlight.current || !panel || panel.kind === "add") return;
    const p = panel;
    // a bot's memory has no restore, so it asks first
    if (p.store === "model" && !p.ask) {
      move("cancel", showRing);
      setError(null);
      return setPanel({ ...p, ask: true });
    }
    const rows = [...main.current!.querySelectorAll<HTMLElement>("li[data-row]:not([data-gone])")];
    const at = rows.findIndex((r) => r.dataset.row === rowKey(p.key, p.store, p.note.id));
    const near = (rows[at + 1] ?? rows[at - 1])?.dataset.row;
    void write("delete", async () => {
      await api.invoke(p.store === "model" ? "memory_model_delete" : "memory_delete", { ...scopeArgs(p.key), id: p.note.id });
      // one Undo at a time: an earlier one goes
      setLists((all) => Object.fromEntries(Object.entries(all).map(([key, pair]) => [key, listed(pair.own) ? { ...pair, own: { ...pair.own, notes: pair.own.notes.filter((n) => !n.deleted) } } : pair])));
      if (p.store === "own") {
        move("undo", showRing);
        patch(p.key, "own", (notes) => notes.map((n) => n.id === p.note.id ? { ...p.note, deleted: true } : n), -bytes(p.note.text));
      } else {
        move(near ? `row-${encodeURIComponent(near)}` : "add", showRing);
        patch(p.key, "model", (notes) => notes.filter((n) => n.id !== p.note.id), -bytes(p.note.text));
        setSaid(L.deleted);
      }
      setPanel(null);
    }, (kind) => failPanel(kind, L.deleteFailed));
  };
  const restore = (key: string, note: NoteRow, showRing: boolean) => {
    const list = lists[key]?.own;
    if (!listed(list)) return;
    const at = list.notes.slice(0, list.notes.indexOf(note)).filter((n) => !n.deleted).length;
    void write("undo", async () => {
      const back = await api.invoke<Note>("memory_restore", { ...scopeArgs(key), text: note.text, at });
      move(rowId(key, "own", back.id), showRing);
      patch(key, "own", (notes) => notes.map((n) => n.id === note.id ? back : n), bytes(back.text));
    }, () => setUndoFailed(true));
  };
  const trust = (p: Exclude<Panel, { kind: "add" }>, showRing: boolean) => void write("trust", async () => {
    const kept = await api.invoke<Note>("memory_keep_as_mine", { ...scopeArgs(p.key), id: p.note.id });
    move(rowId(p.key, p.store, kept.id), showRing);
    replace(p.key, p.store, p.note, kept);
    setPanel(null);
  }, (kind) => failPanel(kind, L.trustFailed));
  /** Check has no Save: a pinned memory that waits is unpinned at once, and not pinned again until trusted */
  const unpin = (p: Exclude<Panel, { kind: "add" }>) => void write("switch", async () => {
    const next = await api.invoke<Note>("memory_set_pinned", { ...scopeArgs(p.key), id: p.note.id, pinned: false });
    replace(p.key, p.store, p.note, next);
    setPanel({ ...p, note: next, pinned: false });
  }, (kind) => failPanel(kind, switchWords(kind)));

  /** Try again: the button keeps focus while it runs; gone, focus goes to the first row it brought back */
  const after = (button: HTMLElement, showRing: boolean, first: () => HTMLElement | null | undefined) =>
    move(() => button.isConnected ? button : first(), showRing);
  const retryGroup = (key: string, button: HTMLElement, showRing: boolean) => void readPair(key).then((pair) => {
    if (!alive.current) return;
    after(button, showRing, () => el(`list-${encodeURIComponent(key)}`)?.querySelector("button"));
    setLists((all) => ({ ...all, [key]: pair }));
  });
  const retryFolders = (button: HTMLElement, showRing: boolean) => void readFolders().then((f) => {
    if (!alive.current) return;
    after(button, showRing, () => main.current?.querySelector<HTMLElement>('[data-scope^="folder:"] li button'));
    setFolders(f);
  });
  /** The folders and every list, read again */
  const readAll = (back?: () => void) => Promise.all([readFolders(), Promise.all(keys.map(readPair))]).then(([f, pairs]) => {
    if (!alive.current) return;
    back?.();
    setWriteUnsafe(undefined);
    setFolders(f);
    // added to what is there: a bot that came back while this ran has its own answer already
    setLists((all) => ({ ...all, ...Object.fromEntries(keys.map((k, i) => [k, pairs[i]!])) }));
  });
  // the sidebar's Try again read the bot file: what this page was refused for it is asked again (I90)
  const refused = useRef(unsafe);
  useEffect(() => {
    const before = refused.current;
    refused.current = unsafe;
    if (before !== undefined && unsafe === undefined) void readAll();
  }, [unsafe]); // eslint-disable-line react-hooks/exhaustive-deps
  const retryAll = (button: HTMLElement, showRing: boolean) => {
    const again = { button, showRing, back: false as boolean };
    retried.current = again;
    // what left the page is forgotten, so it is asked again if it comes back
    for (const k of asked.current) if (!keys.includes(k)) asked.current.delete(k);
    setLists((all) => Object.fromEntries(Object.entries(all).filter(([k]) => keys.includes(k))));
    void reload().then(() => readAll(() => { again.back = true; }));
  };

  // a layout effect: the frame that draws a saved memory already has the guard that lets the page go
  useLayoutEffect(() => {
    guard.current = () => {
      if (!dirty) return Promise.resolve(true);
      refuse(true);
      return Promise.resolve(false);
    };
    return () => { guard.current = null; };
  });
  useLayoutEffect(() => {
    if (close.current) return focusWithDeferredRing(close.current);
  }, []);
  // from a bot's settings: its heading
  useLayoutEffect(() => {
    if (!fromSettings || jumped.current || !loaded.current) return;
    const heading = el(`head-${encodeURIComponent(botKey ?? "")}`);
    if (!heading) return;
    jumped.current = true;
    heading.scrollIntoView?.({ block: "start" });
    focusWithDeferredRing(heading, { preventScroll: true, showRing: false });
  });
  // from a Links card: that memory's row
  useLayoutEffect(() => {
    if (show === undefined || jumped.current || !loaded.current) return;
    const row = el(rowId("all", "own", show)) ?? el(rowId("all", "model", show));
    if (!row) return;
    jumped.current = true;
    row.scrollIntoView?.({ block: "center" });
    focusWithDeferredRing(row, { showRing: true });
  });
  useLayoutEffect(() => {
    const box = field.current;
    if (!box) return;
    box.style.height = "auto";
    box.style.height = `${box.scrollHeight}px`;
  });
  // the whole page tried again: its button goes before the lists are all back, so the first row is waited for
  useLayoutEffect(() => {
    const again = retried.current;
    if (!again) return;
    const at = document.activeElement;
    if (at !== document.body && at !== close.current && at !== again.button) retried.current = null; // the owner moved on
    else if (again.back && keys.every((k) => lists[k])) {
      retried.current = null;
      after(again.button, again.showRing, () => main.current?.querySelector<HTMLElement>("li[data-row] button"));
    } else if (at === document.body && close.current) focusWithDeferredRing(close.current, { showRing: again.showRing });
  });
  useLayoutEffect(() => {
    if (!focus.current || behind) return; // an inert page takes no focus: it waits for the chat list to close
    const { find, showRing } = focus.current;
    focus.current = null;
    // never the page itself
    const target = find() ?? el("add") ?? close.current;
    if (!target) return;
    focusWithDeferredRing(target, { preventScroll: false, showRing });
    if (target instanceof HTMLTextAreaElement) target.setSelectionRange(target.value.length, target.value.length);
  });

  // after a failed write the pressed button may be gone or off: focus never falls to the page
  useLayoutEffect(() => {
    if (!failed.current || busy !== null) return;
    failed.current = false;
    const at = document.activeElement;
    if (at !== document.body && !at?.matches(":disabled")) return;
    const next = main.current?.querySelector<HTMLElement>("[data-panel] select") ?? el("cancel") ?? main.current?.querySelector<HTMLElement>(".mem-retry");
    if (next) focusWithDeferredRing(next, { preventScroll: false, showRing: keyed.current });
  });

  // what had focus left the page (a gone memory after the next read): focus never falls to the page
  useLayoutEffect(() => {
    if (!held.current || held.current.isConnected || document.activeElement !== document.body) return;
    held.current = null;
    const next = main.current?.querySelector<HTMLElement>("li[data-row] button") ?? el("add") ?? close.current;
    if (next) focusWithDeferredRing(next, { preventScroll: false, showRing: keyed.current });
  });

  const source = (n: Note) => n.engine === undefined
    ? L.byYou(when(n.updatedAt))
    : L.bySaver(n.engine === "claude" ? T.engine.claude : T.engine.codex, (n.chatId !== undefined && titleOf?.(n.chatId)) || null, when(n.createdAt ?? n.updatedAt));
  const line = error && <p className="field-err" role="alert" id={`${uid}-error`}>{error.text}</p>;
  const click = (run: (showRing: boolean) => void) => (e: React.MouseEvent) => run(e.detail === 0);

  const textbox = (p: Exclude<Panel, { kind: "check" }>, label?: string) => {
    const length = [...p.text].length;
    return <>
      <textarea ref={field} id={`${uid}-field`} className="field" rows={1} maxLength={2 * (noteChars + 1)} aria-label={label}
        aria-invalid={error?.secret || undefined} aria-describedby={error ? `${uid}-error` : undefined}
        value={p.text} readOnly={busy !== null || error?.dead}
        onChange={(event) => {
          setPanel({ ...p, text: oneLine(event.target.value) } as Panel);
          if (!error?.dead) setError(null);
        }}
        onKeyDown={(event) => {
          if (event.key !== "Enter" || event.nativeEvent.isComposing || event.keyCode === 229) return; // 229: Enter that confirms Thai IME text
          event.preventDefault();
          save(true);
        }} />
      {length >= 450 && <p className="count" data-over={length > noteChars || undefined}>{L.count(length)}</p>}
    </>;
  };
  const saveButton = (p: Panel, blocked = false) => <button type="button" className="act" aria-disabled={busy === "save" || undefined}
    disabled={blocked || !p.text.trim() || [...p.text].length > noteChars} onClick={click(save)}>{L.save}</button>;
  const cancelButton = (run: (showRing: boolean) => void) => <button type="button" className="act quiet" id={`${uid}-cancel`} onClick={click(run)}>{L.cancel}</button>;

  const addPanel = (p: Extract<Panel, { kind: "add" }>) => {
    const lost = !choices.some((c) => c.key === p.who);
    return <div className="mem-panel" data-panel role="group" aria-label={L.add}>
      <label htmlFor={`${uid}-field`}>{L.addLabel}</label>
      {textbox(p)}
      {line}
      {lost && <p className="field-err" role="alert">{p.who.startsWith("bot:") ? L.botGone : L.folderGone(names.get(p.who.slice(7)) ?? L.folder(baseName(p.who.slice(7)), []))}</p>}
      <div className="bar">
        <span className="bot-select">
          <select className="field" aria-label={L.who} value={lost ? "" : p.who} onChange={(e) => { setPanel({ ...p, who: e.target.value }); setError(null); }}>
            {lost && <option value="" disabled>{L.chooseWho}</option>}
            {choices.map((c) => <option key={c.key} value={c.key}>{c.label}</option>)}
          </select>
          <Chevron to="down" />
        </span>
        {cancelButton(cancel)}
        {saveButton(p, lost)}
      </div>
    </div>;
  };

  const notePanel = (p: Exclude<Panel, { kind: "add" }>, pins: number) => {
    if (p.ask) {
      return <div className="mem-panel" data-panel role="group" aria-label={L.deleteThis} aria-describedby={`${uid}-words ${uid}-src`}>
        <p className="words" id={`${uid}-words`}>{p.note.text}</p>
        <p className="src" id={`${uid}-src`}>{L.ask}</p>
        {line}
        <div className="bar">
          {cancelButton(error?.dead ? cancel : unask)}
          {!error?.dead && <button type="button" className="act danger" aria-disabled={busy === "delete" || undefined} onClick={click(remove)}>{L.delete}</button>}
        </div>
      </div>;
    }
    const full = pins >= pinMax && !p.pinned && !p.note.pinned;
    const check = p.kind === "check";
    const on = check ? busy !== "switch" && !!p.note.pinned : p.pinned;
    const locked = check ? !p.note.pinned : full;
    return <div className="mem-panel" data-panel role="group" aria-label={check ? L.checkThis : L.changeThis}
      aria-describedby={check ? `${uid}-words ${uid}-src` : undefined}>
      {p.kind === "check" ? <p className="words" id={`${uid}-words`}>{p.note.text}</p> : textbox(p as Exclude<Panel, { kind: "check" }>, L.field)}
      <p className="src" id={`${uid}-src`}>
        {source(p.note)}{check && <>. {L.outside}{p.note.pinned && ` ${L.outsidePinned}`}</>}
      </p>
      {check && p.wasPinned && !p.note.pinned && <p className="src" id={`${uid}-why`} role="status">{L.unpinned}</p>}
      {(!check || p.wasPinned) && !error?.dead && <div className="mem-switch">
        <span>{L.switch}{!check && full && <small id={`${uid}-why`}>{L.pinsFull(pinMax)}</small>}</span>
        <button type="button" className="sw" role="switch" aria-checked={on} aria-label={L.switch} aria-disabled={locked || busy !== null || undefined}
          aria-describedby={locked ? `${uid}-why` : undefined}
          onClick={() => {
            if (locked || inFlight.current) return;
            if (check) unpin(p);
            else setPanel({ ...p, pinned: !p.pinned });
          }} />
      </div>}
      {line}
      <div className="bar">
        {!error?.dead && <button type="button" className="act quiet flat" id={`${uid}-delete`} aria-disabled={busy === "delete" || undefined} onClick={click(remove)}>{L.delete}</button>}
        {cancelButton(cancel)}
        {!error?.dead && (check
          ? <button type="button" className="act quiet" aria-disabled={busy === "trust" || undefined} onClick={click((ring) => trust(p, ring))}>{L.trust}</button>
          : saveButton(p))}
      </div>
    </div>;
  };

  const title = (key: string, one: boolean) => {
    if (key === "all") return <>{L.everyBot(one)}</>;
    if (key.startsWith("folder:")) return <><Glyph name="folder" />{L.anyBot(names.get(key.slice(7)) ?? L.folder(baseName(key.slice(7)), []), one)}</>;
    const b = known.current.get(key.slice(4));
    return <>{b && <BotAvatar role={b.role} colour={(b.color >= 1 && b.color <= 8 ? b.color : 8) as BotColour} size={24} />}{L.onlyBot(b?.name ?? bot?.name ?? "", one)}</>;
  };
  const tryAgain = (run: (button: HTMLElement, showRing: boolean) => void) =>
    <button type="button" className="act quiet mem-retry" onClick={(e) => run(e.currentTarget, e.detail === 0)}>{L.tryAgain}</button>;

  const ready = loaded.current && !off && !failedAll;
  const folderTrouble = folders === "failed" || !!found && (found.unreadable > 0 || found.failed.length > 0);
  const hidden = found?.hidden ?? 0;
  const empty = ready && groups.length === 0 && !folderTrouble && hidden === 0;
  const adding = panel?.kind === "add" ? panel : null;
  const addButton = <button type="button" className="act quiet add" id={`${uid}-add`} onClick={click(openAdd)}>{L.add}</button>;
  const current = bot && (bots?.find((b) => b.id === bot.id)?.name ?? bot.name);

  return <section className="pane mem" inert={behind || undefined} aria-label="Memory" onFocusCapture={(event) => { held.current = event.target; }} onKeyDown={(event) => {
    if (event.key !== "Escape" || event.nativeEvent.isComposing || event.keyCode === 229) return;
    event.stopPropagation();
    if (!panel || !ready) onClose(true);
    else if (panel.kind !== "add" && panel.ask && !error?.dead) unask(true);
    else cancel(true);
  }}>
    <header {...DRAG}>
      {toolbar}
      <h1><Mark />{T.app}</h1><span className="chat-name">Memory</span>
      <button type="button" ref={close} className="icon memory-close" aria-label="Close Memory"
        onClick={(e) => onClose(e.detail === 0)}>{CloseIcon}</button>
    </header>
    {/* a key still held, or a second click, presses nothing that the first press put under it */}
    <main ref={main} onMouseDownCapture={(event) => {
      // the second press of a double click often lands on a blank part: focus stays in the panel
      const inPanel = document.activeElement?.closest("[data-panel]");
      if (event.detail > 1 && (inPanel || fromPanel.current) && !(event.target as Element).closest("textarea,select")) event.preventDefault();
    }} onKeyDownCapture={(event) => {
      keyed.current = true;
      if (event.key === "Enter" && event.repeat) { event.preventDefault(); event.stopPropagation(); }
    }} onClickCapture={(event) => {
      const at = event.target as Element;
      if (event.detail > 1 && at.closest("li,[data-panel]")) { event.preventDefault(); event.stopPropagation(); return; }
      keyed.current = event.detail === 0;
      fromPanel.current = !!(event.detail && at.closest("[data-panel] button, .mem-gone button"));
      // WebKit leaves a clicked button unfocused, and Esc only works from inside the page
      const pressed = event.detail && at.closest<HTMLElement>("[data-panel] button");
      if (pressed) focusWithDeferredRing(pressed);
    }}>
      <div className="col">
        <div className="mem-head">
          <h2>{L.title}</h2>
          {ready && !empty && !adding && addButton}
        </div>
        {off ? <div className="mem-err" role="alert">
          <p>{B.unsafe}</p><p>{L.fileKept(unsafeFile!)}</p>
          {tryAgain(retryAll)}
        </div>
        : failedAll ? <div className="mem-err" role="alert"><p>{L.cantLoad}</p>{tryAgain(retryAll)}</div>
        : !loaded.current ? <p className="mem-lead" role="status">{L.loading}</p>
        : <>
          <p className="mem-lead">{empty ? L.empty : L.lead}</p>
          {adding ? addPanel(adding) : empty && <div className="mem-empty">
            <p>{L.forExample}</p>
            <p className="say">{L.example}</p>
            {addButton}
          </div>}
          {groups.map(({ key, pair, items, failure }) => {
            const id = encodeURIComponent(key);
            const { own, model } = pair;
            const pins = items.filter(({ note }) => !note.deleted && note.pinned).length;
            return <section key={key} className="mem-group" data-scope={key}>
              <h3 id={`${uid}-head-${id}`} tabIndex={-1}>{title(key, items.filter(({ note }) => !note.deleted).length === 1)}</h3>
              <ul className="mem-list" id={`${uid}-list-${id}`} aria-labelledby={`${uid}-head-${id}`}>
                {items.map(({ store, note }) => {
                  const row = rowKey(key, store, note.id);
                  if (panel && panel.kind !== "add" && panel.key === key && panel.store === store && panel.note.id === note.id) {
                    return <li key={row} data-row={row}>{notePanel(panel, pins)}</li>;
                  }
                  if (note.deleted) {
                    return <li key={row} data-row={row} data-gone>
                      <div className="mem-gone">
                        <span role="status">{L.deleted}</span>
                        <button type="button" className="mini" id={`${uid}-undo`} aria-disabled={busy === "undo" || undefined}
                          onClick={click((ring) => restore(key, note, ring))}>{L.undo}</button>
                      </div>
                      {undoFailed && <p className="field-err" role="alert">{L.undoFailed}</p>}
                    </li>;
                  }
                  return <li key={row} data-row={row}>
                    <button type="button" className="mem-row" id={`${uid}-${rowId(key, store, note.id)}`} aria-expanded="false"
                      onClick={click((ring) => openNote(key, store, note, ring))}>
                      <span className="txt">{note.text}{note.outside && <span className="src">{L.notChecked}</span>}</span>
                      {note.pinned && <span className="pinmark">{PinIcon}<span className="sr">{L.readFirst}</span></span>}
                      {note.outside && <span className="mini">{L.check}</span>}
                    </button>
                  </li>;
                })}
              </ul>
              {!items.length && !failure && <p className="mem-lead">{L.nothingHere}</p>}
              {listed(own) && own.bytes >= 0.9 * own.limit && <p className="mem-lead">{L.almostFullOwn}</p>}
              {listed(model) && (model.bytes >= 0.9 * model.limit || model.notes.length >= botAlmost) && <p className="mem-lead">{L.almostFullBot}</p>}
              {failure && <div className="mem-err" role="alert">
                <p>{failure.kind === "folder_refused" ? L.cantOpenFolder(names.get(key.slice(7)) ?? "folder") : L.cantLoadGroup}</p>
                {tryAgain((button, ring) => retryGroup(key, button, ring))}
              </div>}
            </section>;
          })}
          {folderTrouble && <div className="mem-err" role="alert"><p>{L.cantReadFolders}</p>{tryAgain(retryFolders)}</div>}
          {hidden > 0 && <p className="mem-new-only">{L.hidden(hidden)}</p>}
          <p className="sr" role="status">{said}</p>
          <p className="mem-new-only">{L.newChats}</p>
          <details className="sees" onToggle={(e) => setPreview(e.currentTarget.open)}>
            <summary><Chevron to="right" />{L.reads}</summary>
            {preview && <>
              <p className="mem-lead">{L.readsFor(current, folder ? baseName(folder) : undefined)}</p>
              <ReadOnlyPreview key={revision} api={api} folder={folder} chat={chat} bot={bot?.id} />
            </>}
          </details>
        </>}
      </div>
    </main>
  </section>;
}
