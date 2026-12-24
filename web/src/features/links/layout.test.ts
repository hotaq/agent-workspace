// S34: the map's places, checked against the room a dot and its words take (links.css: 96 px + 4 px a side, 3 lines
// under the dot) on the two map widths: 340 px beside the cards at 1200, 388 px at 420. e2e/links.e2e.ts checks the
// same in a real engine with Thai and English words.
import { describe, expect, test } from "vitest";
import type { ItemLink } from "./LinksLook.tsx";
import { type At, COLS, GROUP_CLEAR, GROUP_COLS, GROUP_ROW, groupLayout, layout, ROW, route } from "./layout.ts";

/** A deterministic set: 30 links, the most a run may return, over 200 items */
const LINKS: ItemLink[] = Array.from({ length: 30 }, (_, n) => {
  const ref = (k: number) => `i${((n * 37 + k * 71) % 200) + 1}`;
  return n % 7 === 0 ? { id: `idea${n}`, kind: "idea", refs: [ref(0), ref(1), ref(2)] } : { id: `l${n}`, kind: n % 2 ? "conflict" : "duplicate", refs: n % 5 === 0 ? ["i1", ref(1)] : [ref(0), ref(1)] };
});
const ALL = Array.from({ length: 200 }, (_, n) => `i${n + 1}`);

const boxes = (width: number, map: ReturnType<typeof layout>) =>
  Object.fromEntries(Object.entries(map.spots).map(([id, [x, y]]) => {
    const cx = (x / 100) * width, cy = (y / 100) * map.height;
    return [id, { cx, cy, left: cx - 52, right: cx + 52, top: cy + 10, bottom: cy + 58 }];
  }));

describe.each([340, 388])("a %i px map", (width) => {
  const map = layout(LINKS);
  const at = boxes(width, map);
  const all = Object.values(at);

  test("no two dots' words meet, and all stay inside the map", () => {
    for (const [n, a] of all.entries()) {
      expect(a.left >= 0 && a.right <= width && a.bottom <= map.height).toBe(true);
      for (const b of all.slice(n + 1)) expect(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top).toBe(true);
    }
  });
  test("words never cover half of a line", () => {
    for (const l of LINKS) {
      const ends = l.kind === "idea" ? l.refs.map((r) => [r, l.id]) : [l.refs];
      for (const [from, to] of ends) {
        const others = Object.keys(map.spots).filter((i) => i !== from && i !== to).map((i) => map.spots[i]);
        // the whole line, however many pieces: its first piece is under its own dot's words
        const line = route(map.spots[from], map.spots[to], others, map.height).map(([x, y]) => [(x / 100) * width, (y / 100) * map.height]);
        let covered = 0, sampled = 0;
        for (let n = 1; n < line.length; n++) {
          const [ax, ay] = line[n - 1], [bx, by] = line[n];
          const steps = Math.ceil(Math.hypot(bx - ax, by - ay) / 2);
          for (let k = 0; k < steps; k++, sampled++) {
            const x = ax + ((bx - ax) * k) / steps, y = ay + ((by - ay) * k) / steps;
            if (all.some((box) => x > box.left && x < box.right && y > box.top && y < box.bottom)) covered++;
          }
        }
        expect(covered / sampled).toBeLessThan(0.5);
      }
    }
  });
});

test("the same links give the same places; the two ends of a link stay in one row where they fit", () => {
  expect(layout(LINKS)).toEqual(layout(structuredClone(LINKS)));
  const { spots } = layout([{ id: "a", kind: "conflict", refs: ["i1", "i2"] }, { id: "b", kind: "conflict", refs: ["i3", "i4"] }]);
  expect(spots.i1[1]).toBe(spots.i2[1]);
  expect(spots.i3[1]).toBe(spots.i4[1]);
  expect(spots.i3[1]).toBeGreaterThan(spots.i1[1]);
});

test("200 items are placed quickly", () => {
  const start = performance.now();
  for (let n = 0; n < 100; n++) layout(LINKS, ALL);
  const each = (performance.now() - start) / 100;
  console.log(`layout of 200 items: ${each.toFixed(3)} ms`);
  expect(Object.keys(layout(LINKS, ALL).spots).length).toBeGreaterThanOrEqual(200);
  expect(each).toBeLessThan(20);
});

