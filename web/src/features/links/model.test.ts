// S34: what Rust answers, as the page shows it. Made-up items.
import { describe, expect, test } from "vitest";
import { type LinksData, type RunItem, type Ui, toLinks, view, when } from "./model.ts";

const BOTS = [{ id: "default", name: "Default", role: "General", color: 8 }, { id: "review", name: "Code review", role: "Code", color: 3 }];
const memory = (ref: string, scope: "all" | { bot: string }, text = ref): RunItem => ({ ref, kind: "memory", scope, note: { id: `m-${ref}`, text } });
const note = (ref: string, folder: string, chars = 20): RunItem => ({ ref, kind: "note", id: `n-${ref}`, folder, title: ref, text: "words", chars, rev: "r" });
const ITEMS: RunItem[] = [memory("i1", "all"), memory("i2", { bot: "review" }), note("i3", "Study", 1475), note("i4", "", 1000), memory("i5", { bot: "gone" })];
const data = (more?: Partial<LinksData>): LinksData => ({ engine: "codex", items: ITEMS, over: 0, otherEngine: 2, result: null, ...more });
const result = (more?: Partial<NonNullable<LinksData["result"]>>) => ({ at: Date.now(), gone: [] as { kind: "conflict" | "duplicate" | "stale" | "idea"; refs: string[] }[], read: ITEMS.length, items: ITEMS, over: 0, otherEngine: 0, cards: [{ kind: "conflict" as const, refs: ["i2", "i1"], why: "They disagree.", draft: null }, { kind: "related" as const, refs: ["i3", "i4"], why: "", draft: null }], ...more });
const UI: Ui = { running: false, dismissed: new Set(), filter: { bot: null, scope: "both" } };

describe("view", () => {
  test("counts and left out are of the next run; a long note says how much was read", () => {
    const v = view(data(), UI, BOTS);
    expect(v.counts).toEqual({ memories: 3, notes: 2, reads: 5 });
    expect(v.leftOut).toBe(2);
    expect(v.engine).toBe("Codex");
    expect(v.items!.i3.read).toEqual({ chars: 1000, of: 1475 });
    expect(v.items!.i4).toMatchObject({ read: undefined, where: { folder: "No category" } });
    expect(v.items!.i5.where).toMatchObject({ bot: { name: "Unknown bot" } });
    expect(v.last).toBeUndefined();
    expect(v.links).toEqual([]);
  });
  test("a card's id is its kind and sorted refs; cards keep the reply's order and a stale one's refs", () => {
    expect(toLinks(result().cards).map((l) => [l.id, l.refs])).toEqual([["conflict:i1,i2", ["i2", "i1"]], ["related:i3,i4", ["i3", "i4"]]]);
  });
  test("the last run says how many were read, and of how many when some were left out", () => {
    expect(view(data({ result: result() }), UI, BOTS).last).toMatchObject({ items: 5 });
    // items gone since are not taken off the number that was read
    expect(view(data({ result: result({ items: ITEMS.slice(2), cards: [] }) }), UI, BOTS).last).toMatchObject({ items: 5 });
    expect(view(data({ result: result({ over: 30 }) }), UI, BOTS).last).toMatchObject({ read: 5, of: 35 });
  });
  test("a dismissed card is gone and counted; its items stay on the map", () => {
    const v = view(data({ result: result() }), { ...UI, dismissed: new Set(["conflict:i1,i2"]) }, BOTS);
    expect(v.links!.map((l) => l.kind)).toEqual(["related"]);
    expect(v.dismissed).toEqual(["conflict:i1,i2"]);
    expect(v.every!.map((l) => l.kind)).toEqual(["conflict", "related"]); // so that nothing on the map moves
    expect(Object.keys(v.items!)).toHaveLength(5);
    expect(v.gone).toBe(0); // dismissed is not gone
  });
  test("how many suggestions went with their items is Rust's count, and none while a run reads", () => {
    const gone = result({ gone: [{ kind: "stale", refs: ["i5", "i1"] }, { kind: "conflict", refs: ["i3", "i1"] }] });
    expect(view(data({ result: gone }), UI, BOTS).gone).toBe(2);
    // one that was dismissed before its item changed is not counted
    expect(view(data({ result: gone }), { ...UI, dismissed: new Set(["stale:i1,i5"]) }, BOTS).gone).toBe(1);
    expect(view(data({ result: gone }), { ...UI, running: true }, BOTS).gone).toBe(0);
    // a run that suggested nothing has nothing to miss, whatever was edited since
    expect(view(data({ result: result({ items: ITEMS.slice(1), cards: [], gone: [] }) }), UI, BOTS).gone).toBe(0);
  });
  test("filters keep the links with such an item and every item on the map; only bots with a memory are offered", () => {
    const of = (filter: Ui["filter"]) => view(data({ result: result() }), { ...UI, filter }, BOTS);
    expect(of({ bot: "review", scope: "both" }).links!.map((l) => l.kind)).toEqual(["conflict"]);
    expect(Object.keys(of({ bot: "review", scope: "both" }).items!)).toHaveLength(5);
    expect(of({ bot: null, scope: "note" }).links!.map((l) => l.kind)).toEqual(["related"]);
    expect(of({ bot: null, scope: "both" }).bots!.map((b) => b.id)).toEqual(["review"]);
    expect(view(data(), { ...UI, reread: true }, BOTS).reread).toBe(true);
  });
  test("a run shows all that it reads, with no line", () => {
    const v = view(data({ result: result() }), { ...UI, running: true }, BOTS);
    expect(v.links).toEqual([]);
    expect(Object.keys(v.items!)).toHaveLength(5);
  });
  test("an error says its kind in words, never the message of Rust", () => {
    expect(view(data(), { ...UI, error: { at: Date.now(), kind: "links_timeout" } }, BOTS).error!.reason).toBe("The request timed out after 2 minutes.");
    expect(view(data(), { ...UI, error: { at: Date.now(), kind: "codex_something" } }, BOTS).error!.reason).toBe("Something went wrong.");
    for (const kind of ["links_few", "links_busy"]) expect(view(data(), { ...UI, error: { at: Date.now(), kind } }, BOTS).error!.title).toBe("Links didn’t start."); // no engine was asked
    const setup = view(data(), { ...UI, error: { at: Date.now(), kind: "not_signed_in" } }, BOTS).error!;
    expect([setup.title, setup.reason]).toEqual(["Links needs Codex.", "Codex isn’t signed in. Run codex login in Terminal, then click Try again."]);
  });
  test("when", () => {
    const now = new Date(2026, 11, 24, 12, 0).getTime();
    expect(when(new Date(2026, 11, 24, 9, 5).getTime(), now)).toBe("today 9:05");
    expect(when(new Date(2026, 11, 23, 21, 30).getTime(), now)).toBe("Dec 23 21:30");
  });
});
