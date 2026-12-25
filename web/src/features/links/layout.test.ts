// S34: the map's groups, columns and lines. Made-up items.
import { describe, expect, test } from "vitest";
import { apart, type Box, type Col, columns, ends, groups, pairs, route, slipAt, type Way } from "./layout.ts";
import type { ItemLink, LinkItem } from "./LinksLook.tsx";

const bot = (id: string, name: string) => ({ bot: { id, name, role: "General", colour: 8 as const } });
const item = (ref: string, where: LinkItem["where"]): LinkItem => ({ ref, kind: typeof where === "object" && "folder" in where ? "note" : "memory", where, text: ref });
const link = (kind: ItemLink["kind"], id: string, ...refs: string[]): ItemLink => ({ id, kind, refs });
const way = (l: ItemLink): Way => ({ id: l.id, pairs: pairs(l), chip: l.kind === "related" ? 0 : 36 });

test("an idea has a line from each item to its draft", () => {
  expect(pairs(link("idea", "x", "a", "b"))).toEqual([["a", "x"], ["b", "x"]]);
  expect(ends(link("idea", "x", "a", "b"))).toEqual(["x", "a", "b"]);
  expect(pairs(link("stale", "s", "a", "b"))).toEqual([["a", "b"]]);
});

describe("groups and columns", () => {
  const items = [
    item("i1", { folder: "Work" }), item("i2", bot("trip", "Trip planner")), item("i3", "all"), item("i4", bot("gone", "Unknown bot")),
    item("i5", { folder: "Study" }), item("i6", bot("review", "Code review")), item("i7", "all"), item("i8", { folder: "Work" }),
  ];
  const all = groups(items, ["review", "trip"], ["idea"]);
  const refs = (cols: ReturnType<typeof columns>) => cols.map((col) => col.map((c) => c.ref));

  test("by who can read: All chats, bots in the bot list's order, the drafts, folders by name", () => {
    expect(all.map((g) => [g.name, g.kind, g.refs])).toEqual([
      ["All chats", 0, ["i3", "i7"]],
      ["Code review", 1, ["i6"]], ["Trip planner", 1, ["i2"]], ["Unknown bot", 1, ["i4"]], ["Ideas, not saved", 1, ["idea"]],
      ["Notes · Study", 2, ["i5"]], ["Notes · Work", 2, ["i1", "i8"]],
    ]);
  });
  test("three columns, one per kind; inside a group the surest link's items come first", () => {
    const links = [way(link("conflict", "c", "i8", "i7"))];
    expect(refs(columns(all, links, 3))).toEqual([["i7", "i3"], ["i6", "i2", "i4", "idea"], ["i5", "i8", "i1"]]);
    expect(refs(columns(all, links, 1))).toEqual([["i7", "i3", "i6", "i2", "i4", "idea", "i5", "i8", "i1"]]);
  });
  test("a kind that is missing gives its column to a long one, and a short one stays whole", () => {
    const of = (chats: number) => groups([...Array.from({ length: chats }, (_, n) => item(`m${n}`, "all")), item("n1", { folder: "A" })], [], []);
    expect(refs(columns(of(14), [], 3)).map((col) => col.length)).toEqual([7, 7, 1]);
    expect(refs(columns(of(4), [], 3)).map((col) => col.length)).toEqual([4, 1]);
  });
  test("items a line joins stand side by side, and no item leaves its group", () => {
    const notes = groups(["a", "b", "c", "d"].map((r) => item(r, { folder: "A" })), [], []);
    expect(refs(columns(notes, [way(link("duplicate", "d", "a", "d"))], 1))[0]).toEqual(["a", "d", "b", "c"]);
  });
  test("a related link never parts or moves the items of a suggestion, whatever order the links come in", () => {
    const notes = groups(["a", "b", "c", "d"].map((r) => item(r, { folder: "A" })), [], []);
    const dup = way(link("duplicate", "d", "a", "b")), rel = way(link("related", "r", "a", "c"));
    for (const links of [[rel, dup], [dup, rel]]) expect(refs(columns(notes, links, 1))[0]).toEqual(["a", "b", "c", "d"]);
  });
  test("a line between neighbours stays; long ones are drawn while few, then each is named at its ends instead", () => {
    const cols = [["a", "b", "c"], ["d", "e"]].map((col, c) => col.map((ref) => ({ g: `g${c}`, ref })));
    const near = way(link("duplicate", "near", "a", "b"));
    const far = [["a", "d"], ["a", "e"], ["b", "d"], ["b", "e"]].map(([x, y], i) => way(link("conflict", `far${i}`, x, y)));
    const rel = way(link("related", "rel", "c", "e"));
    expect([...apart(cols, [near, ...far, rel])]).toEqual([]);
    // a related line is not counted, but goes with the others once there are too many
    expect([...apart(cols, [near, ...far, way(link("stale", "ac", "a", "c")), rel])]).toEqual(["far0", "far1", "far2", "far3", "ac", "rel"]);
  });
});