test("groups sit in 2 columns, the largest circle (144 px) inside its row", () => {
  const { at, height } = groupLayout(5);
  expect(height).toBe(3 * 152);
  expect(new Set(at.map(([x]) => x))).toEqual(new Set([25, 75]));
  expect((at[2][1] - at[0][1]) * height / 100).toBeCloseTo(152);
});

/** Sets of 4 to 30 links over pools of 8 to 200 items, the same on every run */
const sets = () => {
  let seed = 7;
  const random = () => (seed = (seed * 1103515245 + 12345) % 2147483648) / 2147483648;
  return [8, 15, 30, 60, 200].flatMap((pool) => Array.from({ length: 300 }, () => Array.from({ length: 4 + Math.floor(random() * 27) }, (_, n): ItemLink => {
    const kind = random() < 0.15 ? "idea" : "conflict";
    const refs = new Set<string>();
    for (const most = kind === "idea" ? 2 + Math.floor(random() * 4) : 2; refs.size < most;) refs.add(`i${Math.floor(random() * pool)}`);
    return { id: `x${n}`, kind, refs: [...refs] };
  })));
};
/** px from `p` to the piece a-b */
const from = (p: number[], a: number[], b: number[]) => {
  const dx = b[0] - a[0], dy = b[1] - a[1];
  const t = Math.max(0, Math.min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy || 1)));
  return Math.hypot(p[0] - a[0] - t * dx, p[1] - a[1] - t * dy);
};

test("no line passes a dot that is not its end, on either map width or a wider one", () => {
  let rounds = 0, nearest = Infinity, level = Infinity;
  for (const links of [LINKS, ...sets()]) {
    const { spots, height } = layout(links);
    for (const l of links) {
      for (const [a, b] of l.kind === "idea" ? l.refs.map((r) => [r, l.id]) : [l.refs]) {
        const others = Object.keys(spots).filter((i) => i !== a && i !== b).map((i) => spots[i]);
        const at = route(spots[a], spots[b], others, height);
        if (at.length > 2) rounds++;
        for (const [width, least] of [[340, 360], [388, 640], [700, 640]]) {
          const px = ([x, y]: At) => [(x * width) / 100, (y * Math.max(least, height)) / 100];
          for (const other of others) for (let k = 1; k < at.length; k++) nearest = Math.min(nearest, from(px(other), px(at[k - 1]), px(at[k])));
        }
        expect(at.every(([x, y]) => x >= 0 && x <= 100 && y >= 0 && y <= 100)).toBe(true);
        level = Math.min(level, at.length);
      }
    }
  }
  expect(rounds).toBeGreaterThan(100);
  expect(level).toBe(2); // most lines stay straight
  expect(nearest).toBeGreaterThanOrEqual(14 - 1e-9);
});

test("no line between groups runs under another group", () => {
  for (const count of [3, 4, 5, 6, 8, 12, 20]) {
    const { at, height } = groupLayout(count);
    const px = ([x, y]: At) => [(x * 340) / 100, (y * height) / 100];
    for (let i = 0; i < count; i++) {
      for (let j = i + 1; j < count; j++) {
        const others = at.filter((_, k) => k !== i && k !== j);
        const line = route(at[i], at[j], others, height, GROUP_COLS, GROUP_ROW, GROUP_CLEAR);
        for (const other of others) for (let k = 1; k < line.length; k++) expect(from(px(other), px(line[k - 1]), px(line[k]))).toBeGreaterThanOrEqual(GROUP_CLEAR - 1e-9);
      }
    }
  }
});

test("a line that goes round is the same every time", () => {
  const { spots, height } = layout(LINKS);
  const [a, b, ...others] = Object.values(spots);
  expect(route(a, others[5], [b, ...others.slice(0, 5)], height, COLS, ROW)).toEqual(route(a, others[5], [b, ...others.slice(0, 5)], height));
});
