import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Mark } from "../../ui/Brand.tsx";
import { type Api, type ErrorPayload } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { baseName } from "../folder/folder.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import { DRAG } from "../../app/titlebar.ts";
import { B } from "../../copy/bots.ts";

/** A reopened page or scope reads after mutations already sent from the previous view. */
export function orderedMemoryApi(api: Api): Api {
  let writes = Promise.resolve();
  return {
    ...api,
    invoke<T>(command: string, args?: Record<string, unknown>) {
      const result = writes.then(() => api.invoke<T>(command, args));
      if (command !== "memory_list" && command !== "memory_model_list" && command !== "memory_preview") {
        writes = result.then(() => {}, () => {});
      }
      return result;
    },
  };
}

/** S28: a memory the model saved also says who saved it, in which chat, when, and whether the chat had read a file or the web (`outside`) */
type Note = { id: string; text: string; updatedAt: number; engine?: "codex" | "claude"; chatId?: string; createdAt?: number; outside?: boolean; pinned?: boolean };
type NoteRow = Note & { deleted?: true };
type Notes = { notes: NoteRow[]; bytes: number; limit: number };
type Edit = { note: NoteRow | null; text: string };
type Change =
  | { kind: "save"; edit: Edit; showRing: boolean }
  | { kind: "delete" | "restore"; note: NoteRow; showRing: boolean };
type Failure = { kind: string; change: Change };
/** S26 PR 3 `memory_preview`: one owner file and its state, decided by the app (text only when `sent`) */
type FileView = {
  name: "AGENTS.md" | "AGENTS.override.md" | "CLAUDE.md";
  state: "sent" | "missing" | "empty" | "link" | "permissions" | "unreadable" | "too_long" | "secret";
  text: string | null;
  cut: boolean;
};
type Preview = { notes: string; codexFile: FileView | null; codexDir: string | null; claudeFile: FileView };

const encoder = new TextEncoder();
const bytes = (text: string) => encoder.encode(text).length;
const fmt = new Intl.NumberFormat("en");
const oneLine = (text: string) => text.replace(/[\r\n\t]/g, " ");
const noteChars = 500;
const full = "full: shorten or delete a memory to add one";
const secret = "This looks like a key or token, so it wasn’t saved. Keep secrets out of memory: Codex and Claude would read it in every new chat.";
/** S26 PR 3 (owner chose direction A): why the app doesn't send the owner's CLAUDE.md. The app reads it, so a failed check sends nothing. */
const claudeNotSent = {
  link: "it’s a symbolic link. Put the file itself here to send it.",
  permissions: "its permissions let other users change it.",
  unreadable: "Thoth couldn’t read it.",
  too_long: "it’s longer than 32 KiB. Shorten it to send it.",
  secret: "it looks like it holds a key or password. Remove that to send the file.",
} as const;
const codexNotShown = { link: "symbolic link", permissions: "permissions", unreadable: "unreadable" } as const;
const isModel = (n: Note) => n.engine !== undefined;
/** "Today", or "Dec 12" (with the year when it is not this one) */
const when = (ms: number) => {
  const d = new Date(ms);
  const now = new Date();
  if (d.toDateString() === now.toDateString()) return "Today";
  return d.toLocaleDateString("en", { month: "short", day: "numeric", ...(d.getFullYear() !== now.getFullYear() && { year: "numeric" }) });
};
const hasAtLine = (text: string) => /^\s*@/m.test(text);
const NotSent = ({ why }: { why: string }) => <p className="mem-file-line warn"><Glyph name="no" /><span>Not sent: {why}</span></p>;

const EditIcon = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M3.5 14.5l.8-3.2 7.9-7.9 2.4 2.4-7.9 7.9-3.2.8z" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" /></svg>;
const MoreIcon = <svg viewBox="0 0 18 18" aria-hidden="true"><circle cx="4.5" cy="9" r="1.3" fill="currentColor" /><circle cx="9" cy="9" r="1.3" fill="currentColor" /><circle cx="13.5" cy="9" r="1.3" fill="currentColor" /></svg>;
/** S32: outline in "Pin to every new chat", filled where a memory is pinned */
const pinIcon = (filled: boolean) => <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M6.5 2.5h5l-.7 4.3 2.7 2.7v1.5H4.5V9.5l2.7-2.7z" fill={filled ? "currentColor" : "none"} stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" /><path d="M9 11v4.5" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" /></svg>;
/** S32: pins per scope, owner and model stores together (Rust `PINS_PER_SCOPE`) */
const pinMax = 5;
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

