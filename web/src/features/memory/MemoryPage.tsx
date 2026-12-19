import { useEffect, useId, useLayoutEffect, useRef, useState, type ReactNode } from "react";
import { Mark } from "../../ui/Brand.tsx";
import { type Api, type ErrorPayload } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { baseName } from "../folder/folder.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import { DRAG } from "../../app/titlebar.ts";

/** A reopened page or scope reads after mutations already sent from the previous view. */
export function orderedMemoryApi(api: Api): Api {
  let writes = Promise.resolve();
  return {
    ...api,
    invoke<T>(command: string, args?: Record<string, unknown>) {
      const result = writes.then(() => api.invoke<T>(command, args));
      if (command !== "memory_list" && command !== "memory_preview") {
        writes = result.then(() => {}, () => {});
      }
      return result;
    },
  };
}

type Note = { id: string; text: string; updatedAt: number };
type NoteRow = Note & { deleted?: true };
type Notes = { notes: NoteRow[]; bytes: number; limit: number };
type Edit = { note: NoteRow | null; text: string };
type Change =
  | { kind: "save"; edit: Edit; showRing: boolean }
  | { kind: "delete" | "restore"; note: NoteRow; showRing: boolean };
type Failure = { kind: string; change: Change };
type OwnerFile = {
  name: "AGENTS.md" | "AGENTS.override.md" | "CLAUDE.md";
  text: string | null;
  cut: boolean;
  problem: "link" | "permissions" | "unreadable" | null;
};
type Preview = { notes: string; codexFile: OwnerFile | null; claudeFile: OwnerFile | null; claudeFileSent: boolean };

const encoder = new TextEncoder();
const bytes = (text: string) => encoder.encode(text).length;
const fmt = new Intl.NumberFormat("en");
const oneLine = (text: string) => text.replace(/[\r\n\t]/g, " ");
const noteChars = 500;
const full = "full: shorten or delete a note to add one";
const secret = "This looks like a key or token, so it wasn’t saved. Keep secrets out of memory: Codex and Claude would read it in every new chat.";
const problems = { link: "symbolic link", permissions: "permissions", unreadable: "unreadable" } as const;
/** S26 PR 3 (owner chose direction A): why the app doesn't send the owner's CLAUDE.md. The app reads it, so a failed check sends nothing. */
const claudeNotSent = {
  link: "it’s a symbolic link. Put the file itself here to send it.",
  permissions: "its permissions let other users change it.",
  unreadable: "Thoth couldn’t read it.",
  tooLong: "it’s longer than 32 KiB. Shorten it to send it.",
  secret: "it looks like it holds a key or password. Remove that to send the file.",
} as const;
const hasAtLine = (text: string) => /^\s*@/m.test(text);
const NotSent = ({ why }: { why: string }) => <p className="mem-file-line warn"><Glyph name="no" /><span>Not sent: {why}</span></p>;

const EditIcon = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M3.5 14.5l.8-3.2 7.9-7.9 2.4 2.4-7.9 7.9-3.2.8z" fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" /></svg>;
const CloseIcon = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;

