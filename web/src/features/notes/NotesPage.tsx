// S18 L3: the Notes page (docs/design/S18-sidebar-memory/spec.md §3). The state, the note_* / access_* invokes, the
// keyboard and the focus; how it looks is NotesLook.tsx (UX/UI). A note's text goes through NoteMarkdown (B9): no
// HTML, no image loaded, no link that runs code, a web link asks first, a [[link]] opens a note in the app only.
import { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState, type ReactNode } from "react";
import { Mark } from "../../ui/Brand.tsx";
import { type Api, copyText } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { N } from "../../copy/notes.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { effectiveLevel } from "./level.ts";
import { DRAG } from "../../app/titlebar.ts";
import { foldTitle, NoteMarkdown, type NoteLinks } from "./NoteMarkdown.tsx";
import {
  AccessView, Backlinks, type Bot, type Hit, kb, LinkConfirm, LinkPicker, type Level, NoteBody, NoteCrumb, NoteDeleted, NoteEditor, type NoteField,
  type NoteError, NoteHead, NoteList, NoteMenu, NotesEmpty, NotesLoadError, NotesSplit, type Seen, SeenBy, type Summary, UnsharedBanner,
} from "./NotesLook.tsx";

// words: copy/notes.ts
/** A search starts when typing pauses (ms) */
export const SEARCH_DELAY = 200;
const encoder = new TextEncoder();

type Item = Summary & { shared: boolean; flagged: boolean; seenBy: Seen[] };
type Full = Item & { body: string };
type Listing = { notes: Item[]; bots: Bot[]; bytes: number; limit: number; truncated: boolean; unread?: boolean; linked?: boolean; accessUnsafe: boolean };
type Rule = { agent: string; kind: "folder" | "note"; target: string; level: "always" | "relevant" };
type AccessData = { bots: Bot[]; rules: Rule[]; accessUnsafe: boolean };
type Preview = { always: Summary[]; relevant: Summary[] };
type Links = { linked: Hit[]; mentions: Hit[] };
type Draft = { id: string | null; rev: string; folder: string; title: string; tags: string[]; text: string; /** its place on the shelf: the note's id; a new note's is "", or the title it started with */ slot: string; /** what the editor held when it opened: a draft that still equals it has nothing to lose */ orig: string };
/** Unsaved drafts, kept in memory only (never written anywhere) so that leaving the editor does not lose the text: by `Draft.slot`. `open`: the draft that was on screen when the page closed, which opens again with the page. The parent owns it, so it outlives the page */
export type Shelf = { drafts: Map<string, Draft>; open: string | null; /** a note to open when the page does (S34 "Open note") */ show?: string };
/** The most drafts the shelf keeps. Each is text the owner typed, so none is dropped to make room: a draft that has no place on a full shelf stays in the editor until it is saved or discarded (#183 I5) */
export const SHELF_MAX = 20;
export const newShelf = (): Shelf => ({ drafts: new Map(), open: null });
/** Where the text of an older version's draft waits (#183 I4): a draft left for a note that has changed since. It is the owner's text, so
 *  nothing but Discard draft removes it, and it never counts against SHELF_MAX (no id has this prefix before a colon, so no slot collides) */
export const staleSlot = (id: string) => `stale:${id}`;
/** Drafts that count against SHELF_MAX: the ones waiting to be opened again, not the older versions kept to be copied */
const waiting = (shelf: Shelf) => { let n = 0; for (const k of shelf.drafts.keys()) if (!k.startsWith("stale:")) n++; return n; };
/** What Copy draft puts on the clipboard: the title, a blank line, the text (no tags, no category) */
const draftText = (d: { title: string; text: string }) => `${d.title}\n\n${d.text}`;
/** Where a draft waits: a note's id; a new note's is "", or "\0" and the title it started with (no id has a NUL, so no two collide) */
export const slotFor = (id: string | null, title: string) => id ?? (title ? "\0" + title : "");
const snap = (d: { folder: string; title: string; text: string }) => JSON.stringify([d.folder, d.title, d.text]);
type View = { t: "none" } | { t: "note"; id: string } | { t: "access"; folder: string } | { t: "deleted"; note: Summary };
type Pick = { start: number; query: string; active: number };

const WRITES = new Set(["note_create", "note_update", "note_delete", "note_restore", "note_share", "access_set"]);
const READS = new Set(["note_list", "note_get", "note_search", "note_backlinks", "access_get", "access_preview"]);

