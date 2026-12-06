// S9: the screen's words are English and live in copy.ts only (owner; table: Shared/Transfers/s9-system/copy-en.md).
import { readFileSync } from "node:fs";
import { describe, expect, test } from "vitest";
import { T } from "./strings.ts";

const read = (f: string) => readFileSync(new URL(f, import.meta.url), "utf8");
const THAI = /[฀-๿]/;

/** Every string in T, with its path; functions are called with a sample value of the type they take */
function strings(v: unknown, path = "T"): [string, string][] {
  if (typeof v === "string") return [[path, v]];
  if (typeof v === "function") {
    const f = v as (x: never) => string;
    return [[`${path}()`, [1500, "x"].map((x) => { try { return f(x as never); } catch { return ""; } }).join(" ")]];
  }
  if (Array.isArray(v)) return v.flatMap((x, i) => strings(x, `${path}[${i}]`));
  if (v && typeof v === "object") return Object.entries(v).flatMap(([k, x]) => strings(x, `${path}.${k}`));
  return [];
}

describe("English copy (S9)", () => {
  test("no Thai left in any word of the screen", () => {
    const all = strings(T);
    expect(all.length).toBeGreaterThan(100);
    expect(all.filter(([, s]) => THAI.test(s))).toEqual([]);
  });

  test("the page says it is English", () => {
    expect(read("../../index.html")).toMatch(/<html lang="en">/);
  });

  test("the found count has a plural rule; no match quotes the text as typed, trimmed", () => {
    expect([0, 1, 2, 21].map(T.search.found)).toEqual(["0 chats found", "1 chat found", "2 chats found", "21 chats found"]);
    expect(T.search.noMatch("  แกง  ")).toBe("No chats match “แกง”"); // chat text stays as typed
  });

  test("waiting lines count seconds, then minutes and seconds", () => {
    expect([0, 999, 5_000, 59_999, 60_000, 65_000, 3_600_000].map(T.waiting)).toEqual([
      "Waiting for reply · 0s", "Waiting for reply · 0s", "Waiting for reply · 5s", "Waiting for reply · 59s",
      "Waiting for reply · 1m 0s", "Waiting for reply · 1m 5s", "Waiting for reply · 60m 0s",
    ]);
    expect(T.hint.stoppingLong(7_000)).toBe("Still waiting for Codex to stop · 7s · Your message is kept");
  });

  test("group headings and the reply actions' words", () => {
    expect(T.list.group).toEqual({ today: "Today", yesterday: "Yesterday", earlier: "Earlier" });
    expect(T.reply).toEqual({ group: "Reply actions", more: "More", menu: "Reply options", copyText: "Copy text", copyMarkdown: "Copy as Markdown" }); // ⋯ only (owner)
    expect([T.codeCopy, T.copy.done, T.copy.failed]).toEqual(["Copy code", "Copied", "Couldn’t copy"]);
  });

  test("no screen word is typed in the components: they read copy.ts", () => {
    for (const f of ["../app/ChatPane.tsx", "../app/Chats.tsx", "../ui/Copy.tsx", "../ui/markdown.tsx", "../features/chats/search.ts", "../features/chat/chat.ts"]) {
      const code = read(f).replace(/\/\/.*$|\/\*[\s\S]*?\*\//gm, ""); // comments may name a word
      expect(THAI.test(code), f).toBe(false);
    }
  });
});