function ReadOnlyPreview({ api, folder }: { api: Api; folder: string | null }) {
  const [preview, setPreview] = useState<Preview | "failed" | null>(null);
  useEffect(() => {
    let active = true;
    api.invoke<Preview>("memory_preview", { folder }).then(
      (value) => { if (active) setPreview(value); },
      () => { if (active) setPreview("failed"); },
    );
    return () => { active = false; };
  }, [api, folder]);
  if (preview === null) return <p role="status">Loading preview…</p>;
  if (preview === "failed") return <p className="mem-err" role="alert">Couldn’t load the preview. Close and reopen it to try again.</p>;
  const codex = preview.codexFile;
  const claude = preview.claudeFile;
  // Not sent: never show its text then (a secret's text and line stay hidden too). `text: ""` is an empty file, `null` none.
  const claudeEmpty = !!claude && !preview.claudeFileSent && !claude.problem && !claude.cut && claude.text?.trim() === "";
  const claudeWhy = !claude || preview.claudeFileSent || claudeEmpty ? null
    : claude.problem ? claudeNotSent[claude.problem] : claude.cut ? claudeNotSent.tooLong : claudeNotSent.secret;
  return <>
    <h3>Sent by the app to Codex and Claude</h3>
    <pre>
      {folder ? "[The UTC time line and the app’s folder rules (S10) come first: not repeated here.]" : "[The UTC time line comes first: not repeated here.]"}
      {preview.notes && `\n\n${preview.notes}`}
    </pre>
    {codex && <div className="mem-file">
      <h3>Your Codex file <code>~/.codex/{codex.name}</code> · read-only here</h3>
      {codex.problem
        ? <p className="mem-file-line">Can’t be shown here ({problems[codex.problem]}). Codex may still read it.</p>
        : <><p className="mem-file-line">Codex reads it itself at the start of every new chat.</p>
          <pre>{codex.text}{codex.cut && <>{"\n"}<span>… (cut at 32 KiB)</span></>}</pre></>}
    </div>}
    <div className="mem-file">
      <h3>Your Claude file <code>~/.claude/CLAUDE.md</code> · read-only here</h3>
      {!claude || claudeEmpty
        ? <p className="mem-file-line">{claude ? "The file is empty" : "There’s no file here"}, so nothing from it is sent.</p>
        : claudeWhy
          ? <NotSent why={claudeWhy} />
          : <><p className="mem-file-line">Sent to Claude in every new chat.</p>
            <pre>{claude.text}</pre>
            {hasAtLine(claude.text ?? "") && <p className="mem-file-line hint">Lines starting with @ are sent as plain text. Thoth doesn’t open the files they name.</p>}</>}
    </div>
  </>;
}