/** A read sent after a write waits for it, and writes go one at a time, so a list never shows what a save has not finished */
export function orderedNotesApi(api: Api): Api {
  let writes: Promise<unknown> = Promise.resolve();
  return {
    ...api,
    invoke<R>(command: string, args?: Record<string, unknown>) {
      if (!WRITES.has(command) && !READS.has(command)) return api.invoke<R>(command, args);
      const result = writes.then(() => api.invoke<R>(command, args));
      if (WRITES.has(command)) writes = result.then(() => {}, () => {});
      return result;
    },
  };
}

const FIELDS: NoteField[] = ["folder", "title", "tags", "text"];
const asError = (e: unknown): NoteError =>
  typeof e === "object" && e !== null && "kind" in e
    ? { kind: String((e as { kind: unknown }).kind), message: "", field: FIELDS.find((f) => f === (e as { why?: unknown }).why) }
    : { kind: "note_io", message: "" };
/** A refused Undo or [[link]] note: which one it was, and the field of it that was refused. `opened`: a note that was only being opened */
type ActionError = NoteError & { made?: keyof typeof N.notMade; opened?: string };
/** The note that could not be opened for its folder or its own file (worth trying again: nothing was being written) */
const unopenedNote = (e: ActionError | null) => (e && ["note_unsafe", "note_io", "note_unreadable"].includes(e.kind) ? e.opened : undefined);
const actionWords = (error: ActionError) => {
  const { kind, field, made } = error;
  if (unopenedNote(error) && kind !== "note_unreadable") return N.openFailed; // its own words say how to fix the file
  if (made === "restored") return N.notMade.restored;
  const why = made && field && (made === "linked" && field === "folder" ? N.linkedFolderWhy[kind] : N.notMadeWhy[kind]?.[field]);
  return why ? `${N.notMade[made]}: ${why}.` : (N.error[kind] ?? N.error.note_io);
};
const bytesOf = (text: string) => encoder.encode(text).length;
const inFolder = (folder: string, of: string) => folder === of || folder.startsWith(`${of}/`);
/** What a [[link]] can't hold: such a title is typed by hand, never picked */
const LINKABLE = /^[^[\]|#]+$/;

/** An open "[[" before the caret: where it starts and what is typed after it */
function detect(text: string, caret: number): { start: number; query: string } | null {
  const m = /\[\[([^[\]\n|#]{0,100})$/.exec(text.slice(0, caret));
  return m ? { start: m.index, query: m[1] } : null;
}

/** a slow open or list never pulls the focus out of a box being typed in */
const typing = () => !!document.activeElement?.matches("input, textarea");

const CloseIcon = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;

export function NotesPage({ api: raw, toolbar, behind, onClose, shelf: given }: {
  api: Api;
  toolbar?: ReactNode;
  behind: boolean;
  onClose: (showRing: boolean) => void;
  shelf?: Shelf;
}) {
  const api = useMemo(() => orderedNotesApi(raw), [raw]);
  const [list, setList] = useState<Listing | "failed" | null>(null);
  /** why the list could not be read, when it has words (`note_indexing`, `note_truncated`) */
  const [whyFailed, setWhyFailed] = useState<string | null>(null);
  const [access, setAccess] = useState<AccessData | null>(null);
  const [view, setView] = useState<View>({ t: "none" });
  const [full, setFull] = useState<Full | null>(null);
  const [links, setLinks] = useState<Links | null>(null);
  const [query, setQuery] = useState("");
  const [hits, setHits] = useState<Hit[] | null>(null);
  const own = useRef<Shelf | null>(null);
  const shelf = (given ?? (own.current ??= newShelf()));
  const [draft, setDraft] = useState<Draft | null>(() => (shelf.open === null ? undefined : shelf.drafts.get(shelf.open)) ?? null);
  const [saveError, setSaveError] = useState<NoteError | null>(null);
  /** leaving was refused because the shelf is full: where the owner was going (run after Discard changes) */
  const [blocked, setBlocked] = useState<{ then: () => void } | null>(null);
  /** Edit found an older version's draft for this note: the banner over the editor (it shows only while that note's editor is open) */
  const [stale, setStale] = useState<{ id: string; state: "found" | "copied" | "failed" } | null>(() => (draft?.id && shelf.drafts.has(staleSlot(draft.id)) ? { id: draft.id, state: "found" } : null)); // also when the page opens again with this note's editor (#209: the banner was lost on a remount)
  const [saving, setSaving] = useState(false);
  const [pick, setPick] = useState<Pick | null>(null);
  const [menu, setMenu] = useState(false);
  const [ask, setAsk] = useState<string | null>(null);
  const [actionError, setActionError] = useState<ActionError | null>(null);
  const [previews, setPreviews] = useState<Record<string, Preview>>({});

  const root = useRef<HTMLElement>(null);
  const alive = useRef(true);
  const nav = useRef(0);
  const loads = useRef(0);
  const busy = useRef(false);
  /** the list on screen may lack notes (see `unread`) */
  const short = useRef(false);
  const undoing = useRef(false);
  const caret = useRef<number | null>(null);
  const focus = useRef<{ find: () => HTMLElement | null; ring: boolean } | null>(null);

  useEffect(() => {
    alive.current = true;
    return () => { alive.current = false; };
  }, []);

  const latest = useRef(draft);
  latest.current = draft;
  useEffect(() => {
    if (shelf.open !== null) shelf.drafts.delete(shelf.open); // it is on screen now, the shelf is for drafts that are not
    shelf.open = null;
    return () => {
      const d = latest.current;
      // a draft whose Save is on its way is not put away: the Save decides what becomes of it (it would come back and be saved twice)
      if (d && !busy.current && snap(d) !== d.orig) { shelf.drafts.set(d.slot, d); shelf.open = d.slot; }
    };
  }, [shelf]);

  const focusOn = (find: () => HTMLElement | null, ring: boolean) => { focus.current = { find, ring }; };
  const focusSel = (selector: string, ring: boolean) => focusOn(() => root.current?.querySelector<HTMLElement>(selector) ?? null, ring);
  useLayoutEffect(() => { if (draft) focusSel("textarea", false); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    if (caret.current !== null) {
      const box = root.current?.querySelector("textarea");
      if (box) {
        box.focus();
        box.setSelectionRange(caret.current, caret.current);
        caret.current = null;
      }
    }
    const want = focus.current;
    if (!want) return;
    const el = want.find();
    if (!el) return;
    focus.current = null;
    if (!el.matches("button, input, textarea, select, a[href]")) el.tabIndex = -1;
    focusWithDeferredRing(el, { preventScroll: false, showRing: want.ring });
  });

  const refresh = useCallback(async (hard = false): Promise<Listing | null> => {
    const token = ++loads.current;
    try {
      const [l, a] = await Promise.all([
        api.invoke<Listing>("note_list", hard ? { refresh: true } : {}),
        api.invoke<AccessData>("access_get"),
      ]);
      if (!alive.current || token !== loads.current) return null;
      setList(l);
      setAccess(a);
      setWhyFailed(null);
      return l;
    } catch (e) {
      if (alive.current && token === loads.current) {
        setWhyFailed(asError(e).kind);
        setList((prev) => (prev && prev !== "failed" ? prev : "failed"));
      }
      return null;
    }
  }, [api]);

  useEffect(() => { void refresh(true); }, [refresh]);

  useEffect(() => {
    const q = query.trim();
    if (!q) { setHits(null); return; }
    let on = true;
    const timer = setTimeout(() => {
      api.invoke<Hit[]>("note_search", { query: q }).then((h) => { if (on) setHits(h); }, () => { if (on) setHits(null); });
    }, SEARCH_DELAY);
    return () => { on = false; clearTimeout(timer); };
  }, [api, query]);

  const loaded = list && list !== "failed" ? list : null;
  const notes = loaded?.notes ?? [];
  const bots = loaded?.bots ?? [];
  short.current = !!loaded?.unread;
  const byId = useMemo(() => new Map(notes.map((n) => [n.id, n])), [notes]);
  const titles = useMemo(() => {
    const m = new Map<string, string[]>();
    for (const n of notes) m.set(foldTitle(n.title), [...(m.get(foldTitle(n.title)) ?? []), n.id]);
    return m;
  }, [notes]);
  const groups = useMemo(() => {
    const m = new Map<string, Summary[]>();
    for (const n of notes) m.set(n.folder, [...(m.get(n.folder) ?? []), n]);
    return [...m.entries()]
      .sort(([a], [b]) => (a === "" ? 1 : b === "" ? -1 : a.localeCompare(b)))
      .map(([f, ns]): [string, Summary[]] => [f === "" ? N.unsorted : f, [...ns].sort((a, b) => a.title.localeCompare(b.title))]);
  }, [notes]);
  const folders = useMemo(() => [...new Set(notes.map((n) => n.folder).filter(Boolean))].sort((a, b) => a.localeCompare(b)), [notes]);

  /** what each bot really gets of a category: its own rule, or more from a category above */
  const levelsOf = (folder: string) =>
    Object.fromEntries(bots.map((b) => [b.agent, effectiveLevel(
      Object.fromEntries((access?.rules ?? []).filter((r) => r.kind === "folder" && r.agent === b.agent).map((r) => [r.target, r.level])), folder,
    )]));

  // what each bot is given from the open category (the exact text of a chat is L2's)
  const accessFolder = view.t === "access" ? view.folder : null;
  useEffect(() => {
    if (accessFolder === null || !loaded) return;
    let on = true;
    Promise.all(bots.map((b) => api.invoke<Preview>("access_preview", { agent: b.agent }).then((p) => [b.agent, p] as const))).then(
      (all) => { if (on) setPreviews(Object.fromEntries(all)); },
      () => { if (on) setPreviews({}); },
    );
    return () => { on = false; };
  }, [api, accessFolder, access, list]); // eslint-disable-line react-hooks/exhaustive-deps

  const openNote = useCallback(async (id: string, ring: boolean, again = false) => {
    const token = ++nav.current;
    setView({ t: "note", id });
    setFull(null);
    setLinks(null);
    setMenu(false);
    setAsk(null);
    setActionError(null);
    focusSel(".nv h2", ring);
    try {
      const [n, b] = await Promise.all([
        api.invoke<Full>("note_get", { id }),
        api.invoke<Links>("note_backlinks", { id }).catch(() => null),
      ]);
      if (token !== nav.current || !alive.current) return;
      setFull(n);
      setLinks(b);
      if (again || short.current) void refresh(); // what could not be seen, or was broken, may be there again
    } catch (e) {
      if (token !== nav.current || !alive.current) return;
      setView({ t: "none" });
      setActionError({ ...asError(e), opened: id });
      if (typing()) focus.current = null;
      else focusSel(".notes-pane > .note-banner button", ring); // Try again when there is one, else Dismiss
      void refresh();
    }
  }, [api, refresh]);
  useEffect(() => {
    const id = shelf.show;
    shelf.show = undefined;
    if (id !== undefined) void openNote(id, false);
  }, [shelf, openNote]);

  const openAccess = (folder: string, ring: boolean) => {
    nav.current++;
    setView({ t: "access", folder });
    setFull(null);
    setMenu(false);
    setActionError(null);
    focusSel(".nv h2", ring);
  };
  // a banner is about what was just asked: going somewhere else puts it away (toList, beginNew, beginEdit, leaving, discardChanges, remove)
  /** the note's row in the list, or the search box when it has none */
  const row = (id: string | null) => (id && root.current?.querySelector<HTMLElement>(`.nl [data-note="${CSS.escape(id)}"]`)) || (root.current?.querySelector<HTMLElement>(".nl input") ?? null);
  const toList = (ring: boolean) => {
    // in a narrow window the control that was pressed goes away with its column: the focus goes to the open note's row
    const id = view.t === "note" ? view.id : null;
    focusOn(() => row(id), ring);
    nav.current++;
    setActionError(null);
    setView({ t: "none" });
    setFull(null);
    setMenu(false);
    setAsk(null);
  };

  const open = full && view.t === "note" && full.id === view.id ? full : null;
  /** The open note: its line in the list, or (just saved, before the list is read again) its text as read */
  const current: Item | undefined = view.t === "note" ? byId.get(view.id) ?? open ?? undefined : undefined;

  const beginNew = (ring: boolean, folder?: string, title = "") => {
    setActionError(null);
    const first = folders[0] ?? N.defaultFolder;
    const where = folder ?? (view.t === "note" && current ? current.folder : first);
    setSaveError(null);
    setPick(null);
    setMenu(false);
    const at = where || first;
    // a note started before and left comes back; a new note that starts from a title has its own place, so it never takes another's
    const slot = slotFor(null, title);
    const back = shelf.drafts.get(slot);
    if (back) shelf.drafts.delete(slot);
    setDraft(back ?? { id: null, slot, rev: "", folder: at, title, tags: [], text: "", orig: snap({ folder: at, title, text: "" }) });
    focusSel(title ? "textarea" : ".ed-title", ring);
  };
  const beginEdit = (note: Full, ring: boolean) => {
    setActionError(null);
    setSaveError(null);
    setPick(null);
    setMenu(false);
    const back = shelf.drafts.get(note.id);
    shelf.drafts.delete(note.id);
    // a draft for an older version is not dropped: it moves to its own place, and the editor holds the new version
    if (back && back.rev !== note.rev) {
      const old = shelf.drafts.get(staleSlot(note.id));
      // a second older draft for the same note joins the first one's text, so neither is lost
      shelf.drafts.set(staleSlot(note.id), old ? { ...back, slot: staleSlot(note.id), text: `${back.text}\n\n---\n\n${draftText(old)}` } : { ...back, slot: staleSlot(note.id) });
    }
    setStale(shelf.drafts.has(staleSlot(note.id)) ? { id: note.id, state: "found" } : null);
    setDraft(back && back.rev === note.rev ? back : { id: note.id, slot: slotFor(note.id, note.title), rev: note.rev, folder: note.folder, title: note.title, tags: note.tags, text: note.body, orig: snap({ folder: note.folder, title: note.title, text: note.body }) });
    focusSel("textarea", ring);
  };
  /** Runs `then` (which leaves the editor) after putting a draft with changes on the shelf: nothing is asked, nothing is lost */
  const leaving = (then: () => void) => {
    if (busy.current) return;
    if (draft && snap(draft) !== draft.orig) {
      // a draft on screen is not on the shelf (it came off when it opened), so a full shelf has no place for it: nothing is thrown away, the editor stays
      if (waiting(shelf) >= SHELF_MAX) { setBlocked({ then }); return; }
      shelf.drafts.set(draft.slot, draft);
    }
    setBlocked(null);
    setStale(null);
    setDraft(null);
    setPick(null);
    setSaveError(null);
    setActionError(null);
    then();
  };
  /** The owner's own choice on a full shelf: this draft's changes go, and the way they were leaving goes on */
  const discardChanges = () => {
    const go = blocked?.then;
    setBlocked(null);
    setStale(null);
    setDraft(null);
    setPick(null);
    setSaveError(null);
    setActionError(null); // a Cancel that was blocked has not put the banner away yet
    go?.();
  };
  const copyStale = async () => {
    const d = draft?.id ? shelf.drafts.get(staleSlot(draft.id)) : undefined;
    if (!d || !draft?.id) return;
    const id = draft.id;
    let ok = true;
    try { await copyText(draftText(d)); } catch { ok = false; }
    if (alive.current) setStale((cur) => (cur && cur.id === id ? { id, state: ok ? "copied" : "failed" } : cur));
  };
  /** The only way a draft for an older version goes (Save and Cancel only hide the banner) */
  const discardStale = () => {
    if (draft?.id) shelf.drafts.delete(staleSlot(draft.id));
    setStale(null);
  };
  const cancel = (ring: boolean) => leaving(() => {
    // a note being edited goes back to its page; a new one back to the control that made it (the list's New note, or the empty page's)
    if (draft?.id) focusSel(".nv h2", ring);
    else focusSel(`button[aria-label='${N.newNote}'], .notes-empty .act`, ring);
  });

  const save = async () => {
    if (!draft || busy.current) return;
    busy.current = true;
    setSaving(true);
    setSaveError(null);
    setActionError(null);
    setBlocked(null);
    const d = draft;
    try {
      const s = d.id === null
        ? await api.invoke<Summary>("note_create", { folder: d.folder.trim(), title: d.title, tags: d.tags, body: d.text })
        : await api.invoke<Summary>("note_update", { id: d.id, baseRev: d.rev, title: d.title, tags: d.tags, body: d.text });
      if (shelf.drafts.get(d.slot) === d) shelf.drafts.delete(d.slot);
      if (!alive.current) return;
      setDraft(null);
      setStale(null);
      setPick(null);
      void refresh();
      void openNote(s.id, false);
    } catch (e) {
      if (alive.current) setSaveError(asError(e));
      // the page closed while it saved and the Save failed: the text was not saved, so it is put away after all (unless a newer draft has the place)
      else if (snap(d) !== d.orig && !shelf.drafts.has(d.slot)) shelf.drafts.set(d.slot, d);
    } finally {
      busy.current = false;
      if (alive.current) setSaving(false);
    }
  };

  /** A note with this title, empty, in `folder`: for a [[link]] to a note not written yet. Returns its id */
  const makeEmpty = async (folder: string, title: string): Promise<string | NoteError> => {
    try {
      const s = await api.invoke<Summary>("note_create", { folder, title, tags: [], body: "" });
      void refresh();
      return s.id;
    } catch (e) {
      const err = asError(e);
      if (err.kind === "note_duplicate_title") {
        const found = titles.get(foldTitle(title));
        if (found?.length === 1) return found[0];
      }
      return err;
    }
  };

  const links2: NoteLinks = useMemo(() => ({
    resolve: (title) => {
      const ids = titles.get(foldTitle(title));
      return !ids ? "missing" : ids.length === 1 ? ids[0] : "ambiguous";
    },
    onNote: (id, keyboard) => void openNote(id, keyboard),
    onCreate: (title) => {
      const folder = current?.folder ?? "";
      void makeEmpty(folder, title.trim()).then((r) => {
        if (!alive.current) return;
        if (typeof r !== "string") { setActionError({ ...r, made: "linked" }); return; }
        void openNote(r, false);
      });
    },
  }), [titles, openNote, current?.folder]); // eslint-disable-line react-hooks/exhaustive-deps

  const share = async (shared: boolean): Promise<boolean> => {
    if (view.t !== "note") return false;
    setMenu(false);
    try {
      const n = await api.invoke<Item>("note_share", { id: view.id, shared });
      if (!alive.current) return false;
      setFull((f) => (f && f.id === n.id ? { ...f, ...n } : f));
      void refresh();
      return true;
    } catch (e) {
      if (alive.current) setActionError(asError(e));
      return false;
    }
  };
  const choose = async (ring: boolean) => {
    if (!current) return;
    const folder = current.folder;
    if (current.shared || (await share(true))) openAccess(folder, ring);
  };

  const remove = async (ring: boolean) => {
    if (view.t !== "note") return;
    setMenu(false);
    setActionError(null);
    try {
      const gone = await api.invoke<Summary>("note_delete", { id: view.id });
      shelf.drafts.delete(view.id);
      shelf.drafts.delete(staleSlot(view.id)); // the older version's draft goes with its note: nothing can reach it any more (Undo makes a note with a new id; #209)
      if (!alive.current) return;
      nav.current++;
      setView({ t: "deleted", note: gone });
      setFull(null);
      void refresh();
      focusSel(".note-gone button", ring);
    } catch (e) {
      if (alive.current) setActionError(asError(e));
    }
  };
  const undo = async (ring: boolean) => {
    if (view.t !== "deleted" || undoing.current) return; // a second press would ask for a note already put back
    undoing.current = true;
    setActionError(null);
    try {
      // Thoth holds the deleted text: only its id is sent
      const s = await api.invoke<Summary>("note_restore", { id: view.note.id });
      if (!alive.current) return;
      void refresh();
      void openNote(s.id, ring);
    } catch (e) {
      if (alive.current) setActionError({ ...asError(e), made: "restored" });
    } finally {
      undoing.current = false;
    }
  };

  const setLevel = async (folder: string, agent: string, level: Level) => {
    try {
      const a = await api.invoke<AccessData>("access_set", { agent, kind: "folder", target: folder, level });
      if (!alive.current) return;
      setAccess(a);
      void refresh();
    } catch (e) {
      if (alive.current) setActionError(asError(e));
    }
  };

  // ---- the editor's link picker: "[[" opens it, ↑↓ Enter Esc
  const pickItems = useMemo(() => {
    if (!pick) return [] as Summary[];
    const q = foldTitle(pick.query);
    const starts = (n: Summary) => Number(foldTitle(n.title).startsWith(q));
    return notes
      .filter((n) => n.id !== draft?.id && LINKABLE.test(n.title) && foldTitle(n.title).includes(q))
      .sort((a, b) => starts(b) - starts(a) || a.title.localeCompare(b.title))
      .slice(0, 8);
  }, [pick, notes, draft?.id]);
  const showNew = !!pick && pick.query.trim() !== "" && LINKABLE.test(pick.query.trim())
    && !notes.some((n) => foldTitle(n.title) === foldTitle(pick.query));

  const setText = (text: string) => {
    setDraft((d) => (d ? { ...d, text } : d));
    const box = root.current?.querySelector("textarea");
    const at = detect(text, box?.selectionStart ?? text.length);
    setPick((p) => (at ? { ...at, active: p && p.start === at.start ? p.active : 0 } : null));
  };
  const insertLink = (title: string) => {
    if (!draft || !pick) return;
    const box = root.current?.querySelector("textarea");
    const end = box?.selectionStart ?? draft.text.length;
    const rest = draft.text.slice(end);
    const tail = rest.startsWith("]]") ? rest.slice(2) : rest;
    const text = `${draft.text.slice(0, pick.start)}[[${title}]]${tail}`;
    caret.current = pick.start + title.length + 4;
    setDraft({ ...draft, text });
    setPick(null);
  };
  const pickNew = async () => {
    if (!draft || !pick) return;
    const title = pick.query.trim();
    setActionError(null);
    const r = await makeEmpty(draft.folder.trim(), title);
    if (!alive.current) return;
    if (typeof r !== "string") {
      setActionError({ ...r, made: "linked" });
      return;
    }
    insertLink(title);
  };
  const editorKeys = (e: React.KeyboardEvent) => {
    if (e.nativeEvent.isComposing) return;
    if ((e.metaKey || e.ctrlKey) && e.key === "Enter") {
      e.preventDefault();
      void save();
      return;
    }
    if (!pick || !(e.target instanceof HTMLTextAreaElement)) return;
    const count = pickItems.length + (showNew ? 1 : 0);
    // the list can be shorter than when the row was chosen (typing narrows it): the row is the last one there is
    const row = Math.min(pick.active, Math.max(count - 1, 0));
    if (e.key === "Escape") {
      e.preventDefault();
      e.stopPropagation();
      setPick(null);
    } else if (count > 0 && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      setPick({ ...pick, active: (row + (e.key === "ArrowDown" ? 1 : count - 1)) % count });
    } else if (count > 0 && e.key === "Enter") {
      e.preventDefault();
      const chosen = pickItems[row];
      if (chosen) insertLink(chosen.title);
      else if (showNew && row === pickItems.length) void pickNew();
    }
  };
  const moved = (e: React.SyntheticEvent) => {
    if (!(e.target instanceof HTMLTextAreaElement) || !draft) return;
    if (e.type === "keyup" && ["ArrowUp", "ArrowDown", "Enter", "Escape", "Shift", "Control", "Meta"].includes((e as React.KeyboardEvent).key)) return;
    const at = detect(e.target.value, e.target.selectionStart);
    setPick((p) => (at ? { ...at, active: p && p.start === at.start ? p.active : 0 } : null));
  };

  const openUrl = (url: string) => {
    setAsk(null);
    raw.invoke("plugin:opener|open_url", { url }).catch(() => {});
  };

  // ---- the page
  /** no rows, but not because there are no notes: something could not be seen */
  const unseen = !!loaded?.unread && notes.length === 0;
  const retryId = unopenedNote(actionError);
  const empty = loaded !== null && notes.length === 0 && !unseen && view.t === "none" && !draft;
  const sees = (folder: string) => {
    const levels = levelsOf(folder);
    const names = bots.filter((b) => levels[b.agent].level !== "never").map((b) => `${b.label} (${N.level[levels[b.agent].level]})`);
    return names.length ? N.whoFolder(folder, names.join(", ")) : undefined;
  };

  const sentFor = (folder: string): Record<string, string> =>
    Object.fromEntries(bots.map((b) => {
      const p = previews[b.agent];
      if (!p) return [b.agent, "—"];
      const always = p.always.filter((n) => inFolder(n.folder, folder));
      const relevant = p.relevant.filter((n) => inFolder(n.folder, folder));
      return [b.agent, always.length ? kb(always.reduce((sum, n) => sum + n.size, 0)) : relevant.length ? N.titlesPreview : "—"];
    }));

  /** Try again above an empty list: once it can be read, the focus goes to the search box (the button goes away) */
  const retryList = async (ring: boolean) => {
    const l = await refresh(true);
    const box = l && !(l.unread && l.notes.length === 0) && row(null);
    if (box && !typing()) focusWithDeferredRing(box, { showRing: ring });
  };

  const listPane = loaded && (
    <>
      {loaded.accessUnsafe && <div className="note-banner bad" role="alert"><p>{N.accessUnsafe}</p></div>}
      {loaded.truncated && <div className="note-banner" role="status"><p>{N.truncated}</p></div>}
      {unseen && !retryId && <div className="note-banner bad" role="alert"><p>{N.loadFailedBody}</p><button type="button" className="act quiet" onClick={(e) => void retryList(e.detail === 0)}>{N.tryAgain}</button></div>}
      <NoteList
        folders={groups} total={unseen ? undefined : notes.length} current={view.t === "note" ? view.id : undefined} query={query} hits={hits}
        plain={N.unsorted} onQuery={setQuery} onOpen={(id, keyboard) => leaving(() => void openNote(id, keyboard))} onNew={() => leaving(() => beginNew(false))}
        onFolder={(folder, keyboard) => leaving(() => openAccess(folder, keyboard))}
      />
      {loaded.unread && notes.length > 0 && <div role="status"><p className="nl-note">{N.someUnread}</p></div>}
      {loaded.linked && <div role="status"><p className="nl-note">{N.linked}</p></div>}
    </>
  );

  let detail: ReactNode = null;
  if (draft) {
    const where = N.editing;
    detail = (
      <div style={{ display: "contents" }} onKeyDown={editorKeys} onKeyUp={moved} onClick={moved}>
        <NoteCrumb folder={draft.folder.trim() || N.unsorted} where={where} onBack={() => cancel(false)} />
        <NoteEditor
          folder={draft.id === null ? draft.folder : undefined} folders={folders} onFolder={draft.id === null ? (v) => setDraft({ ...draft, folder: v }) : undefined}
          title={draft.title} text={draft.text} size={bytesOf(draft.text)} error={saveError} saving={saving}
          stale={stale && draft.id === stale.id ? { state: stale.state, onCopy: () => void copyStale(), onDiscard: discardStale } : undefined}
          full={blocked ? N.shelfFull(waiting(shelf)) : undefined} onDiscard={blocked ? discardChanges : undefined}
          onTitle={(v) => setDraft({ ...draft, title: v })} onText={setText} onCancel={() => cancel(false)} onSave={() => void save()}
          onRetry={saveError && saveError.kind !== "note_conflict" && saveError.field !== "tags" ? () => void save() : undefined}
          picker={pick && (pickItems.length > 0 || showNew) ? (
            <LinkPicker query={pick.query} items={pickItems} active={Math.min(pick.active, Math.max(pickItems.length + (showNew ? 1 : 0) - 1, 0))} onPick={(n) => insertLink(n.title)} onNew={showNew ? () => void pickNew() : undefined} />
          ) : undefined}
        />
      </div>
    );
  } else if (view.t === "access") {
    const inside = notes.filter((n) => inFolder(n.folder, view.folder));
    const levels = levelsOf(view.folder);
    detail = (
      <AccessView
        folder={view.folder} count={inside.length} size={inside.reduce((sum, n) => sum + n.size, 0)} bots={bots} levels={Object.fromEntries(bots.map((b) => [b.agent, levels[b.agent].level]))} above={levels}
        sent={sentFor(view.folder)} onLevel={(agent, level) => void setLevel(view.folder, agent, level)} onBack={toList}
      />
    );
  } else if (view.t === "deleted") {
    detail = <NoteDeleted title={view.note.title} onUndo={() => void undo(false)} onBack={toList} />;
  } else if (view.t === "note" && current) {
    const item = open ?? current;
    detail = (
      <>
        <NoteHead
          folder={item.folder || N.unsorted} where={item.shared ? N.followsFolder : N.notShared} title={item.title} onBack={toList}
          onEdit={open ? () => beginEdit(open, false) : undefined}
          onAccess={item.folder ? (keyboard) => openAccess(item.folder, keyboard) : undefined}
          onMore={open ? () => { if (menu) setMenu(false); else { setMenu(true); focusSel(".menu .mi", true); } } : undefined}
          menu={menu && open ? <NoteMenu onDelete={() => void remove(false)} onUnshare={item.shared ? () => void share(false) : undefined} /> : undefined}
        />
        {item.shared
          ? <SeenBy seen={item.seenBy} bots={bots} />
          : <UnsharedBanner who={sees(item.folder)} onChoose={item.folder ? (keyboard) => void choose(keyboard) : undefined} />}
        {ask && <LinkConfirm url={ask} onOpen={() => openUrl(ask)} onCancel={() => setAsk(null)} />}
        {open && <NoteBody><NoteMarkdown text={open.body} notes={links2} onOpen={setAsk} /></NoteBody>}
        {open && links && <Backlinks title={open.title} linked={links.linked} mentions={links.mentions} onOpen={(id, keyboard) => void openNote(id, keyboard)} />}
      </>
    );
  }

  let body: ReactNode;
  if (list === "failed") body = <NotesLoadError onRetry={() => void refresh(true)} why={whyFailed === "note_indexing" || whyFailed === "note_truncated" ? N.error[whyFailed] : undefined} />;
  else if (loaded === null) body = null;
  else if (empty) body = <NotesEmpty onNew={() => beginNew(false)} note={loaded.linked ? N.linked : undefined} />;
  else body = <NotesSplit show={view.t === "none" && !draft ? "list" : "note"} list={listPane}>{detail}</NotesSplit>;

  return (
    <section
      ref={root} className="pane notes-pane" inert={behind || undefined} aria-label={N.page}
      onMouseDown={(e) => {
        if (menu && e.target instanceof Element && !e.target.closest(".menu, [aria-haspopup='menu']")) setMenu(false);
      }}
      onKeyDown={(e) => {
        if (e.key !== "Escape" || e.nativeEvent.isComposing) return;
        if (menu) {
          e.stopPropagation();
          setMenu(false);
          focusSel("button[aria-haspopup='menu']", true);
        } else if (ask) {
          e.stopPropagation();
          setAsk(null);
        } else if (e.target instanceof HTMLInputElement && e.target.type === "search" && query) {
          e.stopPropagation();
          setQuery("");
        } else if (!draft) {
          e.stopPropagation();
          onClose(true);
        }
      }}
    >
      <header {...DRAG}>
        {toolbar}
        <h1><Mark />{T.app}</h1><span className="chat-name">{N.page}</span>
        <button type="button" className="icon notes-close" aria-label={N.close} onClick={(e) => onClose(e.detail === 0)}>{CloseIcon}</button>
      </header>
      {actionError && (
        <div className="note-banner bad" role="alert">
          <p>{actionWords(actionError)}</p>
          {retryId && <button type="button" className="act quiet" onClick={(e) => void openNote(retryId, e.detail === 0, true)}>{N.tryAgain}</button>}
          <button type="button" className="act quiet" onClick={(e) => {
            const from = actionError.opened;
            setActionError(null);
            if (from) focusOn(() => row(from), e.detail === 0);
          }}>{N.dismiss}</button>
        </div>
      )}
      {body}
    </section>
  );
}
