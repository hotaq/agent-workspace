// S34: what Rust answers (`links/mod.rs`) turned into what LinksLook shows. Pure: no IPC, no state.
import { L } from "../../copy/links.ts";
import { DEFAULT_BOT } from "../bots/listing.ts";
import type { BotColour } from "../bots/BotAvatar.tsx";
import type { ItemLink, LinkBot, LinkFilter, LinkItem, LinkKind, LinksLookProps, Offers, UndoLine, Where } from "./LinksLook.tsx";

export type Scope = "all" | { bot: string } | { folder: string };
export type RunItem =
  | { ref: string; kind: "memory"; scope: Scope; note: { id: string; text: string; outside?: boolean; pinned?: boolean } }
  | { ref: string; kind: "note"; id: string; folder: string; title: string; text: string; chars: number; rev: string };
export type RunCard = Offers & { kind: LinkKind; refs: string[]; why: string; draft: string | null; tagged?: boolean };
/** The last good run. Cards whose items changed since are already left out by Rust. */
export type LinksResult = { at: number; read: number; items: RunItem[]; cards: RunCard[]; over: number; otherEngine: number;
  /** suggestions (not related links) left out because an item of theirs changed or was deleted since the run */
  gone: Pick<RunCard, "kind" | "refs">[] };
/** `links_view` and `links_run`. `items`, `over`, `otherEngine`: what a run would read now */
export type LinksData = { engine: "codex" | "claude"; items: RunItem[]; over: number; otherEngine: number; result: LinksResult | null; undo?: UndoLine | null;
  /** files of notes a change set aside and did not yet bring back */
  waiting?: number };
export type BotName = { id: string; name: string; role: string; color: number; deleting?: boolean };

/** The characters of a note one run reads (`NOTE_HEAD`) */
const NOTE_HEAD = 1000;

function toItem(i: RunItem, bots: Map<string, LinkBot>): LinkItem {
  if (i.kind === "note") {
    return { ref: i.ref, kind: "note", title: i.title, text: i.text, where: { folder: i.folder || L.noCategory }, read: i.chars > NOTE_HEAD ? { chars: NOTE_HEAD, of: i.chars } : undefined };
  }
  // a run reads no work-folder memory: a scope is All chats or one bot
  const bot = typeof i.scope === "object" && "bot" in i.scope ? i.scope.bot : null;
  const where: Where = bot === null ? "all" : { bot: bots.get(bot) ?? { id: bot, name: L.unknownBot, role: "General", colour: 8 } };
  return { ref: i.ref, kind: "memory", text: i.note.text, where, pinned: i.note.pinned, outside: i.note.outside };
}

/** A card's id is its kind and its refs, sorted: the same pair and type is one card */
const idOf = (c: Pick<RunCard, "kind" | "refs">) => `${c.kind}:${[...c.refs].sort().join(",")}`;
export const toLinks = (cards: RunCard[]): ItemLink[] =>
  cards.map((c) => ({ ...c, id: idOf(c), why: c.why || undefined }));

export function when(at: number, now = Date.now()): string {
  const d = new Date(at);
  const day = d.toDateString() === new Date(now).toDateString() ? "today" : d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
  return `${day} ${d.getHours()}:${String(d.getMinutes()).padStart(2, "0")}`;
}

export type Ui = { running: boolean; error?: { at: number; kind: string }; reread?: boolean; dismissed: ReadonlySet<string>; filter: LinkFilter };

/** What is on screen: while a run reads, what it reads; after it, what the last run read */
export const basis = (data: LinksData, running: boolean) => (running || !data.result ? data.items : data.result.items);

/** Everything LinksLook shows, but the callbacks */
export function view(data: LinksData, ui: Ui, botList: BotName[]): LinksLookProps {
  const engine = data.engine === "claude" ? "Claude" : "Codex";
  const bots = new Map(botList.map((b) => [b.id, { id: b.id, name: b.name, role: b.role, colour: b.color as BotColour }]));
  const { result } = data;
  const shown = basis(data, ui.running);
  const items: Record<string, LinkItem> = Object.fromEntries(shown.map((i) => [i.ref, toItem(i, bots)]));
  const all = ui.running || !result ? [] : toLinks(result.cards);
  const kept = all.filter((l) => !ui.dismissed.has(l.id));
  const { bot, scope } = ui.filter;
  const fits = (ref: string) => {
    const i = items[ref];
    return !!i && (scope === "both" || i.kind === scope) && (bot === null || (typeof i.where === "object" && "bot" in i.where && i.where.bot.id === bot));
  };
  const links = bot !== null || scope !== "both" ? kept.filter((l) => l.refs.some(fits)) : kept;

  const reads = data.items.length;
  const memories = data.items.filter((i) => i.kind === "memory").length;
  const setup = ui.error && ["not_installed", "not_signed_in", "wrong_version"].includes(ui.error.kind);
  const error = ui.error && { when: when(ui.error.at).replace(/^today /, ""), reason: L.reasons[ui.error.kind] ?? L.reason, title: setup ? L.needsCodex : ["links_few", "links_busy"].includes(ui.error.kind) ? L.notStarted : undefined };
  return {
    engine,
    counts: { memories, notes: reads - memories, reads },
    leftOut: data.otherEngine,
    running: ui.running,
    last: result ? { when: when(result.at), items: result.read, ...(result.over > 0 && { read: result.read, of: result.read + result.over }) } : undefined,
    error,
    // every item and every link of the run stays on the map: filtering and dismissing never move an item
    items,
    links,
    every: all,
    dismissed: all.filter((l) => ui.dismissed.has(l.id)).map((l) => l.id),
    // one that was dismissed before its item changed is not missed
    gone: ui.running || !result ? 0 : result.gone.filter((c) => !ui.dismissed.has(idOf(c))).length,
    reread: ui.reread,
    run: result?.at,
    undo: data.undo,
    waiting: data.waiting,
    // the default bot has no memory of its own to give: All chats is its
    readers: botList.filter((b) => b.id !== DEFAULT_BOT && !b.deleting).map((b) => bots.get(b.id)!),
    // only the bots that have a memory here: no choice that shows nothing
    bots: [...bots.values()].filter((b) => Object.values(items).some((i) => typeof i.where === "object" && "bot" in i.where && i.where.bot.id === b.id)),
    filter: ui.filter,
  };
}
