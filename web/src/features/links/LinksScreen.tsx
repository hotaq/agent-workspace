// S34 PR 3: the Links page with its data. What the page shows is model.ts and LinksLook.tsx; here are the three
// commands and what stays while the owner is elsewhere. Nothing is kept on disk (the story: gone on quit).
import { type ReactNode, useEffect, useReducer, useState } from "react";
import type { Api } from "../chat/chat.ts";
import { L } from "../../copy/links.ts";
import { T } from "../../copy/strings.ts";
import type { ItemLink, LinkAct, LinkFilter, Refused } from "./LinksLook.tsx";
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
  /** a card was acted on since the last run */
  acted?: boolean;
  /** the page on screen, told of a change */
  changed?: () => void;
};

const field = (e: unknown, key: "kind" | "message") => (typeof e === "object" && e !== null && key in e ? String((e as Record<string, unknown>)[key]) : "");
const kindOf = (e: unknown) => field(e, "kind");

export function LinksScreen({ api, shelf, bots, onOpenNote, onOpenMemory, ...page }: {
  api: Api; shelf: LinksShelf; bots: BotName[]; onOpenNote: (note: string) => void; onOpenMemory: (memory: string) => void;
  toolbar?: ReactNode; behind: boolean; narrow: boolean; onClose: (showRing: boolean) => void;
}) {
  const [, redraw] = useReducer((n: number) => n + 1, 0);
  const [filter, setFilter] = useState<LinkFilter>({ bot: null, scope: "both" });

  const set = (next: Partial<LinksShelf>) => { Object.assign(shelf, next); shelf.changed?.(); };
  const load = () => {
    const asked = ++shelf.asked;
    api.invoke<LinksData>("links_view").then(
      (data) => { if (asked === shelf.asked) set({ data, stale: false, ...(shelf.error?.read && { error: undefined }) }); },
      // what is on screen stays, and says it may be out of date; with nothing on screen the failure is all there is
      (e) => { if (asked === shelf.asked) set(shelf.data ? { stale: true } : { error: { at: Date.now(), kind: kindOf(e), read: true } }); },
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
  const write = (command: string, args: Record<string, unknown>, failed: (kind: string, message: string) => void) => {
    if (shelf.busy || shelf.running) return;
    shelf.asked++;
    set({ busy: true, refused: undefined, undoError: undefined });
    api.invoke<LinksData>(command, args).then(
      (data) => { shelf.asked++; set({ data, busy: false, stale: false, done: (shelf.done ?? 0) + 1, ...(command === "links_change" && { acted: true }) }); },
      (e) => { set({ busy: false }); failed(kindOf(e), field(e, "message")); },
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
    if (kind === "links_changed" || kind === "links_deleted" || (kind === "memory_not_allowed" && act.do !== "save")) {
      const item = shelf.data?.result?.items.find((i) => i.ref === ref);
      const text = item && (item.kind === "note" ? item.title : item.note.text);
      return set({ refused: { card: link.id, gone: true, text: L.lost(kind === "links_deleted" ? "deleted" : "edited", item?.kind, text) } });
    }
    set({ refused: { card: link.id, text: kind === "memory_pin_limit" ? L.pinLimit : T.memoryPage.error[kind] ?? L.reason } });
  });
  const undo = () => write("links_undo", {}, (kind, why) => {
    // `links_undo_changed` can never be done any more, and the read brings the change before it
    const again = kind !== "links_undo_changed";
    set({ undoError: { again, text: again ? L.undoFailed(kind) : L.cantUndo[why] ?? L.cantUndo.edited } });
    load();
  });
  useEffect(() => {
    shelf.changed = redraw;
    load();
    return () => {
      shelf.changed = undefined;
      // the Undo line is for this visit only
      void api.invoke("links_leave").catch(() => {});
      if (shelf.data) shelf.data = { ...shelf.data, undo: null };
      shelf.refused = shelf.undoError = undefined;
    };
  }, [shelf]); // eslint-disable-line react-hooks/exhaustive-deps

  const { data, running, error } = shelf;
  const look = data ? view(data, { running, error, reread: shelf.stale, dismissed: shelf.dismissed, filter }, bots) : error && { error: { when: "", reason: "" } };
  return (
    <LinksPage {...page} {...look}
      onFind={data ? find : undefined}
      onCancel={() => void api.invoke("links_cancel").catch(() => {})}
      onRetry={data ? find : () => { set({ error: undefined }); load(); }}
      onFilter={setFilter}
      onReread={load}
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