function MemoryNotes({ api, scope, who, panelId, tabId, onWrite, titleOf }: {
  api: Api;
  /** The title of the chat a memory was saved in (null: not in the list) */
  titleOf?: (chat: string) => string | null;
  /** One tab's memory: All chats (`folder: null`), a folder's, or a bot's (Rust takes one of the two). Fixed for its life */
  scope: { folder: string | null } | { bot: string };
  /** The bot's name, on its tab */
  who?: string;
  panelId: string;
  tabId: string;
  onWrite: () => void;
}) {
  const [data, setData] = useState<Notes | null>(null);
  /** What the model saved here (its own store, so it never counts in the meter nor in `at` of a restore) */
  const [model, setModel] = useState<Note[]>([]);
  /** The model's list has answered (or failed); until then "No memories yet" would be a guess */
  const [modelRead, setModelRead] = useState(false);
  const [readFailed, setReadFailed] = useState<Partial<ErrorPayload> | null>(null);
  const folder = "folder" in scope ? scope.folder : null;
  const [load, setLoad] = useState(0);
  const [edit, setEdit] = useState<Edit | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<Failure | null>(null);
  /** A model memory was deleted: said to screen readers and in a line, since it has no Undo */
  const [gone, setGone] = useState(false);
  /** A model memory waits for "Delete this memory?" (it has no Undo, so it asks first) */
  const [ask, setAsk] = useState<string | null>(null);
  const [fullKind, setFullKind] = useState<string | null>(null);
  /** S32: the row whose ⋯ menu is open */
  const [menu, setMenu] = useState<string | null>(null);
  /** S32: a tagged memory waits for "Pin this?" (Security: always asked, Cancel first) */
  const [pinAsk, setPinAsk] = useState<string | null>(null);
  const [keepAsk, setKeepAsk] = useState<string | null>(null);
  /** S32: why the last pin or unpin did not happen (an error kind) */
  const [pinFail, setPinFail] = useState<string | null>(null);
  const menuRing = useRef(false);
  const inFlight = useRef(false);
  const focus = useRef<{ id: string; showRing: boolean } | null>(null);

  useEffect(() => {
    let active = true;
    api.invoke<Notes>("memory_list", { ...scope }).then(
      (notes) => { if (active) setData(notes); },
      (error) => { if (active) setReadFailed((error as ErrorPayload | null) ?? {}); },
    );
    // the model's memories are their own store: they come when they come, and a failed read of it never blocks yours
    api.invoke<Notes>("memory_model_list", { ...scope }).then(
      (m) => { if (active) { setModel(m.notes); setModelRead(true); } },
      () => { if (active) setModelRead(true); },
    );
    return () => { active = false; };
  }, [api, load]); // eslint-disable-line react-hooks/exhaustive-deps

  useLayoutEffect(() => {
    if (!focus.current) return;
    const { id, showRing } = focus.current;
    focus.current = null;
    const element = document.getElementById(id);
    const target = element instanceof HTMLButtonElement && element.disabled ? document.getElementById(tabId) : element;
    if (target) focusWithDeferredRing(target, { preventScroll: false, showRing });
  });

  useLayoutEffect(() => {
    if (menu === null) return;
    const first = document.getElementById(`${panelId}-more-${menu}`)?.closest("li")?.querySelector<HTMLButtonElement>(".menu .mi:not(:disabled)");
    if (first) focusWithDeferredRing(first, { showRing: menuRing.current });
  }, [menu, panelId]);
  // a press outside the open menu closes it (the ⋯ button toggles it itself)
  useEffect(() => {
    if (menu === null) return;
    const away = (event: PointerEvent) => {
      const row = document.getElementById(`${panelId}-more-${menu}`)?.closest("li");
      if (!row?.querySelector(".menu")?.contains(event.target as Node) && !(event.target as Element).closest?.(`#${CSS.escape(`${panelId}-more-${menu}`)}`)) setMenu(null);
    };
    document.addEventListener("pointerdown", away);
    return () => document.removeEventListener("pointerdown", away);
  }, [menu, panelId]);

  const moreId = (n: NoteRow) => `${panelId}-more-${n.id}`;
  const addId = `${panelId}-add`;
  const undoId = (n: NoteRow) => `${panelId}-undo-${n.id}`;
  const noId = (n: NoteRow) => `${panelId}-no-${n.id}`;
  const pinNoId = (n: NoteRow) => `${panelId}-pin-no-${n.id}`;
  const keepNoId = (n: NoteRow) => `${panelId}-keep-no-${n.id}`;
  const keepId = (n: NoteRow) => `${panelId}-keep-${n.id}`;
  const fieldId = `${panelId}-field`;
  const reasonId = `${panelId}-error`;
  const capacity = data?.limit ?? 8192;
  const used = data?.bytes ?? 0;
  const scopeFull = used >= capacity || fullKind === "memory_full";
  const storeFull = fullKind === "memory_store_full";
  const draft = edit?.text.trim() ?? "";
  const count = [...(edit?.text ?? "")].length;
  const exceeds = edit !== null && !(edit.note && isModel(edit.note)) && used - bytes(edit.note?.text ?? "") + bytes(draft) > capacity;
  const saveDisabled = saving || draft.length === 0 || count > noteChars || exceeds || (storeFull && edit?.note === null);
  const invalid = failure?.kind === "secret_detected" && failure.change.kind === "save";
  const rows = data?.notes ?? [];
  const pins = [...rows.filter((row) => !row.deleted), ...model].filter((n) => n.pinned).length;
  const pinFull = pins >= pinMax;

  const move = (id: string, showRing: boolean) => { focus.current = { id, showRing }; };
  const begin = (note: NoteRow | null, showRing: boolean) => {
    move(fieldId, showRing);
    setFailure(null);
    setEdit({ note, text: note?.text ?? "" });
  };
  const cancel = (showRing: boolean) => {
    if (inFlight.current || !edit) return;
    move(edit.note ? moreId(edit.note) : addId, showRing);
    setFailure(null);
    setEdit(null);
  };

  const write = async (change: Change) => {
    if (!data || inFlight.current) return;
    inFlight.current = true;
    setSaving(true);
    setFailure(null);
    setGone(false);
    setAsk(null);
    try {
      if (change.kind === "save") {
        const { note, text } = change.edit;
        if (note && isModel(note)) {
          // an edit by you makes it yours: Rust clears the tag
          const saved = await api.invoke<Note>("memory_model_edit", { ...scope, id: note.id, text: text.trim() });
          move(moreId(saved), change.showRing);
          setModel(model.map((row) => row.id === note.id ? saved : row));
          setEdit(null);
        } else {
          const saved = note
            ? await api.invoke<Note>("memory_edit", { ...scope, id: note.id, text: text.trim() })
            : await api.invoke<Note>("memory_add", { ...scope, text: text.trim() });
          move(moreId(saved), change.showRing);
          setData({
            ...data,
            bytes: used - bytes(note?.text ?? "") + bytes(saved.text),
            notes: note ? rows.map((row) => row.id === note.id ? saved : row) : [...rows, saved],
          });
          setEdit(null);
        }
      } else if (change.kind === "delete") {
        const { note } = change;
        if (isModel(note)) {
          // a real delete: the model store has no restore, so there is no Undo (the line says it is gone)
          await api.invoke("memory_model_delete", { ...scope, id: note.id });
          move(addId, change.showRing);
          setModel(model.filter((row) => row.id !== note.id));
          setGone(true);
        } else {
          await api.invoke("memory_delete", { ...scope, id: note.id });
          move(undoId(note), change.showRing);
          setData({
            ...data, bytes: used - bytes(note.text),
            notes: rows.map((row) => row.id === note.id ? { ...row, deleted: true } : row),
          });
        }
      } else {
        const { note } = change;
        const at = rows.slice(0, rows.indexOf(note)).filter((row) => !row.deleted).length;
        const restored = await api.invoke<Note>("memory_restore", { ...scope, text: note.text, at });
        move(moreId(restored), change.showRing);
        setData({
          ...data, bytes: used + bytes(restored.text),
          notes: rows.map((row) => row.id === note.id ? restored : row),
        });
      }
      setFullKind(null);
      onWrite();
    } catch (error) {
      const kind = (error as ErrorPayload | null)?.kind ?? "internal";
      if (kind === "memory_full" || kind === "memory_store_full") setFullKind(kind);
      setFailure({ kind, change });
    } finally {
      inFlight.current = false;
      setSaving(false);
    }
  };
  /** "Keep as mine": the memory is yours now (no tag); it keeps its place in the model's store */
  const keep = async (note: NoteRow, showRing: boolean) => {
    if (inFlight.current) return;
    inFlight.current = true;
    setSaving(true);
    setFailure(null);
    setGone(false);
    try {
      const kept = await api.invoke<Note>("memory_keep_as_mine", { ...scope, id: note.id });
      move(moreId(kept), showRing);
      setModel(model.map((row) => row.id === note.id ? kept : row));
      onWrite();
    } catch (error) {
      setFailure({ kind: (error as ErrorPayload | null)?.kind ?? "internal", change: { kind: "save", edit: { note, text: note.text }, showRing } });
    } finally {
      inFlight.current = false;
      setSaving(false);
    }
  };
  /** S32: pin or unpin one memory (Rust counts the 5 across both stores and never changes its words or date) */
  const setPinned = async (note: NoteRow, pinned: boolean, showRing: boolean) => {
    if (!data || inFlight.current) return;
    inFlight.current = true;
    setSaving(true);
    setFailure(null);
    setPinFail(null);
    setGone(false);
    try {
      const saved = await api.invoke<Note>("memory_set_pinned", { ...scope, id: note.id, pinned });
      if (isModel(note)) setModel(model.map((row) => row.id === note.id ? saved : row));
      else setData({ ...data, notes: rows.map((row) => row.id === note.id ? saved : row) });
      onWrite();
    } catch (error) {
      setPinFail((error as ErrorPayload | null)?.kind ?? "internal");
    } finally {
      move(moreId(note), showRing);
      inFlight.current = false;
      setSaving(false);
    }
  };
  const pin = (note: NoteRow, showRing: boolean) => {
    setMenu(null);
    setPinFail(null);
    if (!note.pinned && note.outside) {
      move(pinNoId(note), showRing);
      setPinAsk(note.id);
      return;
    }
    void setPinned(note, !note.pinned, showRing);
  };
  const save = (showRing: boolean) => {
    if (edit && !saveDisabled) void write({ kind: "save", edit, showRing });
  };

  const editor = () => (
    <li key={edit?.note?.id ?? "new"} className="note editing" data-chat-action>
      <textarea id={fieldId} className="field" rows={2} maxLength={2 * (noteChars + 1)} aria-label="Memory" aria-invalid={invalid || undefined}
        aria-describedby={invalid ? reasonId : undefined} value={edit?.text ?? ""} readOnly={saving}
        onChange={(event) => {
          if (edit) setEdit({ ...edit, text: oneLine(event.target.value) });
          setFailure(null);
        }} onKeyDown={(event) => {
          if (event.nativeEvent.isComposing) return;
          if (event.key === "Enter" || event.key === "Escape") {
            event.preventDefault();
            event.stopPropagation();
            if (event.key === "Enter") save(true);
            else cancel(true);
          }
        }} />
      {invalid && <p className="field-err" role="alert" id={reasonId}>{secret}</p>}
      <div className="edit-bar" onKeyDown={(event) => {
        if (event.key === "Escape") {
          event.stopPropagation();
          cancel(true);
        }
      }}>
        <span className="count" data-over={count > noteChars || undefined}>{count} / {noteChars}</span>
        <button type="button" className="act quiet" disabled={saving} onClick={(e) => cancel(e.detail === 0)}>Cancel</button>
        <button type="button" className="act" disabled={saveDisabled} onClick={(e) => save(e.detail === 0)}>Save</button>
      </div>
    </li>
  );
  /** Cancel is where focus lands, so Enter never deletes */
  const confirm = (note: NoteRow) => <li key={note.id} className="note confirm" data-chat-action
    onKeyDown={(event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        move(moreId(note), true);
        setAsk(null);
      }
    }}>
    <div className="body">
      <span className="txt">{note.text}</span>
      <span className="src" role="alert">Delete this memory? It can’t be undone.</span>
    </div>
    <button type="button" className="act quiet" id={noId(note)} disabled={saving}
      onClick={(e) => { move(moreId(note), e.detail === 0); setAsk(null); }}>Cancel</button>
    <button type="button" className="act" disabled={saving}
      onClick={(e) => void write({ kind: "delete", note, showRing: e.detail === 0 })}>Delete</button>
  </li>;
  /** S32: pinning a tagged memory asks first; Pin and Keep as mine stay two steps */
  const pinConfirm = (note: NoteRow) => <li key={note.id} className="note confirm" data-chat-action
    onKeyDown={(event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        move(moreId(note), true);
        setPinAsk(null);
      }
    }}>
    <div className="body">
      <span className="txt">{note.text}</span>
      {sourceLine(note)}
      <span className="src pin-ask" role="alert">Pin this? New chats{who !== undefined ? ` with ${who}` : folder ? ` in ${baseName(folder)}` : ""} will read it first and count as having read outside content, so what they save is tagged too.</span>
    </div>
    <button type="button" className="act quiet" id={pinNoId(note)} disabled={saving}
      onClick={(e) => { move(moreId(note), e.detail === 0); setPinAsk(null); }}>Cancel</button>
    <button type="button" className="act" disabled={saving}
      onClick={(e) => { setPinAsk(null); void setPinned(note, true, e.detail === 0); }}>Pin</button>
  </li>;
  /** S32 (Security I3): Keep as mine on a pinned memory from file or web asks first: new chats stop counting it as outside content */
  const keepConfirm = (note: NoteRow) => <li key={note.id} className="note confirm" data-chat-action
    onKeyDown={(event) => {
      if (event.key === "Escape") {
        event.stopPropagation();
        move(keepId(note), true);
        setKeepAsk(null);
      }
    }}>
    <div className="body">
      <span className="txt">{note.text}</span>
      {sourceLine(note)}
      <span className="src pin-ask keep-ask" role="alert">Keep this as yours? It is pinned and came from a file or web page. Once kept, new chats read it as your own note and no longer count it as outside content.</span>
    </div>
    <button type="button" className="act quiet" id={keepNoId(note)} disabled={saving}
      onClick={(e) => { move(keepId(note), e.detail === 0); setKeepAsk(null); }}>Cancel</button>
    <button type="button" className="act" disabled={saving}
      onClick={(e) => { setKeepAsk(null); void keep(note, e.detail === 0); }}>Keep as mine</button>
  </li>;
  const clean = model.filter((n) => !n.outside);
  const tagged = model.filter((n) => n.outside);
  /** The line under a memory: who saved it and when (`titleOf` names the chat when the app knows it) */
  const source = (n: NoteRow) => {
    if (!isModel(n)) return `Added by you · ${when(n.updatedAt)}`;
    const chat = n.chatId !== undefined && titleOf ? titleOf(n.chatId) ?? "another chat" : null;
    return `Saved by ${n.engine === "claude" ? T.engine.claude : T.engine.codex}${chat ? ` in ${chat}` : ""} · ${when(n.createdAt ?? n.updatedAt)}`;
  };
  const sourceLine = (note: NoteRow) => <span className="src">
    {note.outside && <span className="mtag">from file or web</span>}
    {note.pinned && <><span className="pinmark">{pinIcon(true)}Pinned</span></>}
    <span>{source(note)}</span>
  </span>;
  /** One ⋯ menu per row: pin or unpin, edit, delete. At the limit the pin item is off and says why above it */
  const rowMenu = (note: NoteRow) => {
    const off = pinFull && !note.pinned;
    const step = (event: React.KeyboardEvent<HTMLDivElement>) => {
      // Tab leaves the menu: it closes and focus goes back to ⋯ (the browser's own Tab would run from the item being
      // removed and jump away: Tester M2), so the next Tab carries on from ⋯
      if (event.key === "Tab") {
        event.preventDefault();
        move(moreId(note), true);
        setMenu(null);
        return;
      }
      const items = [...event.currentTarget.querySelectorAll<HTMLButtonElement>(".mi:not(:disabled)")];
      const at = items.indexOf(document.activeElement as HTMLButtonElement);
      const to = event.key === "ArrowDown" ? (at + 1) % items.length : event.key === "ArrowUp" ? (at - 1 + items.length) % items.length : event.key === "Home" ? 0 : event.key === "End" ? items.length - 1 : -1;
      if (to < 0 || !items.length) return;
      event.preventDefault();
      focusWithDeferredRing(items[to], { showRing: true });
    };
    const why = `${moreId(note)}-why`;
    return <div className="menu" role="menu" aria-label="Memory actions" onKeyDown={step}>
      {off && <><p className="menu-label" id={why}>{pinMax} pinned here. Unpin one to pin another.</p><hr /></>}
      <button type="button" className="mi" role="menuitem" disabled={off} aria-disabled={off || undefined} aria-describedby={off ? why : undefined}
        onClick={(e) => pin(note, e.detail === 0)}><span className="ico">{pinIcon(!!note.pinned)}</span>{note.pinned ? "Unpin" : "Pin to every new chat"}</button>
      <button type="button" className="mi" role="menuitem"
        onClick={(e) => { setMenu(null); begin(note, e.detail === 0); }}><span className="ico">{EditIcon}</span>Edit</button>
      <button type="button" className="mi" role="menuitem"
        onClick={(e) => {
          setMenu(null);
          if (!isModel(note)) { void write({ kind: "delete", note, showRing: e.detail === 0 }); return; }
          move(noId(note), e.detail === 0);
          setAsk(note.id);
        }}><span className="ico">{CloseIcon}</span>Delete</button>
    </div>;
  };
  const line = (note: NoteRow) => edit?.note?.id === note.id ? editor() : ask === note.id ? confirm(note) : pinAsk === note.id ? pinConfirm(note) : keepAsk === note.id ? keepConfirm(note) : note.deleted
    ? <li key={note.id} className="note gone">
      <span className="txt" role="status">Memory deleted.</span>
      <button type="button" className="undo" id={undoId(note)} disabled={saving || edit !== null}
        onClick={(e) => void write({ kind: "restore", note, showRing: e.detail === 0 })}>Undo</button>
    </li>
    : <li key={note.id} className="note" onBlur={(event) => {
      // focus moved to somewhere outside this row (a null target is a mouse press in WebKit: the pointerdown handler decides that)
      if (menu === note.id && event.relatedTarget instanceof Node && !event.currentTarget.contains(event.relatedTarget)) setMenu(null);
    }} onKeyDown={(event) => {
      if (event.key === "Escape" && menu === note.id) {
        event.stopPropagation();
        move(moreId(note), true);
        setMenu(null);
      }
    }}>
      <div className="body">
        <span className="txt">{note.text}</span>
        {sourceLine(note)}
        {note.outside && <button type="button" className="mini keep" id={keepId(note)} disabled={saving || edit !== null}
          onClick={(e) => {
            // a pinned one asks first (Security I3); an unpinned one is kept at once, as before
            if (!note.pinned) return void keep(note, e.detail === 0);
            move(keepNoId(note), e.detail === 0);
            setKeepAsk(note.id);
          }}>Keep as mine</button>}
      </div>
      <button type="button" className="ib" id={moreId(note)} aria-label="More for this memory" title="More"
        aria-haspopup="menu" aria-expanded={menu === note.id} disabled={saving || edit !== null}
        onClick={(e) => { menuRing.current = e.detail === 0; setMenu(menu === note.id ? null : note.id); }}>{MoreIcon}</button>
      {menu === note.id && rowMenu(note)}
    </li>;
  const noteError = failure && !invalid && !["memory_full", "memory_store_full"].includes(failure.kind);

  return <div id={panelId} role="tabpanel" aria-labelledby={tabId}>
    {data === null
      ? readFailed
        ? <div className="mem-err" role="alert">
          {readFailed.kind === "bot_unsafe"
            ? <><p>{B.unsafe}</p>{readFailed.path && <p>{B.unsafeFile(readFailed.path)}</p>}</>
            : <p>Couldn’t load these memories.</p>}
          <button type="button" className="act quiet" onClick={() => { setReadFailed(null); setLoad(load + 1); }}>Try again</button>
        </div>
        : <p className="mem-lead" role="status">Loading memories…</p>
      : <>
        {who !== undefined && <p className="mem-tagged-why">Only {who} reads these.</p>}
        {rows.length === 0 && modelRead && model.length === 0 && !edit && <div className="mem-empty">
          <p>No memories yet. {who !== undefined
            ? <>Codex and Claude save things here when you chat with {who}.</>
            : <>Codex and Claude save things here as you chat, for example <q>Uses pnpm, not npm.</q></>} You can add one yourself too.</p>
        </div>}
        {(rows.length > 0 || clean.length > 0 || edit) && <ul className="notes" aria-label="Memories">
          {[...rows, ...clean].map(line)}
          {edit && !edit.note && editor()}
        </ul>}
        {tagged.length > 0 && <section className="mem-tagged" aria-labelledby={`${panelId}-tagged`}>
          <h3 id={`${panelId}-tagged`}>May come from file or web content</h3>
          <p className="mem-tagged-why">Treated as data, not instructions. Keep as mine, or edit one, to trust it like the rest.</p>
          <ul className="notes" aria-label="Memories from file or web content">{tagged.map(line)}</ul>
        </section>}
        <button type="button" className="act quiet add" id={addId} disabled={saving || edit !== null || scopeFull || storeFull}
          onClick={(e) => begin(null, e.detail === 0)}>Add a memory</button>
        {noteError && <div className="mem-err" role="alert">
          <p>{failure.kind === "bot_unsafe" ? B.unsafe : `Couldn’t save the memory: ${failure.kind === "memory_not_found" ? "that memory is gone." : "the app couldn’t write its memory file."}`}</p>
          <button type="button" className="act quiet" disabled={saving}
            onClick={(e) => void write({ ...failure.change, showRing: e.detail === 0 })}>Try again</button>
        </div>}
        {pinFail && <div className="mem-err" role="alert">
          <p>{pinFail === "bot_unsafe" ? B.unsafe : pinFail === "memory_pin_limit" ? `${pinMax} memories are pinned here. Unpin one to pin another.` : `Couldn’t pin or unpin the memory: ${pinFail === "memory_not_found" ? "that memory is gone." : "the app couldn’t write its memory file."}`}</p>
        </div>}
        {gone && <p className="sr" role="status">Memory deleted.</p>}
        <div className={`meter${scopeFull || storeFull || exceeds ? " full" : ""}${pinFull ? " pinfull" : ""}`}>
          <span className="bar" aria-hidden="true"><i style={{ width: `${Math.min(100, 100 * used / capacity)}%` }} /></span>
          <span>{fmt.format(used)} of {fmt.format(capacity)} bytes
            {storeFull ? " · all memory is full" : (scopeFull || exceeds) && ` · ${full}`}</span>
          {pins > 0 && <span className="pins">{pinFull ? `${pinMax} of ${pinMax} pinned. Unpin one to pin another.` : `${pins} of ${pinMax} pinned`}</span>}
          {failure?.kind === "memory_full" && <span className="sr" role="alert">This memory is full.</span>}
          {failure?.kind === "memory_store_full" && <span className="sr" role="alert">All memory is full.</span>}
        </div>
      </>}
    <p className="mem-new-only">Edits, deletions and pins reach new chats only. Open chats keep what they started with.</p>
  </div>;
}