/** three columns of 300 px: words from 80 to 220 in each, three things in each */
const COLS: Col[] = [0, 1, 2].map((c) => ({ x: c * 300, l: c * 300 + 80, r: c * 300 + 220, blocks: [[0, 20], [30, 90], [110, 170]] }));
const box = (c: number, y: number): Box => ({ c, g: "g", y, l: c * 300 + 74, r: c * 300 + 226 });
const AT: Record<string, Box> = { a: box(0, 50), b: box(0, 130), c: box(1, 50), d: box(1, 130), e: box(2, 130), x: box(1, 210) };

/** points along a path of M, H, V and C */
function points(d: string) {
  const out: [number, number][] = [];
  let x = 0, y = 0;
  for (const [, cmd, args] of d.matchAll(/([MHVC])([^MHVC]*)/g)) {
    const n = args.trim().split(/\s+/).map(Number);
    const [x0, y0] = [x, y];
    const [x1, y1] = cmd === "H" ? [n[0], y] : cmd === "V" ? [x, n[0]] : [n.at(-2)!, n.at(-1)!];
    if (cmd !== "M") {
      for (let i = 0; i <= 40; i++) {
        const t = i / 40, u = 1 - t;
        const at = (p0: number, p1: number, p2: number, p3: number) => u * u * u * p0 + 3 * u * u * t * p1 + 3 * u * t * t * p2 + t * t * t * p3;
        out.push(cmd === "C" ? [at(x0, n[0], n[2], x1), at(y0, n[1], n[3], y1)] : [x0 + (x1 - x0) * t, y0 + (y1 - y0) * t]);
      }
    }
    [x, y] = [x1, y1];
  }
  return out;
}
const onWords = (d: string, cols = COLS) => points(d).filter(([x, y]) => cols.some((c) => x > c.l && x < c.r && c.blocks.some(([top, bottom]) => y > top && y < bottom)));

