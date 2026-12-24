// S34: where the map puts words and lines (docs/design/S34-links-v2/spec.md, section 1). Pure and without a dependency:
// the same input always gives the same map. The browser lays the words out in columns, so words never meet. Lines live in
// the gutters between the columns and in the free bands between two items, so no line crosses words.
import { L } from "../../copy/links.ts";
import type { ItemLink, LinkItem } from "./LinksLook.tsx";

/** px of the map from which it has 3 columns; below it 1 */
export const WIDE = 760;
/** up to this many items every item shows its words; above it one the run linked to nothing is a dot */
export const WORDS = 24;
/** a kind of group goes on in a second column only when a column would hold more items than this */
const WHOLE = 6;
/** px between two lines side by side, and how many fit: more share the last lane */
const LANE = 12, LANES = 8;
/** px: half a label's width, and between the middles of two labels */
const CHIP = 37;
export const APART = 32;

/** The pairs of items a link draws a line between: an idea, one from each of its items to its draft */
export const pairs = (l: ItemLink): [string, string][] => (l.kind === "idea" ? l.refs.map((ref) => [ref, l.id]) : [[l.refs[0], l.refs[1]]]);
/** Every item a link touches. An idea's draft goes by the link's id */
export const ends = (l: ItemLink) => (l.kind === "idea" ? [l.id, ...l.refs] : l.refs);

/** `kind`: 0 All chats, 1 the bots and the ideas, 2 notes */
export interface Group { id: string; name: string; kind: 0 | 1 | 2; refs: string[] }

/** By who can read, in page order: All chats, a group per bot (in the order of `bots`), the ideas' drafts, then one per
 * notes folder. Items keep the order they came in. A group with nothing in it is not there. */
export function groups(items: LinkItem[], bots: string[], drafts: string[]): Group[] {
  const found = new Map<string, Group & { at: number }>();
  const add = (id: string, name: string, kind: Group["kind"], at: number, ref: string) => {
    const group = found.get(id);
    if (group) group.refs.push(ref);
    else found.set(id, { id, name, kind, at, refs: [ref] });
  };
  for (const { ref, where } of items) {
    if (where === "all") add("all", L.allChats, 0, 0, ref);
    else if ("bot" in where) add(`bot:${where.bot.id}`, where.bot.name, 1, (bots.indexOf(where.bot.id) + 1) || bots.length + 1, ref);
    else add(`folder:${where.folder}`, L.inNotes(where.folder), 2, 0, ref);
  }
  for (const ref of drafts) add("draft", L.ideas, 1, bots.length + 2, ref);
  return [...found.values()]
    .sort((a, b) => a.kind - b.kind || a.at - b.at || a.name.localeCompare(b.name) || a.id.localeCompare(b.id))
    .map(({ id, name, kind, refs }) => ({ id, name, kind, refs }));
}

export interface Cell { g: string; ref: string }

/** `k` columns (3 or 1), each a list of items with their group. Inside a group, items with a link come first, in the
 * order of `links` (surest first). Give every link of the run here, so that a filter never moves an item. */
export function columns(all: Group[], links: ItemLink[], k: number): Cell[][] {
  const rank = new Map<string, number>();
  links.forEach((link, i) => ends(link).forEach((ref) => { if (!rank.has(ref)) rank.set(ref, i); }));
  const of = (ref: string) => rank.get(ref) ?? links.length;
  const kinds = [0, 1, 2].map((kind) => all.filter((g) => g.kind === kind)
    .flatMap((g) => [...g.refs].sort((a, b) => of(a) - of(b)).map((ref): Cell => ({ g: g.id, ref }))));
  if (k === 1) return [kinds.flat()].filter((col) => col.length);
  const share: number[] = kinds.map((list) => (list.length ? 1 : 0));
  // a kind that is missing gives its column to the longest one, which goes on in it like a newspaper; a short one stays whole
  for (let free = k - share.reduce((a, b) => a + b, 0); free > 0; free--) {
    const long = kinds.reduce((best, list, i) => (list.length / (share[i] || 1) > kinds[best].length / (share[best] || 1) ? i : best), 0);
    if (kinds[long].length / share[long] > WHOLE) share[long]++;
  }
  return kinds.flatMap((list, kind) => Array.from({ length: share[kind] }, (_, part) => list.filter((_, i) => Math.floor((i * share[kind]) / list.length) === part)))
    .filter((col) => col.length);
}

