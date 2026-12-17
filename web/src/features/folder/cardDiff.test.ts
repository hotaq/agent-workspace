// S21 (mock A): the one diff of a Claude card, its counts and its fold. No Claude, no Tauri.
import { describe, expect, test } from "vitest";
import { FOLD, GAP, cardDiff, hiddenLines, shownRows, splitLines } from "./cardDiff.ts";

const side = (text: string, over: Partial<{ lines: number; cutLines: number; cutBytes: number }> = {}) => ({ text, lines: splitLines(text).length, cutLines: 0, cutBytes: 0, ...over });
const rows = (old: string | undefined, text: string) => cardDiff(old === undefined ? undefined : side(old), side(text)).lines.map((l) => `${l.cls}:${l.text}`);

describe("cardDiff", () => {
  test("an Edit that only adds or removes the last newline still shows a +1 or −1 (never an empty change)", () => {
    expect(cardDiff(side("a"), side("a\n"))).toEqual({ lines: [{ cls: "c", text: "  a" }, { cls: "a", text: "+ " }], add: 1, del: 0 });
    expect(cardDiff(side("a\n"), side("a"))).toEqual({ lines: [{ cls: "c", text: "  a" }, { cls: "d", text: "- " }], add: 0, del: 1 });
    expect(cardDiff(side("a\n"), side("a\n")).add).toBe(0);
  });
  test("a Write: every line is added; a trailing newline ends the last line, an empty text has no lines", () => {
    expect(cardDiff(undefined, side("one\ntwo\n"))).toEqual({ lines: [{ cls: "a", text: "+ one" }, { cls: "a", text: "+ two" }], add: 2, del: 0 });
    expect(cardDiff(undefined, side("")).lines).toEqual([]);
    expect(cardDiff(undefined, side("\n"))).toMatchObject({ lines: [{ cls: "a", text: "+ " }], add: 1 });
  });
  test("an Edit that adds a line: the line before it is context (dim), the counts are +1 −0", () => {
    expect(cardDiff(side("- Be kind to the sample."), side("- Be kind to the sample.\ntouched"))).toEqual({
      lines: [{ cls: "c", text: "  - Be kind to the sample." }, { cls: "a", text: "+ touched" }],
      add: 1,
      del: 0,
    });
  });
  test("a changed line: out before in; one line of context on each side, the rest is one ⋯ row", () => {
    expect(rows("a\nb\nc\nd\ne\nf\ng", "a\nb\nc\nX\ne\nf\ng")).toEqual([`gap:${GAP}`, "c:  c", "d:- d", "a:+ X", "c:  e", `gap:${GAP}`]);
    // nothing is left out at the start or the end when the change is there
    expect(rows("a\nb", "A\nb")).toEqual(["d:- a", "a:+ A", "c:  b"]);
    expect(rows("a\nb", "a\nB")).toEqual(["c:  a", "d:- b", "a:+ B"]);
  });
  test("two changes far apart are two hunks with a ⋯ row between; close ones share their context", () => {
    expect(rows("a\nb\nc\nd\ne\nf\ng", "A\nb\nc\nd\ne\nf\nG")).toEqual(["d:- a", "a:+ A", "c:  b", `gap:${GAP}`, "c:  f", "d:- g", "a:+ G"]);
    expect(rows("a\nb\nc", "A\nb\nC")).toEqual(["d:- a", "a:+ A", "c:  b", "d:- c", "a:+ C"]);
  });
  test("lines taken out, lines moved: every changed line shows, none is hidden", () => {
    expect(cardDiff(side("a\nb\nc"), side("a\nc"))).toMatchObject({ lines: [{ cls: "c", text: "  a" }, { cls: "d", text: "- b" }, { cls: "c", text: "  c" }], add: 0, del: 1 });
    expect(cardDiff(side("x"), side(""))).toEqual({ lines: [{ cls: "d", text: "- x" }], add: 0, del: 1 });
    const moved = cardDiff(side("a\nb\nc\nd"), side("d\nb\nc\na"));
    expect([moved.add, moved.del]).toEqual([2, 2]);
  });
  test("the same two texts: no change, no counts, one ⋯ row", () => {
    expect(cardDiff(side("a\nb"), side("a\nb"))).toEqual({ lines: [{ cls: "gap", text: GAP }], add: 0, del: 0 });
  });
  test("what the line counts say always matches the texts: added − taken out = new lines − old lines (random texts)", () => {
    let seed = 7;
    const rnd = (n: number) => ((seed = (seed * 1103515245 + 12345) & 0x7fffffff), seed % n);
    const text = () => Array.from({ length: rnd(12) }, () => "abc"[rnd(3)]).join("\n");
    for (let i = 0; i < 300; i++) {
      const [a, b] = [text(), text()];
      const d = cardDiff(side(a), side(b));
      expect(d.add - d.del).toBe(splitLines(b).length - splitLines(a).length);
      const ln = (cls: string) => d.lines.filter((l) => l.cls === cls).map((l) => l.text.slice(2));
      expect(ln("a")).toHaveLength(d.add);
      expect(ln("d")).toHaveLength(d.del);
      // no gap row: the old text is its context and out lines, the new text is its context and in lines, in order
      if (!d.lines.some((l) => l.cls === "gap")) {
        expect(d.lines.filter((l) => l.cls !== "a").map((l) => l.text.slice(2))).toEqual(splitLines(a));
        expect(d.lines.filter((l) => l.cls !== "d").map((l) => l.text.slice(2))).toEqual(splitLines(b));
      }
    }
  });
  test("a cut on either text: the lines shown are not lined up (a cut falls at different places); all old out, all new in, counts are the whole lengths", () => {
    const old = side("a\nb\nc", { lines: 40, cutLines: 37, cutBytes: 900 });
    expect(cardDiff(old, side("a\nb\nc\nd"))).toEqual({
      lines: [{ cls: "d", text: "- a" }, { cls: "d", text: "- b" }, { cls: "d", text: "- c" }, { cls: "a", text: "+ a" }, { cls: "a", text: "+ b" }, { cls: "a", text: "+ c" }, { cls: "a", text: "+ d" }],
      add: 4,
      del: 40,
    });
    expect(cardDiff(side("x"), side("y", { lines: 900, cutLines: 899, cutBytes: 1 }))).toMatchObject({ add: 900, del: 1 });
    // a Write cut: the lines shown, the whole length counted
    expect(cardDiff(undefined, side("a\nb", { lines: 1400, cutLines: 1398 }))).toMatchObject({ add: 1400, del: 0 });
    // a cut of bytes only (no whole line left out) is a cut too
    expect(cardDiff(side("a\nb", { cutBytes: 5 }), side("a\nB")).lines.filter((l) => l.cls === "c")).toEqual([]);
  });
  test("a change too big to compare is still shown whole: every old line out, every new line in", () => {
    const big = (p: string) => Array.from({ length: 600 }, (_, i) => `${p}${i}`).join("\n");
    const d = cardDiff(side(big("o")), side(big("n")));
    expect([d.add, d.del, d.lines.length]).toEqual([600, 600, 1200]);
    expect(d.lines[0]).toEqual({ cls: "d", text: "- o0" });
    expect(d.lines[600]).toEqual({ cls: "a", text: "+ n0" });
  });
});

describe("the fold", () => {
  const n = (k: number) => Array.from({ length: k }, (_, i) => ({ cls: "a" as const, text: `+ ${i}` }));
  test("up to 8 rows show whole; from 9 the card shows 6 and hides at least 3", () => {
    expect([0, 1, 8].map((k) => shownRows(k))).toEqual([0, 1, 8]);
    expect([9, 10, 40].map((k) => shownRows(k))).toEqual([FOLD, FOLD, FOLD]);
    expect([8, 9, 10, 40].map((k) => hiddenLines(n(k)))).toEqual([0, 3, 4, 34]);
  });
  test("a ⋯ row is not a line: it is not counted in what the fold hides", () => {
    const lines = [...n(6), { cls: "gap" as const, text: GAP }, ...n(3)];
    expect(lines.length - shownRows(lines.length)).toBe(4); // four rows are folded, three of them are lines
    expect(hiddenLines(lines)).toBe(3);
  });
});
