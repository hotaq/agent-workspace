// S18 L3: the page's foldTitle says what Rust's `fold` says. The cases are in src-tauri/tests/fold-cases.json, which
// `vault::tests::fold_gives_the_answers_the_page_expects` runs on the Rust side.
import { readFileSync } from "node:fs";
import { expect, test } from "vitest";
import { foldTitle } from "./NoteMarkdown.tsx";

const cases: [string, string][] = JSON.parse(readFileSync("src-tauri/tests/fold-cases.json", "utf8"));

test("foldTitle gives the answer Rust's fold gives, for every shared case", () => {
  expect(cases.length).toBeGreaterThan(30);
  for (const [input, want] of cases) expect(foldTitle(input), JSON.stringify(input)).toBe(want);
});

const ch = (...codes: number[]) => String.fromCharCode(...codes);

test("two titles that look the same fold the same", () => {
  expect(foldTitle(`Plan${ch(0xa0)}B`)).toBe(foldTitle("plan b")); // a non-breaking space
  expect(foldTitle(`Plan${ch(0x200b)}B`)).toBe(foldTitle("PLANB")); // a zero width space
  expect(foldTitle(`Cafe${ch(0x301)}`)).toBe(foldTitle(`Caf${ch(0xe9)}`)); // NFD and NFC
});
