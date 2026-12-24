// S34: what Rust answers (`links/mod.rs`) turned into what LinksLook shows. Pure: no IPC, no state.
import { L } from "../../copy/links.ts";
import type { BotColour } from "../bots/BotAvatar.tsx";
import { groupLayout, layout } from "./layout.ts";
import type { ItemLink, LinkBot, LinkFilter, LinkGroup, LinkItem, LinkKind, LinksLookProps, Where } from "./LinksLook.tsx";

export type Scope = "all" | { bot: string } | { folder: string };
export type RunItem =
  | { ref: string; kind: "memory"; scope: Scope; note: { id: string; text: string; outside?: boolean; pinned?: boolean } }
  | { ref: string; kind: "note"; id: string; folder: string; title: string; text: string; chars: number; rev: string };
export type RunCard = { kind: LinkKind; refs: string[]; why: string; draft: string | null };
/** The last good run. Cards whose items changed since are already left out by Rust. */
export type LinksResult = { at: number; read: number; items: RunItem[]; cards: RunCard[]; over: number; otherEngine: number };
/** `links_view` and `links_run`. `items`, `over`, `otherEngine`: what a run would read now */
export type LinksData = { engine: "codex" | "claude"; items: RunItem[]; over: number; otherEngine: number; result: LinksResult | null };
export type BotName = { id: string; name: string; role: string; color: number };

/** The characters of a note one run reads (`NOTE_HEAD`) */
const NOTE_HEAD = 1000;
/** A run reads at most this many items: from there the map shows groups */
export const BIG = 200;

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
export const toLinks = (cards: RunCard[]): ItemLink[] =>
  cards.map((c) => ({ id: `${c.kind}:${[...c.refs].sort().join(",")}`, kind: c.kind, refs: c.refs, why: c.why || undefined, draft: c.draft }));

/** Where an item is: the groups of a big set. Named by Thoth, never by the model. */
function place(i: LinkItem): { id: string; name: string } {
  if (i.where === "all") return { id: "all", name: L.allChats };
  return "bot" in i.where ? { id: `bot:${i.where.bot.id}`, name: i.where.bot.name } : { id: `folder:${i.where.folder}`, name: i.where.folder };
}

export function when(at: number, now = Date.now()): string {
  const d = new Date(at);
  const day = d.toDateString() === new Date(now).toDateString() ? "today" : d.toLocaleDateString("en-US", { month: "short", day: "numeric" });
  return `${day} ${d.getHours()}:${String(d.getMinutes()).padStart(2, "0")}`;
}

export type Ui = { running: boolean; error?: { at: number; kind: string }; dismissed: ReadonlySet<string>; filter: LinkFilter; group: string | null };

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
  const filtered = bot !== null || scope !== "both";
  let links = filtered ? kept.filter((l) => l.refs.some(fits)) : kept;

  const big = shown.length >= BIG;
  let groups: LinkGroup[] | undefined;
  let groupLinks: [string, string][] | undefined;
  let height = 0;
  const of = (ref: string) => place(items[ref]).id;
  const group = big && !ui.running ? ui.group : null;
  if (big) {
    const counts = new Map<string, { name: string; count: number }>();
    for (const i of Object.values(items)) {
      const p = place(i);
      counts.set(p.id, { name: p.name, count: (counts.get(p.id)?.count ?? 0) + 1 });
    }
    const spot = groupLayout(counts.size);
    groups = [...counts].sort(([a, x], [b, y]) => y.count - x.count || a.localeCompare(b)).map(([id, g], n) => ({ id, ...g, at: spot.at[n] }));
    height = spot.height;
    const pairs = new Map<string, [string, string]>();
    for (const l of links) {
      const [first, ...rest] = [...new Set(l.refs.map(of))].sort();
      for (const other of rest) pairs.set(`${first}\n${other}`, [first, other]);
    }
    groupLinks = [...pairs.values()];
  }
  // an open group keeps every link that touches it, with the other end: a link across two places is not lost
  if (group !== null) links = links.filter((l) => l.refs.some((r) => of(r) === group));

  const linked = new Set(links.flatMap((l) => l.refs));
  const unlinked = Object.keys(items).filter((r) => !linked.has(r) && (group === null || of(r) === group)).length;
  let spots: LinksLookProps["spots"] = {};
  if (!big || group !== null) {
    // a run has no lines and no words yet: the dots sit close
    const map = ui.running ? layout([], Object.keys(items), 8, 40) : layout(links);
    spots = map.spots;
    height = map.height;
  }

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
    items,
    links,
    spots,
    mapHeight: height,
    groups,
    groupLinks,
    group,
    unlinked: ui.running ? 0 : unlinked,
    dismissed: all.length - kept.length,
    // only the bots that have a memory here: no choice that shows nothing
    bots: [...bots.values()].filter((b) => Object.values(items).some((i) => typeof i.where === "object" && "bot" in i.where && i.where.bot.id === b.id)),
    filter: ui.filter,
  };
}