function MemoryNotes({ api, folder, panelId, tabId, onWrite }: {
  api: Api;
  folder: string | null;
  panelId: string;
  tabId: string;
  onWrite: () => void;
}) {
  const [data, setData] = useState<Notes | null>(null);
  const [readFailed, setReadFailed] = useState(false);
  const [load, setLoad] = useState(0);
  const [edit, setEdit] = useState<Edit | null>(null);
  const [saving, setSaving] = useState(false);
  const [failure, setFailure] = useState<Failure | null>(null);
  const [fullKind, setFullKind] = useState<string | null>(null);
  const inFlight = useRef(false);
  const focus = useRef<{ id: string; showRing: boolean } | null>(null);

  useEffect(() => {
    let active = true;
    api.invoke<Notes>("memory_list", { folder }).then(
      (notes) => { if (active) setData(notes); },
      () => { if (active) setReadFailed(true); },
    );
    return () => { active = false; };
  }, [api, folder, load]);

  useLayoutEffect(() => {
    if (!focus.current) return;
    const { id, showRing } = focus.current;
    focus.current = null;
    const element = document.getElementById(id);
    const target = element instanceof HTMLButtonElement && element.disabled ? document.getElementById(tabId) : element;
    if (target) focusWithDeferredRing(target, { preventScroll: false, showRing });
  });

  const editId = (n: NoteRow) => `${panelId}-edit-${n.id}`;
  const addId = `${panelId}-add`;
  const undoId = (n: NoteRow) => `${panelId}-undo-${n.id}`;
  const fieldId = `${panelId}-field`;
  const reasonId = `${panelId}-error`;
  const capacity = data?.limit ?? 8192;
  const used = data?.bytes ?? 0;
  const scopeFull = used >= capacity || fullKind === "memory_full";
  const storeFull = fullKind === "memory_store_full";
  const draft = edit?.text.trim() ?? "";
  const count = [...(edit?.text ?? "")].length;
  const exceeds = edit !== null && used - bytes(edit.note?.text ?? "") + bytes(draft) > capacity;
  const saveDisabled = saving || draft.length === 0 || count > noteChars || exceeds || (storeFull && edit?.note === null);
  const invalid = failure?.kind === "secret_detected" && failure.change.kind === "save";
  const rows = data?.notes ?? [];

  const move = (id: string, showRing: boolean) => { focus.current = { id, showRing }; };
  const begin = (note: NoteRow | null, showRing: boolean) => {
    move(fieldId, showRing);
    setFailure(null);
    setEdit({ note, text: note?.text ?? "" });
  };
  const cancel = (showRing: boolean) => {
    if (inFlight.current || !edit) return;
    move(edit.note ? editId(edit.note) : addId, showRing);
    setFailure(null);
    setEdit(null);
  };

  const write = async (change: Change) => {
    if (!data || inFlight.current) return;
    inFlight.current = true;
    setSaving(true);
    setFailure(null);
    try {
      if (change.kind === "save") {
        const { note, text } = change.edit;
        const saved = note
          ? await api.invoke<Note>("memory_edit", { folder, id: note.id, text: text.trim() })
          : await api.invoke<Note>("memory_add", { folder, text: text.trim() });
        move(editId(saved), change.showRing);
        setData({
          ...data,
          bytes: used - bytes(note?.text ?? "") + bytes(saved.text),
          notes: note ? rows.map((row) => row.id === note.id ? saved : row) : [...rows, saved],
        });
        setEdit(null);
      } else if (change.kind === "delete") {
        const { note } = change;
        await api.invoke("memory_delete", { folder, id: note.id });
        move(undoId(note), change.showRing);
        setData({
          ...data, bytes: used - bytes(note.text),
          notes: rows.map((row) => row.id === note.id ? { ...row, deleted: true } : row),
        });
      } else {
        const { note } = change;
        const at = rows.slice(0, rows.indexOf(note)).filter((row) => !row.deleted).length;
        const restored = await api.invoke<Note>("memory_restore", { folder, text: note.text, at });
        move(editId(restored), change.showRing);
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
  const save = (showRing: boolean) => {
    if (edit && !saveDisabled) void write({ kind: "save", edit, showRing });
  };

  const editor = () => (
    <li key={edit?.note?.id ?? "new"} className="note editing" data-chat-action>
      <textarea id={fieldId} className="field" rows={2} maxLength={2 * (noteChars + 1)} aria-label="Note" aria-invalid={invalid || undefined}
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
  const noteError = failure && !invalid && !["memory_full", "memory_store_full"].includes(failure.kind);

  return <div id={panelId} role="tabpanel" aria-labelledby={tabId}>
    {data === null
      ? readFailed
        ? <div className="mem-err" role="alert">
          <p>Couldn’t load these notes.</p>
          <button type="button" className="act quiet" onClick={() => { setReadFailed(false); setLoad(load + 1); }}>Try again</button>
        </div>
        : <p className="mem-lead" role="status">Loading notes…</p>
      : <>
        {rows.length === 0 && !edit && <div className="mem-empty">
          <p>No notes yet. Add short things Codex and Claude should always know, for example <q>Reply in Thai unless I write in English.</q></p>
        </div>}
        {(rows.length > 0 || edit) && <ul className="notes" aria-label="Notes">
          {rows.map((note) => edit?.note?.id === note.id ? editor() : note.deleted
            ? <li key={note.id} className="note gone">
              <span className="txt" role="status">Note deleted.</span>
              <button type="button" className="undo" id={undoId(note)} disabled={saving || edit !== null}
                onClick={(e) => void write({ kind: "restore", note, showRing: e.detail === 0 })}>Undo</button>
            </li>
            : <li key={note.id} className="note">
              <span className="txt">{note.text}</span>
              <button type="button" className="ib" id={editId(note)} aria-label="Edit note" title="Edit note"
                disabled={saving || edit !== null} onClick={(e) => begin(note, e.detail === 0)}>{EditIcon}</button>
              <button type="button" className="ib" aria-label="Delete note" title="Delete note"
                disabled={saving || edit !== null}
                onClick={(e) => void write({ kind: "delete", note, showRing: e.detail === 0 })}>{CloseIcon}</button>
            </li>)}
          {edit && !edit.note && editor()}
        </ul>}
        <button type="button" className="act quiet add" id={addId} disabled={saving || edit !== null || scopeFull || storeFull}
          onClick={(e) => begin(null, e.detail === 0)}>Add a note</button>
        {noteError && <div className="mem-err" role="alert">
          <p>Couldn’t save the note: {failure.kind === "memory_not_found" ? "that note is gone." : "the app couldn’t write its memory file."}</p>
          <button type="button" className="act quiet" disabled={saving}
            onClick={(e) => void write({ ...failure.change, showRing: e.detail === 0 })}>Try again</button>
        </div>}
        <div className={`meter${scopeFull || storeFull || exceeds ? " full" : ""}`}>
          <span className="bar" aria-hidden="true"><i style={{ width: `${Math.min(100, 100 * used / capacity)}%` }} /></span>
          <span>{fmt.format(used)} of {fmt.format(capacity)} bytes
            {storeFull ? " · all memory is full" : (scopeFull || exceeds) && ` · ${full}`}</span>
          {failure?.kind === "memory_full" && <span className="sr" role="alert">This memory is full.</span>}
          {failure?.kind === "memory_store_full" && <span className="sr" role="alert">All memory is full.</span>}
        </div>
      </>}
    <p className="mem-new-only">Edits and deletions reach new chats only. Open chats keep what they started with.</p>
  </div>;
}

export function MemoryPage({ api, folder, toolbar, behind, onClose }: {
  api: Api;
  folder: string | null;
  toolbar?: ReactNode;
  behind: boolean;
  onClose: (showRing: boolean) => void;
}) {
  const [inFolder, setInFolder] = useState(folder !== null);
  const [preview, setPreview] = useState(false);
  const [revision, setRevision] = useState(0);
  const close = useRef<HTMLButtonElement>(null);
  const main = useRef<HTMLElement>(null);
  const id = useId();
  const panelId = `${id}-notes`;
  const allTab = `${id}-all`;
  const folderTab = `${id}-folder`;
  const tabId = inFolder ? folderTab : allTab;
  const label = folder === null ? "in a text-only chat" : `in ${baseName(folder)}`;
  useLayoutEffect(() => {
    if (close.current) return focusWithDeferredRing(close.current);
  }, []);
  const select = (next: boolean) => {
    if (next === inFolder) return;
    setInFolder(next);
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
        <p className="mem-lead">Codex and Claude read these notes at the start of every new chat. Only you write them.</p>
        <div className="scopes" role="tablist" aria-label="Memory for" onKeyDown={(event) => {
          if (!folder || !["ArrowLeft", "ArrowRight", "Home", "End"].includes(event.key)) return;
          event.preventDefault();
          const next = event.key === "Home" ? false : event.key === "End" ? true : !inFolder;
          select(next);
          const target = document.getElementById(next ? folderTab : allTab);
          if (target) focusWithDeferredRing(target, { showRing: true });
        }}>
          <button type="button" className="scope" role="tab" id={allTab} aria-controls={panelId} aria-selected={!inFolder}
            tabIndex={inFolder ? -1 : 0} onClick={() => select(false)}>All chats</button>
          {folder && <button type="button" className="scope" role="tab" id={folderTab} aria-controls={panelId} aria-selected={inFolder}
            tabIndex={inFolder ? 0 : -1} onClick={() => select(true)}><Glyph name="folder" /> <span>{baseName(folder)}</span></button>}
        </div>
        <MemoryNotes key={tabId} api={api} folder={inFolder ? folder : null} panelId={panelId} tabId={tabId}
          onWrite={() => setRevision((value) => value + 1)} />
        <details className="sees" onToggle={(e) => setPreview(e.currentTarget.open)}>
          <summary><Chevron to="right" />What a new chat sees {label}</summary>
          {preview && <ReadOnlyPreview key={revision} api={api} folder={folder} />}
        </details>
      </div>
    </main>
  </section>;
}
