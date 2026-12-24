// S34: the map's order and threads. Made-up items.
import { describe, expect, test } from "vitest";
import { type Anchor, columns, slipAt, threads } from "./layout.ts";
import type { ItemLink, LinkItem } from "./LinksLook.tsx";

const bot = (id: string, name: string) => ({ bot: { id, name, role: "General", colour: 8 as const } });
const item = (ref: string, where: LinkItem["where"]): LinkItem => ({ ref, kind: typeof where === "object" && "folder" in where ? "note" : "memory", where, text: ref });

describe("columns", () => {
  const items = [
    item("i1", { folder: "Work" }), item("i2", bot("trip", "Trip planner")), item("i3", "all"), item("i4", bot("gone", "Unknown bot")),
    item("i5", { folder: "Study" }), item("i6", bot("review", "Code review")), item("i7", "all"), item("i8", { folder: "Work" }),
  ];
  test("by who can read: All chats, bots in the bot list's order, folders by name; items in the order they came", () => {
    const [all, bots, folders] = columns(items, ["review", "trip"]);
    expect(all).toEqual([{ id: "all", name: "All chats", refs: ["i3", "i7"] }]);
    expect(bots.map((g) => [g.name, g.refs])).toEqual([["Code review", ["i6"]], ["Trip planner", ["i2"]], ["Unknown bot", ["i4"]]]);
    expect(folders.map((g) => [g.name, g.refs])).toEqual([["Notes · Study", ["i5"]], ["Notes · Work", ["i1", "i8"]]]);
  });
  test("a column with nothing is empty", () => {
    expect(columns([item("i1", "all")], [])).toEqual([[{ id: "all", name: "All chats", refs: ["i1"] }], [], []]);
  });
});

const at = (col: number, y: number): Anchor => ({ l: 100 + col * 300, r: 250 + col * 300, y, col });
const AT: Record<string, Anchor> = { a: at(0, 40), b: at(0, 120), c: at(0, 60), d: at(0, 140), e: at(1, 40), f: at(2, 40), draft: at(1, 200) };
const link = (kind: ItemLink["kind"], id: string, ...refs: string[]): ItemLink => ({ id, kind, refs });
const numbers = (d: string) => d.match(/-?[\d.]+/g)!.map(Number);

describe("threads", () => {
  test("between columns: from the words of the left one to the mark of the right one, whichever is named first", () => {
    const [one] = threads([link("conflict", "c", "e", "a")], AT, 900, false);
    expect(numbers(one.d)).toEqual([250, 40, 332.5, 40, 317.5, 40, 400, 40]);
    expect(one.chip).toEqual([360, 40]);
  });
  test("labels stay out of the words: before the right-hand mark between columns, and a long loop stays in the gutter", () => {
    const [across] = threads([link("conflict", "c", "a", "far")], { ...AT, far: at(2, 2000) }, 900, false);
    expect(across.chip![0]).toBe(660);
    expect(across.chip![1]).toBeGreaterThan(1500);
    expect(across.chip![1]).toBeLessThan(2000);
    const [loop] = threads([link("conflict", "c", "e", "low")], { ...AT, low: at(1, 3000) }, 900, false);
    expect(loop.chip![0]).toBe(346); // 400 - 72 * 3/4
  });
  test("in one column: a loop left of the marks; a second one there goes further out, and the labels stay apart", () => {
    const [one, two] = threads([link("duplicate", "x", "a", "b"), link("duplicate", "y", "c", "d")], AT, 900, false);
    expect(numbers(one.d)).toEqual([100, 40, 50, 40, 50, 120, 100, 120]);
    expect(numbers(two.d)[2]).toBe(28);
    expect(Math.abs(one.chip![0] - two.chip![0]) >= 72 || Math.abs(one.chip![1] - two.chip![1]) >= 26).toBe(true);
    expect(one.chip![0]).toBeGreaterThanOrEqual(34);
  });
  test("no loop leaves the map on the left", () => {
    const many = Array.from({ length: 8 }, (_, n) => link("duplicate", `d${n}`, "a", "b"));
    for (const thread of threads(many, AT, 900, false)) expect(Math.min(...numbers(thread.d))).toBeGreaterThanOrEqual(0);
  });
  test("an idea: a thread from each item to its draft, one label", () => {
    const out = threads([link("idea", "draft", "a", "e", "f")], AT, 900, false);
    expect(out.map((t) => t.key)).toEqual(["draft a", "draft e", "draft f"]);
    expect(out.filter((t) => t.chip)).toHaveLength(1);
  });
  test("a related link has no label, and on a narrow page no thread", () => {
    const links = [link("related", "r", "a", "e"), link("conflict", "c", "a", "f")];
    expect(threads(links, AT, 900, false).map((t) => !!t.chip)).toEqual([false, true]);
    expect(threads(links, AT, 360, true).map((t) => t.id)).toEqual(["c"]);
  });
  test("narrow: between columns it goes round the right side, inside the map", () => {
    const [one] = threads([link("stale", "s", "a", "f")], AT, 360, true);
    expect(numbers(one.d)).toEqual([250, 40, 360, 40, 360, 40, 850, 40]);
    expect(one.chip![0]).toBe(326);
  });
  test("an end that is not on the map is left out, and the same input gives the same threads", () => {
    const links = [link("conflict", "c", "a", "nowhere"), link("duplicate", "d", "a", "b")];
    expect(threads(links, AT, 900, false).map((t) => t.id)).toEqual(["d"]);
    expect(threads(links, AT, 900, false)).toEqual(threads(links, AT, 900, false));
  });
});

test("an opened pair is centred on its thread and stays inside the map", () => {
  const slip = { width: 600, height: 300 }, map = { width: 900, height: 700 };
  expect(slipAt([450, 350], slip, map)).toEqual({ left: 150, top: 200 });
  expect(slipAt([40, 20], slip, map)).toEqual({ left: 0, top: 8 });
  expect(slipAt([880, 690], slip, map)).toEqual({ left: 300, top: 392 });
  expect(slipAt([200, 100], slip, { width: 360, height: 200 })).toEqual({ left: 0, top: 8 });
});