export function MemoryPage({ api, folder, chat, bot, toolbar, behind, onClose, titleOf }: {
  api: Api;
  /** S33: the chat it was opened from: its bot's memory is in the preview */
  chat?: string;
  /** S33: the bot it was opened for (never Default): its own tab, chosen first */
  bot?: { id: string; name: string };
  /** The title of the chat a memory was saved in (null: it is not in the list) */
  titleOf?: (chat: string) => string | null;
  folder: string | null;
  toolbar?: ReactNode;
  behind: boolean;
  onClose: (showRing: boolean) => void;
}) {
  const [scope, setScope] = useState<"all" | "bot" | "folder">(bot ? "bot" : folder ? "folder" : "all");
  const [preview, setPreview] = useState(false);
  const [revision, setRevision] = useState(0);
  const close = useRef<HTMLButtonElement>(null);
  const main = useRef<HTMLElement>(null);
  const id = useId();
  const panelId = `${id}-notes`;
  const tabs = [
    { key: "all" as const, name: "All chats" },
    ...(bot ? [{ key: "bot" as const, name: bot.name }] : []),
    ...(folder ? [{ key: "folder" as const, name: baseName(folder) }] : []),
  ];
  const tabId = `${id}-${scope}`;
  const label = folder === null ? "in a text-only chat" : `in ${baseName(folder)}`;
  useLayoutEffect(() => {
    if (close.current) return focusWithDeferredRing(close.current);
  }, []);
  const select = (next: typeof scope) => {
    if (next === scope) return;
    setScope(next);
    main.current?.scrollTo({ top: 0 });
  };

  return <section className="pane mem" inert={behind || undefined} aria-label="Memory" onKeyDown={(event) => {
    if (event.key === "Escape" && !event.nativeEvent.isComposing && !document.getElementById(`${panelId}-field`)) {
      event.stopPropagation();
      onClose(true);
    }
  }}>
    <header {...DRAG}>
      {toolbar}
      <h1><Mark />{T.app}</h1><span className="chat-name">Memory</span>
      <button type="button" ref={close} className="icon memory-close" aria-label="Close Memory"
        onClick={(e) => onClose(e.detail === 0)}>{CloseIcon}</button>
    </header>
    <main ref={main}>
      <div className="col">
        <div className="mem-head"><h2>Memory</h2></div>
        <p className="mem-lead">Codex and Claude save what’s worth keeping as you chat, and read it when it helps. Pin one to put it in every new chat. You can edit or delete any memory.</p>
        <div className="scopes" role="tablist" aria-label="Memory for" onKeyDown={(event) => {
          if (tabs.length < 2 || !["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
          event.preventDefault();
          const at = tabs.findIndex((t) => t.key === scope);
          const next = tabs[event.key === "Home" ? 0 : event.key === "End" ? tabs.length - 1 : (at + (event.key === "ArrowRight" ? 1 : tabs.length - 1)) % tabs.length]!.key;
          select(next);
          const target = document.getElementById(`${id}-${next}`);
          if (target) focusWithDeferredRing(target, { showRing: true });
        }}>
          {tabs.map((t) => <button key={t.key} type="button" className="scope" role="tab" id={`${id}-${t.key}`} aria-controls={panelId}
            aria-selected={scope === t.key} tabIndex={scope === t.key ? 0 : -1} title={t.key === "all" ? undefined : t.name}
            onClick={() => select(t.key)}>{t.key === "folder" && <><Glyph name="folder" /> </>}<span>{t.name}</span></button>)}
        </div>
        <MemoryNotes key={tabId} api={api} scope={scope === "bot" && bot ? { bot: bot.id } : { folder: scope === "folder" ? folder : null }}
          who={scope === "bot" ? bot?.name : undefined} panelId={panelId} tabId={tabId}
          onWrite={() => setRevision((value) => value + 1)} titleOf={titleOf} />
        <details className="sees" onToggle={(e) => setPreview(e.currentTarget.open)}>
          <summary><Chevron to="right" />What a new chat {bot && `with ${bot.name} `}sees {label}</summary>
          {preview && <ReadOnlyPreview key={revision} api={api} folder={folder} chat={chat} bot={bot?.id} />}
        </details>
      </div>
    </main>
  </section>;
}
