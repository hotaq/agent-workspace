// S34 PR 3: the Links page with its data. What the page shows is model.ts and LinksLook.tsx; here are the three
// commands and what stays while the owner is elsewhere. Nothing is kept on disk (the story: gone on quit).
import { type ReactNode, useEffect, useReducer, useState } from "react";
import type { Api } from "../chat/chat.ts";
import type { LinkFilter } from "./LinksLook.tsx";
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
  /** the page on screen, told of a change */
  changed?: () => void;
};

const kindOf = (e: unknown) => (typeof e === "object" && e !== null && "kind" in e ? String((e as { kind: unknown }).kind) : "");

export function LinksScreen({ api, shelf, bots, onOpenNote, ...page }: {
  api: Api; shelf: LinksShelf; bots: BotName[]; onOpenNote: (note: string) => void;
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
    if (shelf.running) return;
    shelf.asked++;
    set({ running: true, error: undefined });
    api.invoke<LinksData>("links_run").then(
      (data) => { shelf.asked++; set({ data, running: false, stale: false, dismissed: new Set() }); },
      // what is there to read may be why it failed: the numbers beside the button are read again
      (e) => { set({ running: false, error: kindOf(e) === "links_cancelled" ? undefined : { at: Date.now(), kind: kindOf(e) } }); load(); },
    );
  };
  useEffect(() => {
    shelf.changed = redraw;
    load();
    return () => { shelf.changed = undefined; };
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
      }} />
  );
}