/** An item as the browser laid it out: its column and group, its first line's middle, where a line may start on each side */
export interface Box { c: number; g: string; y: number; l: number; r: number }
/** A column: its left edge, its words' left and right edge, and what stands in it, top to bottom */
export interface Col { x: number; l: number; r: number; blocks: [number, number][] }
export interface Way { id: string; pairs: [string, string][]; chip: boolean }
/** One path per link, and where its label sits: `g` is the gutter it is in */
export interface Thread { id: string; d: string; chip?: { g: number; x: number; y: number } }

interface Run { id: string; g: number; y1: number; y2: number; lane: number; x: number }
const span = (r: Run) => Math.abs(r.y2 - r.y1), lo = (r: Run) => Math.min(r.y1, r.y2), hi = (r: Run) => Math.max(r.y1, r.y2);
const px = (n: number) => Math.round(n * 10) / 10;

/** The lines for `links` (surest first) between the items measured in `box`, on a map of `width` by `height` px.
 * `apart`: px between the middles of two labels, more where they are touched */
export function route(box: Record<string, Box>, links: Way[], cols: Col[], width: number, height: number, apart = APART): Thread[] {
  if (!cols.length) return [];
  const one = cols.length === 1;
  const gut: [number, number][] = [...cols.map((c): [number, number] => [c.x, c.l]), [cols[cols.length - 1].r, width]];
  const taken: number[][] = cols.map(() => []);
  // through a column: the free band that makes the shortest way, 7 px from words and from the next line in it
  const band = (c: number, y1: number, y2: number) => {
    const last = cols[c].blocks[cols[c].blocks.length - 1];
    const edges = [0, ...cols[c].blocks.flat(), Math.max(height, (last?.[1] ?? 0) + 40)];
    const cost = (y: number) => Math.abs(y - y1) + Math.abs(y - y2);
    let best: number | undefined;
    for (let i = 0; i < edges.length; i += 2) {
      for (let y = edges[i] + 7; y <= edges[i + 1] - 7; y += 7) {
        if (taken[c].every((t) => Math.abs(t - y) >= 7) && (best === undefined || cost(y) < cost(best))) best = y;
      }
    }
    const y = best ?? edges[edges.length - 1];
    taken[c].push(y);
    return y;
  };

  const runs: Run[] = [];
  const ways = links.flatMap((link) => link.pairs.flatMap(([a, b]) => {
    let p = box[a], q = box[b];
    if (!p || !q) return [];
    if (p.c > q.c || (p.c === q.c && p.y > q.y)) [p, q] = [q, p];
    const way = { id: link.id, p, q, right: false, runs: [] as Run[] };
    const run = (g: number, y1: number, y2: number) => { const r = { id: link.id, g, y1, y2, lane: 0, x: 0 }; way.runs.push(r); runs.push(r); };
    if (p.c === q.c) {
      // one column: inside a group round the left, between two groups round the free right side
      way.right = one && p.g !== q.g;
      run(way.right ? 1 : p.c, p.y, q.y);
    } else {
      for (let c = p.c + 1, y = p.y; c <= q.c; c++) {
        const to = c === q.c ? q.y : band(c, y, q.y);
        run(c, y, to);
        y = to;
      }
    }
    return [way];
  }));

  // lanes: the shortest run gets the lane nearest the words, so that loops lie inside each other
  gut.forEach(([from, to], g) => {
    const mine = runs.filter((r) => r.g === g).sort((a, b) => span(a) - span(b));
    mine.forEach((r, i) => {
      const near = new Set(mine.slice(0, i).filter((o) => lo(o) < hi(r) + 8 && hi(o) > lo(r) - 8).map((o) => o.lane));
      while (near.has(r.lane) && r.lane < LANES - 1) r.lane++; // ponytail: from the 9th on they share a lane; the lit line tells them apart
    });
    const n = Math.max(1, ...mine.map((r) => r.lane + 1)), step = n > 1 ? Math.min(LANE, (to - from - 24) / (n - 1)) : 0;
    for (const r of mine) r.x = (from + to) / 2 + (one && g === 1 ? -1 : 1) * ((n - 1) / 2 - r.lane) * step;
  });

  // labels: each on its own line, never on another label, and where the fewest other lines pass
  const chips = new Map<string, NonNullable<Thread["chip"]>>();
  links.filter((l) => l.chip)
    .flatMap((l) => runs.filter((r) => r.id === l.id).sort((a, b) => span(b) - span(a)).slice(0, 1))
    .sort((a, b) => span(a) - span(b))
    .forEach((run) => {
      const [from, to] = gut[run.g], mid = (run.y1 + run.y2) / 2;
      // in its gutter; one narrower than a label gives way to the edge of the map, never past it
      const x = Math.min(Math.max(Math.min(Math.max(run.x, from + CHIP), to - CHIP), CHIP), width - CHIP);
      const spots = (gap: number, over: number) => {
        const ys: number[] = [];
        for (let d = 0; d <= span(run) / 2 + over; d += 4) ys.push(mid + d, mid - d);
        return ys.filter((y) => y > 12 && [...chips.values()].every((c) => c.g !== run.g || Math.abs(c.y - y) >= gap));
      };
      const cost = (y: number) => Math.abs(y - mid) + 60 * runs.filter((r) => r.g === run.g && r.id !== run.id
        && ((lo(r) < y + 12 && hi(r) > y - 12 && Math.abs(r.x - x) < CHIP) || Math.abs(r.y1 - y) < 12 || Math.abs(r.y2 - y) < 12)).length;
      const free = [spots(apart, 0), spots(APART, 0), spots(APART, 400)].find((s) => s.length) ?? [mid];
      chips.set(run.id, { g: run.g, x, y: free.reduce((best, y) => (cost(y) < cost(best) ? y : best)) });
    });

  // in from x1 level to the lane, along it, and out level to x2
  const bend = (x1: number, x2: number, r: Run) => {
    const s = Math.sign(r.y2 - r.y1), ry = Math.min(span(r) / 2, 70);
    if (span(r) < 2) return `H${px(x2)}`;
    return `H${px(x1)}C${px(x1 + (r.x - x1) * 0.6)} ${px(r.y1)} ${px(r.x)} ${px(r.y1 + s * ry * 0.4)} ${px(r.x)} ${px(r.y1 + s * ry)}`
      + `V${px(r.y2 - s * ry)}C${px(r.x)} ${px(r.y2 - s * ry * 0.4)} ${px(x2 + (r.x - x2) * 0.6)} ${px(r.y2)} ${px(x2)} ${px(r.y2)}`;
  };
  return links.flatMap(({ id }) => {
    const d = ways.filter((w) => w.id === id).map((w) => {
      const { p, q } = w;
      if (p.c === q.c) {
        const edge = w.right ? cols[0].r : cols[p.c].l, side = w.right ? "r" : "l";
        return `M${px(p[side])} ${px(p.y)}${bend(edge, edge, w.runs[0])}H${px(q[side])}`;
      }
      return `M${px(p.r)} ${px(p.y)}${w.runs.map((r) => bend(gut[r.g][0], gut[r.g][1], r)).join("")}H${px(q.l)}`;
    }).join("");
    return d ? [{ id, d, chip: chips.get(id) }] : [];
  });
}

/** Where an opened suggestion sits: over the middle of its line, inside the map's width and between `from` and `to`,
 * the part of the map that is on screen. Taller than that: it starts at `from` and the page scrolls */
export const slipAt = (on: { x: number; y: number }, slip: { width: number; height: number }, view: { width: number; from: number; to: number }) => ({
  left: Math.max(0, Math.min(view.width - slip.width, on.x - slip.width / 2)),
  top: Math.max(view.from, Math.min(view.to - slip.height, on.y - slip.height / 2)),
});
