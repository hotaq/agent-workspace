// S9 logic, no screen: the match rule, the lines under the rows, the status, and the field's keys
import { describe, expect, test } from "vitest";
import type { ChatRow } from "../chat/chat.ts";
import { FAILED_NOTE, LOADING_NOTE, fieldKey, foundStatus, matches, noMatchNote, searchKey, searchView, shownTitle, wantsPage } from "./search.ts";
import { T } from "../../copy/strings.ts";

const r = (chat: string, title: string): ChatRow => ({ chat, title, createdAt: 0, updatedAt: 0 });
const rows = [r("a", "Apple pie"), r("b", "แกงเขียวหวาน"), r("c", "แกงส้ม"), r("d", ""), r("e", "APPLE 2 🍎")];
const titles = (q: string, paging: "more" | "all" | "failed" = "all") => searchView(rows, q, paging).rows.map((x) => x.chat);

describe("the match rule (story: trim, case-insensitive substring of the title shown)", () => {
  test("case-insensitive, trimmed, a substring anywhere", () => {
    expect(titles("apple")).toEqual(["a", "e"]);
    expect(titles("  APPLE  ")).toEqual(["a", "e"]);
    expect(titles("pie")).toEqual(["a"]);
    expect(titles("🍎")).toEqual(["e"]);
  });
  test("Thai as typed: no tone-mark or vowel folding", () => {
    expect(titles("แกง")).toEqual(["b", "c"]);
    expect(titles("แกงเขียว")).toEqual(["b"]);
    expect(titles("แกงเขยว")).toEqual([]); // a missing vowel is not folded away
  });
  test("an empty title is matched as shown (Untitled chat)", () => {
    expect(shownTitle(rows[3])).toBe(T.list.untitled);
    expect(titles(T.list.untitled)).toEqual(["d"]);
  });
  test("only spaces is no search: every row, no line, no status", () => {
    expect(searchView(rows, "   ", "more")).toEqual({ on: false, rows, note: null, status: "" });
    expect(searchKey("  Ab ")).toBe("ab");
    expect(matches("x", "")).toBe(true);
  });
  test("% and _ are plain characters", () => {
    expect(searchView([r("p", "50% off"), r("q", "a_b")], "%", "all").rows.map((x) => x.chat)).toEqual(["p"]);
    expect(searchView([r("p", "50% off"), r("q", "a_b")], "_", "all").rows.map((x) => x.chat)).toEqual(["q"]);
  });
});

describe("the lines and the status", () => {
  test("pages still coming: never No chats match; Searching older chats only while nothing matched; no status yet", () => {
    expect(searchView(rows, "zz", "more")).toMatchObject({ note: "loading", status: "" });
    expect(searchView(rows, "apple", "more")).toMatchObject({ note: null, status: "" });
  });
  test("every page loaded: the count, or No chats match with the text as typed (trimmed)", () => {
    expect(searchView(rows, "apple", "all")).toMatchObject({ note: null, status: foundStatus(2) });
    expect(searchView(rows, " zz ", "all")).toMatchObject({ note: "no_match", status: noMatchNote("zz") });
    expect(noMatchNote(" zz ")).toBe(T.search.noMatch("zz")); // the text as typed, trimmed
    expect(foundStatus(2)).toBe(T.search.found(2));
  });
  test("loading failed: the fail line under what matched, also when nothing did; no status", () => {
    expect(searchView(rows, "apple", "failed")).toMatchObject({ note: "failed", status: "" });
    expect(searchView(rows, "zz", "failed")).toMatchObject({ note: "failed", rows: [] });
    expect([LOADING_NOTE, FAILED_NOTE]).toEqual([T.search.loading, T.search.failed]);
  });
  test("a page is asked for only while searching, with pages left, none on its way, not failed", () => {
    expect(wantsPage("a", "c2", "more", false)).toBe(true);
    expect(wantsPage("  ", "c2", "more", false)).toBe(false);
    expect(wantsPage("a", null, "all", false)).toBe(false);
    expect(wantsPage("a", "c2", "more", true)).toBe(false);
    expect(wantsPage("a", "c2", "failed", false)).toBe(false);
  });
});

describe("the field's keys", () => {
  const k = (key: string, more: Partial<{ metaKey: boolean; ctrlKey: boolean; altKey: boolean; shiftKey: boolean; isComposing: boolean }> = {}) => ({ key, metaKey: false, ctrlKey: false, altKey: false, shiftKey: false, ...more });
  test("Esc clears text, then leaves; Enter opens the first; ↓ to the first; ⌘F selects", () => {
    expect(fieldKey(k("Escape"), "ab")).toBe("clear");
    expect(fieldKey(k("Escape"), " ")).toBe("clear");
    expect(fieldKey(k("Escape"), "")).toBe("leave");
    expect(fieldKey(k("Enter"), "ab")).toBe("open_first");
    expect(fieldKey(k("ArrowDown"), "")).toBe("to_first");
    expect(fieldKey(k("f", { metaKey: true }), "")).toBe("select");
    expect(fieldKey(k("F", { ctrlKey: true }), "")).toBe("select");
  });
  test("typing, modified keys and an input method still composing are the field's own", () => {
    expect(fieldKey(k("a"), "")).toBeNull();
    expect(fieldKey(k("Enter", { isComposing: true }), "ab")).toBeNull();
    expect(fieldKey(k("Escape", { isComposing: true }), "ab")).toBeNull();
    expect(fieldKey(k("Enter", { shiftKey: true }), "ab")).toBeNull();
    expect(fieldKey(k("ArrowDown", { altKey: true }), "")).toBeNull();
    expect(fieldKey(k("a", { metaKey: true }), "")).toBeNull();
    expect(fieldKey(k("f", { metaKey: true, shiftKey: true }), "")).toBeNull();
  });
});
