// S34: where the map puts things. Pure, no dependency: the same input always gives the same picture.
// Every dot has a cell of its own, and its words (96 px wide, 3 lines) hang inside that cell, so words never meet.
// A line between two rows is at least one row high and the words take less than half of a row, so words never cover
// most of a line. A line inside one row runs at the dots' height, above the words.
// No line passes a dot that is not its end, where it would read as a third end: such a line goes round (`route`).
import type { ItemLink, Spots } from "./LinksLook.tsx";

/** px. 3 columns fit the 340 px side map; a row is over twice the height of 3 lines of words */
export const COLS = 3, ROW = 120, TOP = 32;
export const GROUP_COLS = 2, GROUP_ROW = 152;
/** px on a map `WIDTH` wide, the narrowest: how near another dot's middle a straight line may come; a group's largest
 * circle is 72 px in radius. `UP`: how far over the dot between them a line inside one row goes */
const WIDTH = 340, CLEAR = 14, UP = 18;
export const GROUP_CLEAR = 73;
export type At = readonly [number, number];

/** The corners of the line from `a` to `b`, in % like the spots, on a map `height` px high: straight, unless that
 * passes within `clear` of one of `others`. Then it goes round through the gaps between the cells. */
export function route(a: At, b: At, others: At[], height: number, cols = COLS, row = ROW, clear = CLEAR): At[] {
  const px = ([x, y]: At) => [(x * WIDTH) / 100, (y * height) / 100];
  const [ax, ay] = px(a), [bx, by] = px(b);
  const dx = bx - ax, dy = by - ay;
  const near = others.some((other) => {
    const [x, y] = px(other);
    const t = Math.max(0, Math.min(1, ((x - ax) * dx + (y - ay) * dy) / (dx * dx + dy * dy || 1)));
    return Math.hypot(x - ax - t * dx, y - ay - t * dy) < clear;
  });
  if (!near) return [a, b];
  if (Math.abs(dy) < 1) return [a, [(a[0] + b[0]) / 2, a[1] - (UP / height) * 100], b];
  if (dy < 0) return route(b, a, others, height, cols, row, clear).reverse();
  // down the gap beside `a`, on the side of `b`; in one column on the right, but not along the map's edge
  const right = b[0] > a[0] || (b[0] === a[0] && a[0] < 100 - 100 / cols);
  const x = a[0] + (right ? 50 : -50) / cols;
  const half = (row / 2 / height) * 100;
  return [a, [x, a[1] + half], [x, b[1] - half], b];
}

/** Dots for `links` (surest first) and then for `alone`, the ids without a line. `height` is in px, `spots` in %. */
export function layout(links: ItemLink[], alone: string[] = [], cols = COLS, row = ROW): { spots: Spots; height: number } {
  const cells: (string | undefined)[] = [];
  const seen = new Set<string>();
  const add = (ids: string[]) => {
    const fresh = ids.filter((id) => !seen.has(id) && seen.add(id));
    // the ends of one link stay in one row when they can: a level line has no words on it
    const left = cols - (cells.length % cols);
    if (fresh.length > left && fresh.length <= cols) cells.length += left;
    cells.push(...fresh);
  };
  for (const l of links) add(l.kind === "idea" ? [...l.refs, l.id] : l.refs);
  for (const id of alone) add([id]);
  const height = Math.ceil(cells.length / cols) * row;
  const spots: Record<string, [number, number]> = {};
  cells.forEach((id, i) => {
    if (id !== undefined) spots[id] = [(((i % cols) + 0.5) / cols) * 100, ((Math.floor(i / cols) * row + Math.min(TOP, row / 2)) / height) * 100];
  });
  return { spots, height };
}

/** Where the groups of a big set sit, in the order given: the middles of a 2-column grid */
export function groupLayout(count: number): { at: [number, number][]; height: number } {
  const height = Math.ceil(count / GROUP_COLS) * GROUP_ROW;
  return { height, at: Array.from({ length: count }, (_, i) => [(((i % GROUP_COLS) + 0.5) / GROUP_COLS) * 100, ((Math.floor(i / GROUP_COLS) + 0.5) * GROUP_ROW / height) * 100]) };
}
