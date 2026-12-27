// S34: the Links page with its data. What the page shows is model.ts and LinksLook.tsx; here are the
// commands and what stays while the owner is elsewhere. Nothing is kept on disk (the story: gone on quit).
import { type ReactNode, useEffect, useReducer, useState } from "react";
import type { Api } from "../chat/chat.ts";
import { L } from "../../copy/links.ts";
import { N } from "../../copy/notes.ts";
import { T } from "../../copy/strings.ts";
import type { ItemLink, LinkAct, LinkFilter, Refused } from "./LinksLook.tsx";
import type { Confirm, NoteActions, NoteAsk, NotePanel, Start } from "./LinksNote.tsx";
import { LinksPage } from "./LinksPage.tsx";
import { type BotName, type LinksData, basis, view } from "./model.ts";

/** Held by the window, so that a run goes on, and its result stays, when the page is closed */
export type LinksShelf = {
  data: LinksData | null;
  running: boolean;
  /** counts the answers asked for: an older one never replaces a newer one */
  asked: number;
  dismissed: Set<string>;
  /** the last read failed: the map on screen may be out of date */
  stale?: boolean;
  /** `read`: a read's failure, ended by the next read that works; a run's failure stays */
  error?: { at: number; kind: string; read?: boolean };
  /** a press is being written: one at a time */
  busy?: boolean;
  /** why the last press on a card wrote nothing */
  refused?: Refused;
  undoError?: { text: string; again: boolean };
  /** counts the changes and undos written */
  done?: number;
  /** a change of two notes on the opened card */
  note?: NotePanel;
  /** counts what was asked about notes: an answer to a question that was left is not shown */
  noteAsked?: number;
  /** a card was acted on since the last run */
  acted?: boolean;
  /** the page on screen, told of a change */
  changed?: () => void;
};

const field = (e: unknown, key: "kind" | "message" | "why") => (typeof e === "object" && e !== null && key in e ? String((e as Record<string, unknown>)[key]) : "");
const kindOf = (e: unknown) => field(e, "kind");
/** a save that fails again however often it is pressed: the words say what to change, and where */
const notSaved = (kind: string, why: string) =>
  kind === "note_too_big" ? L.notes.tooBig
    : kind === "note_secret_detected" || kind === "note_invalid" ? L.notes.fixInNotes[kind]?.[why] ?? N.fieldError[kind]?.[why] ?? N.error[kind]
    : undefined;

