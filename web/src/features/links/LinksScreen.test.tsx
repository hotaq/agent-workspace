// S34: the page and its three commands: a run that goes on while the page is closed, cancel, failure, Open note.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, test, vi } from "vitest";
import { click } from "../../lib/test/chat-harness.tsx";
import type { Api } from "../chat/chat.ts";
import { LinksScreen, type LinksShelf } from "./LinksScreen.tsx";
import type { LinksData, RunItem } from "./model.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const ITEMS: RunItem[] = [
  { ref: "i1", kind: "memory", scope: "all", note: { id: "a", text: "Use metric units." } },
  { ref: "i2", kind: "memory", scope: "all", note: { id: "b", text: "Use imperial units." } },
  { ref: "i3", kind: "note", id: "n-1", folder: "Study", title: "Units", text: "Metric.", chars: 7, rev: "r" },
  { ref: "i4", kind: "note", id: "n-2", folder: "Study", title: "Plan", text: "Read.", chars: 5, rev: "r" },
];
const BEFORE: LinksData = { engine: "codex", items: ITEMS, over: 0, otherEngine: 0, result: null };
const AFTER: LinksData = { ...BEFORE, result: { at: Date.now(), gone: [], read: 4, items: ITEMS, over: 0, otherEngine: 0, cards: [{ kind: "conflict", refs: ["i1", "i3"], why: "They disagree.", draft: null }] } };

let root: Root;
let host: HTMLDivElement;
let shelf: LinksShelf;
let asked: { cmd: string; yes: (v: unknown) => void; no: (e: unknown) => void }[];
const api = { invoke: (cmd: string) => new Promise((yes, no) => asked.push({ cmd, yes, no })) } as unknown as Api;
const answer = (cmd: string, value: unknown, fail = false) => act(async () => {
  const at = asked.findIndex((a) => a.cmd === cmd);
  const [a] = asked.splice(at, 1);
  (fail ? a.no : a.yes)(value);
});
const onOpenNote = vi.fn();
const onClose = vi.fn();
const open = () => act(async () => root.render(<LinksScreen api={api} shelf={shelf} bots={[]} onOpenNote={onOpenNote} behind={false} narrow={false} onClose={onClose} />));
const $ = (sel: string) => host.querySelector<HTMLElement>(sel);
beforeEach(() => {
  asked = [];
  shelf = { data: null, running: false, asked: 0, dismissed: new Set() };
  host = document.createElement("div"); document.body.append(host); root = createRoot(host);
});
afterEach(async () => { await act(async () => root.unmount()); host.remove(); onOpenNote.mockClear(); onClose.mockClear(); });

test("a run goes on while the page is closed, and its cards are there on the way back", async () => {
  await open();
  await answer("links_view", BEFORE);
  await click($(".lk-run .lk-find"));
  expect(asked.map((a) => a.cmd)).toEqual(["links_run"]);
  await act(async () => root.render(<div />));
  await answer("links_run", AFTER);
  await open();
  await click($(".lk-chip"));
  expect($(".lk-slip")!.textContent).toContain("They disagree.");
  // an old view answering after a newer run never takes the result away
  await answer("links_view", AFTER);
  await click($(".lk-slip .lk-foot button"));
  expect($(".lk-chip")).toBeNull();
  expect($(".lk-msg h3")!.textContent).toBe("No suggestions left");
  await click($(".lk-done button"));
  expect($(".lk-chip")).not.toBeNull();
});
test("a read that fails over a map says so, and Try again reads again", async () => {
  await open();
  await answer("links_view", AFTER);
  await act(async () => root.render(<div />));
  await open();
  await answer("links_view", { kind: "memory_unavailable", message: "x" }, true);
  expect($("[role=alert]")!.textContent).toContain("Couldn’t read your memories and notes again.");
  expect($(".lk-chip")).not.toBeNull();
  await click($("[role=alert] button"));
  await answer("links_view", AFTER);
  expect($("[role=alert]")).toBeNull();
});
test("cancel is no error; a failure says why and Try again runs once more", async () => {
  await open();
  await answer("links_view", BEFORE);
  await click($(".lk-run .lk-find"));
  await click($(".lk-run .quiet:not(.lk-find)"));
  await answer("links_cancel", null);
  await answer("links_run", { kind: "links_cancelled", message: "cancelled" }, true);
  expect($("[role=alert]")).toBeNull();
  await click($(".lk-run .lk-find"));
  await answer("links_run", { kind: "links_timeout", message: "secret words of a log" }, true);
  expect($("[role=alert]")!.textContent).toContain("The request timed out after 2 minutes.");
  expect(host.textContent).not.toContain("secret words");
  await click($("[role=alert] button"));
  expect(asked.map((a) => a.cmd).filter((c) => c !== "links_view")).toEqual(["links_run"]); // the views are the reads after each run
});
test("a run that fails reads again, so the count beside Find links is of now", async () => {
  await open();
  await answer("links_view", BEFORE);
  await click($(".lk-run .lk-find"));
  await answer("links_run", { kind: "links_few", message: "x" }, true);
  await answer("links_view", { ...BEFORE, items: ITEMS.slice(0, 3) });
  expect($(".lk-meta")!.textContent).toBe("Needs at least 4 itemsYou have 2 memories and 1 note.");
});
test("when nothing can be read the page says so and reads again on Try again", async () => {
  await open();
  await answer("links_view", { kind: "memory_unavailable", message: "x" }, true);
  expect($("[role=alert]")!.textContent).toContain("Couldn’t read your memories and notes.");
  await click($("[role=alert] button"));
  await answer("links_view", AFTER);
  await click($(".lk-chip"));
  await click($(".lk-slip .lk-item .act"));
  expect(onOpenNote).toHaveBeenCalledWith("n-1");
});
test("a read that works ends the read's error, and a run's failure stays", async () => {
  await open();
  await answer("links_view", { kind: "memory_unavailable", message: "x" }, true);
  await act(async () => root.render(<div />));
  await open();
  await answer("links_view", BEFORE);
  expect($("[role=alert]")).toBeNull();
  await click($(".lk-run .lk-find"));
  await answer("links_run", { kind: "links_stopped", message: "x" }, true);
  await act(async () => root.render(<div />));
  await open();
  await answer("links_view", BEFORE);
  expect($("[role=alert]")!.textContent).toContain("Codex stopped before it answered.");
});
test("after a run that failed or could not start, the focus is kept or Escape still leaves the page", async () => {
  await open();
  await answer("links_view", BEFORE);
  const escape = () => act(async () => { document.activeElement!.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })); });
  // as with the keyboard: the focus is on the button that goes away
  await act(async () => $(".lk-run .lk-find")!.focus());
  await click($(".lk-run .lk-find"));
  await answer("links_run", { kind: "links_failed", message: "x" }, true);
  expect(document.activeElement).toBe($(".lk-msg button"));
  await escape();
  expect(onClose).toHaveBeenCalledTimes(1);
  await act(async () => (document.activeElement as HTMLElement).blur());
  await escape();
  expect(onClose).toHaveBeenCalledTimes(2);
  // under 4 items: Find links is off and takes no focus
  await answer("links_view", { ...BEFORE, items: ITEMS.slice(0, 2) });
  await escape();
  expect(onClose).toHaveBeenCalledTimes(3);
});
