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
/** up to this many long lines are drawn at rest; with more, every long one becomes a label at both its ends */
const FEW = 4;
/** px between two lines side by side, and how many fit: more share the last lane */
const LANE = 12, LANES = 8;
/** px: half a label's height, how near the edge of its line it may sit, and between the middles of two labels */
const HIGH = 12, EDGE = 4;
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
/** A link as the map sees it. `chip`: half its label's width, 0 for a link with no label (related) */
export interface Way { id: string; pairs: [string, string][]; chip: number }

/** The order inside each group: items of a suggestion side by side, and near the items they have a line to in other
 * groups. Then the items that only a related link joins, then the rest: a related link never moves an item of a
 * suggestion. An item never leaves its group and the groups keep their order */
function arrange(groups: Group[], links: Way[], k: number): Group[] {
  const all = links.filter((l) => l.chip).flatMap((l) => l.pairs), related = links.filter((l) => !l.chip).flatMap((l) => l.pairs);
  const home = new Map(groups.flatMap((g) => g.refs.map((ref) => [ref, g.id])));
  const rank = new Map<string, number>();
  [...all, ...related].forEach((pair, i) => pair.forEach((ref) => { if (!rank.has(ref)) rank.set(ref, i); }));
  const of = (ref: string) => rank.get(ref) ?? all.length + related.length;
  // 0: in a suggestion, 1: only in related links, 2: in none
  const tier = (ref: string) => (!rank.has(ref) ? 2 : rank.get(ref)! < all.length ? 0 : 1);
  const mates = (ref: string, same: boolean) => (tier(ref) ? related : all).flatMap(([a, b]) => (a === ref ? [b] : b === ref ? [a] : []))
    .filter((o) => home.has(o) && (home.get(o) === home.get(ref) && tier(o) === tier(ref)) === same);
  // units: items of one group that a line joins, in a chain, surest first
  let now = groups.map((g) => {
    const left = [...g.refs].sort((a, b) => of(a) - of(b)), units: string[][] = [];
    while (left.length) {
      const unit: string[] = [];
      const add = (ref: string) => { left.splice(left.indexOf(ref), 1); unit.push(ref); mates(ref, true).forEach((o) => { if (left.includes(o)) add(o); }); };
      const chain = new Set([left[0]]);
      chain.forEach((ref) => mates(ref, true).forEach((o) => chain.add(o)));
      add([...chain].find((ref) => mates(ref, true).length < 2) ?? left[0]);
      units.push(unit);
    }
    return units;
  });
  // where every item stands in its column, and how long all the lines are then
  const places = (list: string[][][]) => {
    const at = new Map<string, number>(), n = [0, 0, 0];
    list.forEach((units, i) => { const c = k === 1 ? 0 : groups[i].kind; n[c]++; units.flat().forEach((ref) => at.set(ref, n[c]++)); });
    return at;
  };
  const long = (list: string[][][]) => {
    const at = places(list);
    return all.reduce((sum, [a, b]) => sum + (home.has(a) && home.has(b) ? Math.abs(at.get(a)! - at.get(b)!) : 0), 0);
  };
  const mean = (list: number[]) => list.reduce((a, b) => a + b, 0) / list.length;
  let best = now, least = long(now);
  for (let turn = 0; turn < 8; turn++) {
    for (let g = 0; g < now.length; g++) {
      const at = places(now);
      const key = new Map(now[g].map((u) => {
        const far = u.flatMap((ref) => mates(ref, false));
        return [u, mean((far.length ? far : u).map((ref) => at.get(ref)!))];
      }));
      const next = [...now[g]].sort((a, b) => tier(a[0]) - tier(b[0]) || key.get(a)! - key.get(b)!);
      now = now.map((units, i) => (i === g ? next : units));
    }
    const l = long(now);
    if (l < least) { best = now; least = l; }
  }
  return groups.map((g, i) => ({ ...g, refs: best[i].flat() }));
}

/** `k` columns (3 or 1), each a list of items with their group. Give every link of the run here, surest first, so that
 * a filter never moves an item. */