export function LinksScreen({ api, shelf, bots, unsaved, onOpenNote, onOpenMemory, ...page }: {
  api: Api; shelf: LinksShelf; bots: BotName[];
  /** the notes with changes that are not saved: Rust writes nothing over one */
  unsaved: () => string[]; onOpenNote: (note: string) => void; onOpenMemory: (memory: string) => void;
  toolbar?: ReactNode; behind: boolean; narrow: boolean; onClose: (showRing: boolean) => void;
}) {
  const [, redraw] = useReducer((n: number) => n + 1, 0);
  const [filter, setFilter] = useState<LinkFilter>({ bot: null, scope: "both" });

  const set = (next: Partial<LinksShelf>) => { Object.assign(shelf, next); shelf.changed?.(); };
  // `then` goes on screen with what was read, also when the read failed or a newer one was asked for
  const load = (then?: Partial<LinksShelf>) => {
    const asked = ++shelf.asked;
    api.invoke<LinksData>("links_view").then(
      (data) => set({ ...then, ...(asked === shelf.asked && { data, stale: false, ...(shelf.error?.read && { error: undefined }) }) }),
      // what is on screen stays, and says it may be out of date; with nothing on screen the failure is all there is
      (e) => set({ ...then, ...(asked === shelf.asked && (shelf.data ? { stale: true } : { error: { at: Date.now(), kind: kindOf(e), read: true } })) }),
    );
  };
  const find = () => {
    if (shelf.running || shelf.busy) return;
    shelf.asked++;
    set({ running: true, error: undefined, refused: undefined, undoError: undefined });
    api.invoke<LinksData>("links_run").then(
      (data) => { shelf.asked++; set({ data, running: false, stale: false, acted: false, dismissed: new Set() }); },
      // what is there to read may be why it failed: the numbers beside the button are read again
      (e) => { set({ running: false, error: kindOf(e) === "links_cancelled" ? undefined : { at: Date.now(), kind: kindOf(e) } }); load(); },
    );
  };
  const write = (command: string, args: Record<string, unknown>, failed: (kind: string, message: string, why: string) => void) => {
    if (shelf.busy || shelf.running) return;
    shelf.asked++;
    set({ busy: true, refused: undefined, undoError: undefined });
    api.invoke<LinksData>(command, args).then(
      (data) => { shelf.asked++; set({ data, busy: false, stale: false, note: undefined, done: (shelf.done ?? 0) + 1, ...(command !== "links_undo" && { acted: true }) }); },
      (e) => { set({ busy: false }); failed(kindOf(e), field(e, "message"), field(e, "why")); },
    );
  };
  // `at` names the run the card is from: Rust refuses a press on an older one. No read after a refusal, so that the card
  // stays as the owner saw it, with why nothing happened; only a new question needs the new list.
  const change = (link: ItemLink, act: LinkAct) => write("links_change", { at: shelf.data?.result?.at, kind: link.kind, refs: link.refs, act }, (kind, ref) => {
    if (kind === "links_confirm" && (act.do === "keep" || act.do === "delete")) {
      set({ refused: { card: link.id, text: L.ask.moved, ask: { do: act.do, item: act.item } } });
      return load();
    }
    // only a save can name a bot that was deleted; a keep or delete that is not allowed any more is a change too
    if (kind === "links_changed" || kind === "links_deleted" || kind === "links_moved" || (kind === "memory_not_allowed" && act.do !== "save")) {
      const item = shelf.data?.result?.items.find((i) => i.ref === ref);
      const text = item && (item.kind === "note" ? item.title : item.note.text);
      return set({ refused: { card: link.id, gone: true, text: L.lost(kind === "links_deleted" ? "deleted" : kind === "links_moved" ? "moved" : "edited", item?.kind, text) } });
    }
    set({ refused: { card: link.id, text: kind === "memory_pin_limit" ? L.pinLimit : T.memoryPage.error[kind] ?? L.reason } });
  });
  // why a change of notes wrote nothing. The text typed into "Edit…" stays
  const refuse = (link: ItemLink, kind: string, ref: string, why: string) => {
    const item = shelf.data?.result?.items.find((i) => i.ref === ref);
    const title = item?.kind === "note" ? item.title : undefined;
    const how = kind === "links_changed" ? "edited" : kind === "links_deleted" ? "deleted" : kind === "links_moved" ? "moved" : null;
    const refused: Refused = how ? { card: link.id, gone: true, text: L.lost(how, title === undefined ? undefined : "note", title) }
      : kind === "links_both_kept" ? { card: link.id, gone: true, text: L.notes.bothKept }
      : { card: link.id, text: kind === "links_unsaved" ? L.notes.unsaved(title) : kind === "access_unsafe" ? L.notes.accessUnsafe : notSaved(kind, why) ?? L.notes.failed };
    const n = shelf.note;
    set({ refused, note: n?.start && { card: n.card, start: n.start } });
  };
  const at = (link: ItemLink) => ({ at: shelf.data?.result?.at, kind: link.kind, refs: link.refs, unsaved: unsaved() });
  // a read for the panel: nothing is written
  const ask = <T,>(command: string, link: ItemLink, args: Record<string, unknown>, panel: (answer: T) => NotePanel) => {
    if (shelf.busy || shelf.running) return;
    const mine = (shelf.noteAsked = (shelf.noteAsked ?? 0) + 1);
    set({ busy: true, refused: undefined, undoError: undefined });
    api.invoke<T>(command, { ...at(link), ...args }).then(
      (answer) => set({ busy: false, ...(mine === shelf.noteAsked && { note: panel(answer) }) }),
      (e) => { set({ busy: false }); if (mine === shelf.noteAsked) refuse(link, kindOf(e), field(e, "message"), field(e, "why")); },
    );
  };
  const question = (link: ItemLink, what: NoteAsk, moved?: boolean) => {
    const start = shelf.note?.card === link.id ? shelf.note.start : undefined;
    ask<Confirm>("links_note_view", link, { ask: what }, (confirm) => ({ card: link.id, start, confirm, ask: what, moved }));
  };
  const notes: NoteActions = {
    start: (link) => ask<Start>("links_note_start", link, {}, (start) => ({ card: link.id, start })),
    view: question,
    apply: (link, ticket) => {
      const asked = shelf.note?.ask;
      write("links_note_apply", { ...at(link), ticket }, (kind, ref, why) => {
        // something moved since the question: it is asked again, with what is there now; a question that was left is not,
        // and the card says why nothing happened
        if (kind === "links_confirm" && asked) {
          if (shelf.note?.confirm?.ticket === ticket) question(link, asked, true);
          else set({ refused: { card: link.id, text: L.notes.moved } });
          return;
        }
        refuse(link, kind, ref, why);
      });
    },
    back: () => { const n = shelf.note; if (n) set({ note: n.start && { card: n.card, start: n.start }, refused: undefined }); },
    close: () => {
      shelf.noteAsked = (shelf.noteAsked ?? 0) + 1;
      // a card that no longer holds goes on saying so
      if (shelf.note) set({ note: undefined, ...(!shelf.refused?.gone && { refused: undefined }) });
    },
  };
  const undo = () => {
    const note = !!shelf.data?.undo?.note;
    write("links_undo", { unsaved: unsaved() }, (kind, why) => {
      // never to be done any more, and the read brings the change before it: both go on screen at once
      if (kind === "links_undo_changed" || kind === "links_both_kept") {
        const text = note ? L.notes.cantUndo[kind === "links_both_kept" ? kind : why] ?? L.notes.cantUndo.noteEdited : L.cantUndo[why] ?? L.cantUndo.edited;
        set({ busy: true });
        return load({ busy: false, undoError: { again: false, text } });
      }
      set({ undoError: { again: true, text: note ? L.notes.undoFailed(kind) : L.undoFailed(kind) } });
      load();
    });
  };
  useEffect(() => {
    shelf.changed = redraw;
    load();
    return () => {
      shelf.changed = undefined;
      // the Undo line is for this visit only
      void api.invoke("links_leave").catch(() => {});
      if (shelf.data) shelf.data = { ...shelf.data, undo: null };
      shelf.refused = shelf.undoError = shelf.note = undefined;
      shelf.noteAsked = (shelf.noteAsked ?? 0) + 1;
    };
  }, [shelf]); // eslint-disable-line react-hooks/exhaustive-deps

  const { data, running, error } = shelf;
  const look = data ? view(data, { running, error, reread: shelf.stale, dismissed: shelf.dismissed, filter }, bots) : error && { error: { when: "", reason: "" } };
  return (
    <LinksPage {...page} {...look}
      onFind={data ? find : undefined}
      onCancel={() => void api.invoke("links_cancel").catch(() => {})}
      onRetry={data ? find : () => { set({ error: undefined }); load(); }}
      note={shelf.note}
      notes={notes}
      onFilter={setFilter}
      onReread={() => load()}
      onDismiss={(id) => set({ dismissed: new Set(shelf.dismissed).add(id) })}
      onUndo={(id) => set({ dismissed: new Set([...shelf.dismissed].filter((d) => d !== id)) })}
      onOpenNote={(ref) => {
        const item = data && basis(data, running).find((i) => i.ref === ref);
        if (item && item.kind === "note") onOpenNote(item.id);
      }}
      onOpenMemory={(ref) => {
        const item = data && basis(data, running).find((i) => i.ref === ref);
        if (item && item.kind === "memory") onOpenMemory(item.note.id);
      }}
      onChange={change}
      onUndoChange={undo}
      onSeen={() => { const { gone } = shelf.refused ?? {}; set({ refused: undefined }); if (gone) load(); }}
      refused={shelf.refused}
      undoError={shelf.undoError}
      done={shelf.done}
      acted={shelf.acted} />
  );
}
