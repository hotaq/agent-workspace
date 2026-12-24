// S34: the map (design A). Pure, no dependency: the same input always gives the same picture. The browser wraps the
// words; these functions set the order of the items and draw the threads between the boxes it measured.
import { L } from "../../copy/links.ts";
import type { ItemLink, LinkItem, LinkKind } from "./LinksLook.tsx";

export interface MapGroup { id: string; name: string; refs: string[] }
export type Columns = [MapGroup[], MapGroup[], MapGroup[]];

/** Three columns by who can read: All chats, one section per bot (in the order of `bots`), one per notes folder.
 * Items keep the order they came in. A section with nothing in it is not there. */
export function columns(items: LinkItem[], bots: string[]): Columns {
  const found = new Map<string, MapGroup & { col: number; at: number }>();
  for (const { ref, where } of items) {
    const [id, name, col, at] = where === "all" ? ["all", L.allChats, 0, 0]
      : "bot" in where ? [`bot:${where.bot.id}`, where.bot.name, 1, (bots.indexOf(where.bot.id) + 1) || bots.length + 1]
        : [`folder:${where.folder}`, L.inNotes(where.folder), 2, 0];
    const group = found.get(id);
    if (group) group.refs.push(ref);
    else found.set(id, { id, name, col, at, refs: [ref] });
  }
  const column = (col: number) => [...found.values()].filter((g) => g.col === col)
    .sort((a, b) => a.at - b.at || a.name.localeCompare(b.name) || a.id.localeCompare(b.id))
    .map(({ id, name, refs }) => ({ id, name, refs }));
  return [column(0), column(1), column(2)];
}

/** Where an item's threads end, in px from the map's top left: left of its mark, right of its words */
export interface Anchor { l: number; r: number; y: number; col: number }
/** `id`: the link's; an idea has one thread from each of its items to its draft, and one label for them all */
export interface Thread { key: string; id: string; kind: LinkKind; d: string; chip?: [number, number] }

/** px. A label is centred on its point: how far from the left edge it may sit, and how near another label */
const EDGE = 34, CHIP_W = 72, CHIP_H = 26;
/** px. The space left of a column's marks has no words: a loop bulges no further than this, and the label of a thread
 * between columns sits this far before its end, so no label ever covers an item's words */
const LOOP = 72, GUTTER = 40;

/** The threads for `links` (surest first) between the items measured in `at`, on a map `width` px wide. `narrow`: the
 * columns are one above the other, and links with nothing to do are left out. */
export function threads(links: ItemLink[], at: Record<string, Anchor>, width: number, narrow: boolean): Thread[] {
  const loops: number[] = [], chips: [number, number][] = [], out: Thread[] = [];
  for (const link of links) {
    if (narrow && link.kind === "related") continue;
    let labelled = link.kind === "related";
    for (const [a, b] of link.kind === "idea" ? link.refs.map((ref) => [ref, link.id]) : [link.refs]) {
      let p = at[a], q = at[b];
      if (!p || !q) continue;
      let d: string, x: number, y = (p.y + q.y) / 2;
      if (p.col === q.col) {
        // round the left of the marks; loops with nearly the same middle go further out
        const lane = narrow || labelled ? 0 : loops.filter((m) => Math.abs(m - y) < 60).length;
        if (!labelled) loops.push(y);
        const bulge = Math.min(LOOP, 34 + Math.abs(q.y - p.y) * (narrow ? 0.12 : 0.2) + lane * 22);
        d = `M${p.l} ${p.y}C${Math.max(0, p.l - bulge)} ${p.y} ${Math.max(0, q.l - bulge)} ${q.y} ${q.l} ${q.y}`;
        x = (p.l + q.l) / 2 - bulge * 0.75;
      } else if (narrow) {
        // one column above the other: round the free right side
        d = `M${p.r} ${p.y}C${width} ${p.y} ${width} ${q.y} ${q.r} ${q.y}`;
        x = width - EDGE;
      } else {
        if (p.l > q.l) [p, q] = [q, p];
        const reach = Math.max(40, (q.l - p.r) * 0.55);
        d = `M${p.r} ${p.y}C${p.r + reach} ${p.y} ${q.l - reach} ${q.y} ${q.l} ${q.y}`;
        // the point of the curve just before the right-hand mark
        let from = 0, to = 1;
        for (let n = 0; n < 20; n++) {
          const t = (from + to) / 2, u = 1 - t;
          if (u * u * u * p.r + 3 * u * u * t * (p.r + reach) + 3 * u * t * t * (q.l - reach) + t * t * t * q.l < q.l - GUTTER) from = t;
          else to = t;
        }
        x = q.l - GUTTER;
        y = p.y + (q.y - p.y) * from * from * (3 - 2 * from);
      }
      const thread: Thread = { key: `${link.id} ${a}`, id: link.id, kind: link.kind, d };
      if (!labelled) {
        x = Math.max(EDGE, x);
        while (chips.some(([cx, cy]) => Math.abs(cx - x) < CHIP_W && Math.abs(cy - y) < CHIP_H)) y += CHIP_H;
        chips.push((thread.chip = [x, y]));
        labelled = true;
      }
      out.push(thread);
    }
  }
  return out;
}

/** Where an opened pair sits: centred on its thread's label, kept inside the map */
export const slipAt = ([x, y]: [number, number], slip: { width: number; height: number }, map: { width: number; height: number }) => ({
  left: Math.max(0, Math.min(map.width - slip.width, x - slip.width / 2)),
  top: Math.max(8, Math.min(map.height - slip.height - 8, y - slip.height / 2)),
});
