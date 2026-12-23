// S34: the map's places, checked against the room a dot and its words take (links.css: 96 px + 4 px a side, 3 lines
// under the dot) on the two map widths: 340 px beside the cards at 1200, 388 px at 420. e2e/links.e2e.ts checks the
// same in a real engine with Thai and English words.
import { describe, expect, test } from "vitest";
import type { ItemLink } from "./LinksLook.tsx";
import { groupLayout, layout } from "./layout.ts";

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
        const a = at[from], b = at[to];
        let covered = 0;
        for (let k = 0; k <= 400; k++) {
          const x = a.cx + ((b.cx - a.cx) * k) / 400, y = a.cy + ((b.cy - a.cy) * k) / 400;
          if (all.some((box) => x > box.left && x < box.right && y > box.top && y < box.bottom)) covered++;
        }
        expect(covered / 401).toBeLessThan(0.5);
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