describe("lines", () => {
  const all = [link("conflict", "con", "a", "e"), link("duplicate", "dup", "a", "b"), link("stale", "old", "b", "c"), link("idea", "x", "a", "d"), link("related", "rel", "c", "d")];
  const drawn = () => route(AT, all.map(way), COLS, 900, 260);

  test("one path per link, the same for the same input, and none over words", () => {
    const out = drawn();
    expect(out.map((t) => t.id)).toEqual(["con", "dup", "old", "x", "rel"]);
    expect(out).toEqual(drawn());
    expect(out.find((t) => t.id === "x")!.d.match(/M/g)).toHaveLength(2);
    for (const thread of out) {
      expect(onWords(thread.d)).toEqual([]);
      expect(Math.min(...points(thread.d).map(([x]) => x))).toBeGreaterThanOrEqual(0);
    }
  });
  test("a label for each suggestion, none for a related link, and two in one gutter stay apart", () => {
    const chips = drawn().flatMap((t) => (t.chip ? [{ id: t.id, ...t.chip }] : []));
    expect(chips.map((c) => c.id)).toEqual(["con", "dup", "old", "x"]);
    for (const a of chips) {
      for (const b of chips) if (a !== b && a.g === b.g) expect(Math.abs(a.y - b.y)).toBeGreaterThanOrEqual(32);
    }
  });
  test("related links cost a suggestion nothing: its line and label are the same without them", () => {
    const some = all.filter((l) => l.kind !== "related").map(way);
    const rel = [link("related", "r1", "b", "c"), link("related", "r2", "a", "c"), link("related", "r3", "d", "e")].map(way);
    const own = (ways: Way[]) => route(AT, ways, COLS, 900, 260).filter((t) => !t.id.startsWith("r"));
    expect(own([...rel, ...some])).toEqual(own(some));
    expect(own([...some, ...rel])).toEqual(own(some));
  });
  test("a related line that a label is in the way of is not drawn at rest; a free one is", () => {
    const out = route(AT, [way(link("related", "met", "b", "c")), way(link("conflict", "con", "a", "d")), way(link("related", "free", "d", "e"))], COLS, 900, 260);
    expect(out.map((t) => [t.id, !!t.hide])).toEqual([["con", false], ["met", true], ["free", false]]);
  });
  test("two lines side by side in a gutter take two lanes", () => {
    const [one, two] = route(AT, [way(link("duplicate", "1", "a", "b")), way(link("duplicate", "2", "a", "b"))], COLS, 900, 260);
    expect(one.d).not.toBe(two.d);
  });
  test("one column: inside a group round the left, between groups round the free right side", () => {
    const cols: Col[] = [{ x: 0, l: 80, r: 280, blocks: [[0, 20], [30, 90], [110, 170]] }];
    const at = { a: { ...box(0, 50), r: 286 }, b: { ...box(0, 130), r: 286 }, z: { ...box(0, 150), r: 286, g: "h" } };
    const [inside, across] = route(at, [way(link("stale", "s", "a", "b")), way(link("conflict", "c", "a", "z"))], cols, 360, 200);
    expect(Math.min(...points(inside.d).map(([x]) => x))).toBeLessThan(74);
    expect(Math.max(...points(across.d).map(([x]) => x))).toBeGreaterThan(286);
    expect(onWords(inside.d, cols)).toEqual([]);
    expect(onWords(across.d, cols)).toEqual([]);
  });
  test("a label with no free place says so", () => {
    const full: Col[] = COLS.map((c) => ({ ...c, blocks: [[0, 260]] }));
    const [tight] = route(AT, [way(link("conflict", "c", "a", "c"))], full, 900, 260);
    expect(tight.chip!.over).toBe(false); // its gutter is free
    const [none] = route(AT, [{ ...way(link("conflict", "c", "a", "c")), chip: 120 }], full, 900, 260);
    expect(none.chip!.over).toBe(true);
  });
  test("an end that is not on the map is left out", () => {
    expect(route(AT, [way(link("conflict", "c", "a", "nowhere")), way(link("duplicate", "d", "a", "b"))], COLS, 900, 260).map((t) => t.id)).toEqual(["d"]);
    expect(route({}, [], [], 0, 0)).toEqual([]);
  });
});

test("an opened pair is centred on its line, inside the width and the part of the map on screen", () => {
  const slip = { width: 600, height: 300 }, view = { width: 900, from: 100, to: 700 };
  expect(slipAt({ x: 450, y: 350 }, slip, view)).toEqual({ left: 150, top: 200 });
  expect(slipAt({ x: 40, y: 20 }, slip, view)).toEqual({ left: 0, top: 100 });
  expect(slipAt({ x: 880, y: 690 }, slip, view)).toEqual({ left: 300, top: 400 });
  expect(slipAt({ x: 200, y: 300 }, slip, { width: 360, from: 100, to: 200 })).toEqual({ left: 0, top: 100 });
});