export function columns(all: Group[], links: Way[], k: number): Cell[][] {
  const near = arrange(all, links, k);
  const kinds = [0, 1, 2].map((kind) => near.filter((g) => g.kind === kind).flatMap((g) => g.refs.map((ref): Cell => ({ g: g.id, ref }))));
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

/** The links whose line is not drawn at rest: they get a label at both ends. A short line joins two neighbours of one
 * group and is always drawn; long ones only when they are few. Give every link of the run here */
export function apart(cols: Cell[][], links: Way[]): Set<string> {
  const at = new Map(cols.flatMap((col, c) => col.map((x, i) => [x.ref, { c, i, g: x.g }] as const)));
  const long = (l: Way) => l.pairs.filter(([a, b]) => {
    const p = at.get(a), q = at.get(b);
    return p && q && !(p.c === q.c && p.g === q.g && Math.abs(p.i - q.i) === 1);
  }).length;
  const named = links.filter((l) => l.chip);
  // only suggestions are counted; once there are too many, a long related line goes too
  return new Set(named.reduce((n, l) => n + long(l), 0) > FEW ? links.filter(long).map((l) => l.id) : []);
}

/** An item as the browser laid it out: its column and group, its first line's middle, where a line may start on each side */
export interface Box { c: number; g: string; y: number; l: number; r: number }
/** A column: its left edge, its words' left and right edge, and what stands in it, top to bottom */
export interface Col { x: number; l: number; r: number; blocks: [number, number][] }
/** One path per link, and where its label sits: `g` is the gutter its line is in. `over`: no free place for it.
 * `hide`: a related line that a label is in the way of; it shows only while it is lit */
export interface Thread { id: string; d: string; chip?: { g: number; x: number; y: number; over: boolean }; hide?: boolean }

interface Run { id: string; g: number; y1: number; y2: number; lane: number; x: number }
const span = (r: Run) => Math.abs(r.y2 - r.y1), lo = (r: Run) => Math.min(r.y1, r.y2), hi = (r: Run) => Math.max(r.y1, r.y2);
const px = (n: number) => Math.round(n * 10) / 10;

/** The lines for `links` (surest first) between the items measured in `box`, on a map of `width` by `height` px.
 * `gap`: px between the middles of two labels, more where they are touched */
export function route(box: Record<string, Box>, links: Way[], cols: Col[], width: number, height: number, gap = APART): Thread[] {
  if (!cols.length) return [];
  const one = cols.length === 1;
  // suggestions choose their way first: a related link never costs one its line
  const named = new Set(links.filter((l) => l.chip).map((l) => l.id));
  const last = (id: string) => Number(!named.has(id));
  links = [...links].sort((a, b) => last(a.id) - last(b.id));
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

  // lanes: the shortest run gets the lane nearest the words, so that loops lie inside each other. Related ones take what is left
  gut.forEach(([from, to], g) => {
    const mine = runs.filter((r) => r.g === g).sort((a, b) => last(a.id) - last(b.id) || span(a) - span(b));
    const first = mine.filter((r) => named.has(r.id));
    mine.forEach((r, i) => {
      const near = new Set(mine.slice(0, i).filter((o) => lo(o) < hi(r) + 8 && hi(o) > lo(r) - 8).map((o) => o.lane));
      while (near.has(r.lane) && r.lane < LANES - 1) r.lane++; // ponytail: from the 9th on they share a lane; the lit line tells them apart
    });
    // the suggestions' lanes are centred in the gutter as if there were no related line; that one stays 12 px inside
    const n = Math.max(1, ...(first.length ? first : mine).map((r) => r.lane + 1)), step = n > 1 ? Math.min(LANE, (to - from - 24) / (n - 1)) : 0;
    for (const r of mine) r.x = Math.min(to - 12, Math.max(from + 12, (from + to) / 2 + (one && g === 1 ? -1 : 1) * ((n - 1) / 2 - r.lane) * (step || LANE)));
  });

  // the paths, and points along them: a label must not sit on another line
  const drawn = new Map(links.map((l) => [l.id, { d: "", dots: [] as [number, number][] }]));
  for (const { id, p, q, right, runs: legs } of ways) {
    const o = drawn.get(id)!;
    let x = 0, y = 0;
    const line = (nx: number, ny: number) => {
      const n = Math.ceil(Math.hypot(nx - x, ny - y) / 6);
      for (let i = 0; i <= n; i++) o.dots.push([x + ((nx - x) * i) / (n || 1), y + ((ny - y) * i) / (n || 1)]);
      o.d += ny === y ? `H${px(nx)}` : nx === x ? `V${px(ny)}` : `L${px(nx)} ${px(ny)}`;
      x = nx; y = ny;
    };
    const curve = (x1: number, y1: number, x2: number, y2: number, nx: number, ny: number) => {
      for (let i = 1; i < 16; i++) {
        const t = i / 16, u = 1 - t;
        const mix = (a: number, b: number, c: number, d: number) => u * u * u * a + 3 * u * u * t * b + 3 * u * t * t * c + t * t * t * d;
        o.dots.push([mix(x, x1, x2, nx), mix(y, y1, y2, ny)]);
      }
      o.d += `C${[x1, y1, x2, y2, nx, ny].map(px).join(" ")}`;
      x = nx; y = ny;
    };
    // in from x1 level to the lane, along it, and out level to x2
    const bend = (x1: number, x2: number, r: Run) => {
      const s = Math.sign(r.y2 - r.y1), ry = Math.min(span(r) / 2, 70);
      if (span(r) < 2) return line(x2, r.y2);
      line(x1, r.y1); curve(x1 + (r.x - x1) * 0.6, r.y1, r.x, r.y1 + s * ry * 0.4, r.x, r.y1 + s * ry);
      line(r.x, r.y2 - s * ry); curve(r.x, r.y2 - s * ry * 0.4, x2 + (r.x - x2) * 0.6, r.y2, x2, r.y2);
    };
    const move = (nx: number, ny: number) => { x = nx; y = ny; o.d += `M${px(x)} ${px(y)}`; };
    if (p.c === q.c) {
      const edge = right ? cols[0].r : cols[p.c].l, side = right ? "r" : "l";
      move(p[side], p.y); bend(edge, edge, legs[0]); line(q[side], q.y);
    } else {
      move(p.r, p.y);
      for (const r of legs) bend(gut[r.g][0], gut[r.g][1], r);
      line(q.l, q.y);
    }
  }

  // labels: on their own line, never on words, on another label or on another suggestion's line. A related line gives
  // way instead. One may stand out of its gutter, in the free band between two items
  const chips: { id: string; g: number; x: number; y: number; half: number; cost: number }[] = [];
  const open = (c: number, y: number) => !cols[c] || cols[c].blocks.every(([top, bottom]) => y + HIGH <= top || y - HIGH >= bottom);
  const labelled = links.filter((l) => l.chip && drawn.get(l.id)!.dots.length)
    .map((l) => ({ l, legs: runs.filter((r) => r.id === l.id).sort((a, b) => span(b) - span(a)) }))
    .sort((a, b) => span(a.legs[0]) - span(b.legs[0]));
  for (const { l, legs } of labelled) {
    const half = l.chip;
    let best: (typeof chips)[number] | undefined;
    // the longest upright part first; another one only when that leaves no free place
    for (const run of legs) {
      const [from, to] = gut[run.g], mid = (run.y1 + run.y2) / 2;
      const others = links.filter((o) => o.chip && o.id !== l.id).map((o) => drawn.get(o.id)!.dots
        .filter(([x, y]) => x > from - 2 * half && x < to + 2 * half && y > lo(run) - 60 && y < hi(run) + 60));
      for (let dy = 0; dy <= span(run) / 2; dy += 4) {
        for (const y of dy ? [mid + dy, mid - dy] : [mid]) {
          for (let dx = 0; dx <= half - EDGE; dx += 4) {
            for (const x of dx ? [run.x + dx, run.x - dx] : [run.x]) {
              if (x - half < 0 || x + half > width || (x - half < from && !open(run.g - 1, y)) || (x + half > to && !open(run.g, y))) continue;
              if (chips.some((c) => Math.abs(c.y - y) < gap && Math.abs(c.x - x) < c.half + half + 4)) continue;
              const cost = dy / 2 + dx + 1000 * others.filter((dots) => dots.some(([a, b]) => Math.abs(a - x) < half + 4 && Math.abs(b - y) < HIGH + 4)).length;
              if (!best || cost < best.cost) best = { id: l.id, g: run.g, x, y, half, cost };
            }
          }
        }
      }
      if (best && best.cost < 1000) break;
    }
    // no free place: it is put on its line all the same and marked, so that the map gives it a label at both ends
    chips.push(best ?? { id: l.id, g: legs[0].g, x: legs[0].x, y: (legs[0].y1 + legs[0].y2) / 2, half, cost: 1000 });
  }

  const met = (dots: [number, number][]) => dots.some(([x, y]) => chips.some((c) => Math.abs(x - c.x) < c.half + 4 && Math.abs(y - c.y) < HIGH + 4));
  return links.flatMap(({ id }) => {
    const { d, dots } = drawn.get(id)!;
    const chip = chips.find((c) => c.id === id);
    return d ? [{ id, d, ...(chip && { chip: { g: chip.g, x: chip.x, y: chip.y, over: chip.cost >= 1000 } }), ...(!named.has(id) && met(dots) && { hide: true }) }] : [];
  });
}

/** Where an opened suggestion sits: over the middle of its line, inside the map's width and between `from` and `to`,
 * the part of the map that is on screen. Taller than that: it starts at `from` and the page scrolls */
export const slipAt = (on: { x: number; y: number }, slip: { width: number; height: number }, view: { width: number; from: number; to: number }) => ({
  left: Math.max(0, Math.min(view.width - slip.width, on.x - slip.width / 2)),
  top: Math.max(view.from, Math.min(view.to - slip.height, on.y - slip.height / 2)),
});
