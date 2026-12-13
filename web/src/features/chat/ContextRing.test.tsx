// S13: the context ring in the text box (docs/design/context-ring/spec.md), with a fake Tauri. Sample numbers only.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { readFileSync } from "node:fs";
import { ChatPane as App } from "../../app/ChatPane.tsx";
import { type Api, COMPACTED, PIECE } from "./chat.ts";
import { T } from "../../copy/strings.ts";
import { CONTEXT, HIGH, contextOf, isHigh, percent, tokens } from "./ContextRing.tsx";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void; turn?: number };

function fakeTauri() {
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const pending: Record<string, Pending[]> = {};
  const handlers: Record<string, ((e: { payload: unknown }) => void)[]> = {};
  let turns = 0;
  const api: Api = {
    invoke: <T,>(cmd: string, args?: Record<string, unknown>) => {
      calls.push([cmd, args]);
      const turn = cmd === "chat_send" ? ++turns : undefined;
      return new Promise<T>((resolve, reject) => (pending[cmd] ??= []).push({ resolve: resolve as (v: unknown) => void, reject, turn }));
    },
    listen: async (event, handler) => {
      (handlers[event] ??= []).push(handler as (e: { payload: unknown }) => void);
      return () => (handlers[event] = (handlers[event] ?? []).filter((h) => h !== handler));
    },
  };
  return {
    api,
    calls,
    resolve: async (cmd: string, value: unknown = null) => {
      const next = pending[cmd]?.shift();
      if (!next) throw new Error(`no pending ${cmd}`);
      if (next.turn !== undefined) value = Array.isArray(value) ? { turn: next.turn, text: value.at(-1), parts: value } : { turn: next.turn, text: value, parts: [value] };
      await act(async () => next.resolve(value));
    },
    emit: async (event: string, payload: unknown) => act(async () => (handlers[event] ?? []).forEach((h) => h({ payload }))),
    get turn() {
      return turns;
    },
  };
}

let root: Root;
let host: HTMLDivElement;
let tauri: ReturnType<typeof fakeTauri>;
let mounted = false;
const $ = <E extends Element = HTMLElement>(sel: string) => host.querySelector<E>(sel);
const box = () => host.querySelector<HTMLTextAreaElement>("footer textarea")!;
const inBox = () => [...$(".box")!.children].map((e) => (e.tagName === "BUTTON" ? e.className : e.className || e.tagName.toLowerCase()));
const ctx = (turn = tauri.turn, used = 108_000, window: number | null = 258_000) => tauri.emit(CONTEXT, { chat: "c", turn, used, window });

async function setText(value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!;
  await act(async () => {
    set.call(box(), value);
    box().dispatchEvent(new Event("input", { bubbles: true }));
  });
}
async function ready() {
  tauri = fakeTauri();
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  mounted = true;
  await act(async () => root.render(<App api={tauri.api} />));
  await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
}
async function working() {
  await ready();
  await setText("q");
  await act(async () => box().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true })));
}

beforeEach(() => vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] }));
afterEach(async () => {
  if (mounted) {
    mounted = false;
    await act(async () => root.unmount());
    host.remove();
  }
  vi.useRealTimers();
});

describe("what the ring says", () => {
  test("the share is whole percent, at least 1 once anything is used, at most 100; high from 80", () => {
    const p = (used: number, window = 258_000) => percent({ used, window });
    expect([p(0), p(1), p(100), p(1290), p(108_000), p(206_400), p(258_000), p(300_000)]).toEqual([0, 1, 1, 1, 42, 80, 100, 100]);
    expect(HIGH).toBe(80);
    // red is the real share (used / window ≥ 0.8), not the rounded number (Tester, #97): 79.8 % reads 80% and is not red
    expect([p(206_399), p(206_400)]).toEqual([80, 80]);
    const high = (used: number, window = 258_000) => isHigh({ used, window });
    expect([high(206_399), high(206_400), high(79_800, 100_000), high(80_000, 100_000), high(79_999, 100_000), high(0), high(100_000, 100_000)]).toEqual([false, true, false, true, false, false, true]);
    expect(p(203_000)).toBe(79);
  });

  test("tokens: whole numbers under 1,000, k for thousands, M with one decimal from 1,000,000", () => {
    expect([0, 7, 812, 999, 1000, 1499, 1500, 12_987, 108_400, 258_000, 475_000, 999_499, 999_500, 1_000_000, 1_234_567, 20_000_000].map(tokens)).toEqual(
      ["0", "7", "812", "999", "1k", "1k", "2k", "13k", "108k", "258k", "475k", "999k", "999k", "1.0M", "1.2M", "20.0M"],
    );
  });

  test("the words: Context {p}% used · {used} of {max} tokens", () => {
    expect(T.context(42, "108k", "258k")).toBe("Context 42% used · 108k of 258k tokens");
  });

  test("an event is used only with a whole count and a window above zero: nothing is guessed", () => {
    expect(contextOf({ chat: "c", turn: 1, used: 12_500, window: 475_000 })).toEqual({ used: 12_500, window: 475_000 });
    expect(contextOf({ used: 0, window: 1 })).toEqual({ used: 0, window: 1 });
    for (const bad of [null, undefined, "x", 5, {}, { used: 1 }, { used: 1, window: null }, { used: 1, window: 0 }, { used: 1, window: -4 }, { used: 1.5, window: 10 }, { used: -1, window: 10 }, { used: "1", window: 10 }, { used: 1, window: "10" }, { used: NaN, window: 10 }, { used: Infinity, window: 10 }, { used: 1, window: Infinity }, { used: 2 ** 60, window: 10 }]) {
      expect(contextOf(bad), JSON.stringify(bad)).toBeNull();
    }
  });
});

describe("the ring in the box", () => {
  test("no data: no ring and no empty slot, in every phase; Stop and Send alone as before", async () => {
    await ready();
    expect($(".ctx")).toBeNull();
    expect(inBox()).toEqual(["sr", "textarea", "btn send"]);
    await setText("q");
    await act(async () => box().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true })));
    expect($(".ctx")).toBeNull();
    expect(inBox().slice(-2)).toEqual(["textarea", "btn stop"]);
    expect($(".spin")).toBeNull(); // the spinner is gone
  });

  test("with data it shows in every phase, before the buttons: Ready, Working, Working with text, Stopping", async () => {
    await working();
    await ctx(); // the numbers of an earlier turn can come first, for example after a restart: the ring is the chat's state
    expect(inBox()).toEqual(["sr", "textarea", "ctx", "btn stop"]);
    await setText("more");
    expect(inBox()).toEqual(["sr", "textarea", "ctx", "btn stop soft", "btn steer-btn"]);
    await setText("");
    await act(async () => $<HTMLButtonElement>("button.stop")!.click());
    expect(inBox()).toEqual(["sr", "textarea", "ctx", "btn stop"]); // Stopping: ring · Stop (disabled)
    expect($<HTMLButtonElement>("button.stop")!.disabled).toBe(true);
    await setText("next");
    expect(inBox()).toEqual(["sr", "textarea", "ctx", "btn stop soft", "btn steer-btn"]);
  });

  test("Ready after a turn: ring · Send, with the numbers of the turn that just ended", async () => {
    await working();
    await ctx(1, 12_500, 475_000); // Rust sends it before chat://done
    await tauri.resolve("chat_send", "Done.");
    expect(inBox()).toEqual(["sr", "textarea", "ctx", "btn send"]);
    const ring = $(".ctx")!;
    expect(ring.getAttribute("aria-label")).toBe("Context 3% used · 13k of 475k tokens");
    expect(ring.getAttribute("title")).toBe(ring.getAttribute("aria-label"));
  });

  test("an image with a name, not focusable, no live region, no animation, red from 80 %", async () => {
    await working();
    await ctx(1, 108_000, 258_000);
    const ring = $<HTMLElement>(".ctx")!;
    expect(ring.tagName).toBe("SPAN");
    expect(ring.getAttribute("role")).toBe("img");
    expect(ring.getAttribute("aria-label")).toBe("Context 42% used · 108k of 258k tokens");
    expect(ring.style.getPropertyValue("--used")).toBe("42");
    // owner 2026-12-06: no number or word in or beside the ring; the numbers live in title and aria-label only
    expect([ring.childNodes.length, ring.textContent]).toEqual([0, ""]);
    expect(ring.closest(".box")!.textContent).not.toMatch(/\d|%|token|context/i);
    expect([ring.hasAttribute("tabindex"), ring.hasAttribute("aria-live"), ring.hasAttribute("data-high"), ring.closest("[role=status],[aria-live]")]).toEqual([false, false, false, null]);
    await ctx(1, 206_400, 258_000);
    expect(ring.hasAttribute("data-high")).toBe(true);
    expect(ring.getAttribute("aria-label")).toBe("Context 80% used · 206k of 258k tokens");
    await ctx(1, 258_000, 258_000);
    expect([ring.style.getPropertyValue("--used"), ring.hasAttribute("data-high")]).toEqual(["100", true]);
    await ctx(1, 1, 258_000);
    expect(ring.style.getPropertyValue("--used")).toBe("1"); // 0.0004 % still shows 1
    expect(ring.hasAttribute("data-high")).toBe(false);
    // the real share decides red, the rounded number only reads: 79.8 % says 80% and is not red (Tester, #97)
    await ctx(1, 79_800, 100_000);
    expect(ring.getAttribute("aria-label")).toBe("Context 80% used · 80k of 100k tokens");
    expect(ring.hasAttribute("data-high")).toBe(false);
    await ctx(1, 80_000, 100_000);
    expect(ring.hasAttribute("data-high")).toBe(true);
  });

  test("a report of an older turn that comes late never replaces a newer one's", async () => {
    await working();
    await ctx(2, 55_000, 100_000);
    await ctx(1, 81_000, 100_000); // turn 1's report, late
    expect([$(".ctx")!.getAttribute("aria-label"), $(".ctx")!.hasAttribute("data-high")]).toEqual(["Context 55% used · 55k of 100k tokens", false]);
    await ctx(2, 56_000, 100_000); // the same turn may say it again
    expect($(".ctx")!.getAttribute("aria-label")).toBe("Context 56% used · 56k of 100k tokens");
    // no turn number, or one that is not a count: not from a turn, not shown
    for (const turn of [undefined, null, "3", 1.5, -1, NaN]) {
      await tauri.emit(CONTEXT, { chat: "c", turn, used: 1, window: 2 });
      expect($(".ctx")!.getAttribute("aria-label")).toBe("Context 56% used · 56k of 100k tokens");
    }
  });

  test("the ring comes the moment Codex reports, while the turn still runs", async () => {
    await working();
    expect($(".ctx")).toBeNull();
    await ctx(1, 12_500, 475_000); // no chat_send answer yet: the box is still Working
    expect(inBox()).toEqual(["sr", "textarea", "ctx", "btn stop"]);
  });

  test("a chat let go in Codex loses its ring, and reports of its turns so far no longer bring it back (chat_release)", async () => {
    tauri = fakeTauri();
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    mounted = true;
    const render = (released: boolean) => act(async () => root.render(<App api={tauri.api} released={released} />));
    await render(false);
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
    await setText("q");
    await act(async () => box().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true })));
    await ctx(1, 81_000, 100_000);
    await tauri.resolve("chat_send", "Done.");
    expect($(".ctx")).not.toBeNull();
    await render(true); // chat_release
    expect($(".ctx")).toBeNull();
    await ctx(1, 81_000, 100_000); // a late report of the turn that was
    expect($(".ctx")).toBeNull();
    await render(false); // opened again: no ring until a new turn says something
    expect($(".ctx")).toBeNull();
    await setText("again");
    await act(async () => box().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true })));
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 1 }).catch(() => {});
    await ctx(2, 55_000, 100_000);
    expect($(".ctx")!.getAttribute("aria-label")).toBe("Context 55% used · 55k of 100k tokens");
  });

  test("a chat let go twice with no turn between still takes the next turn's report (Tester, #97 round 2)", async () => {
    tauri = fakeTauri();
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    mounted = true;
    const render = (released: boolean) => act(async () => root.render(<App api={tauri.api} released={released} />));
    await render(false);
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
    for (const text of ["one", "two"]) {
      await setText(text);
      await act(async () => box().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true })));
      await tauri.resolve("chat_send", "Done.");
    }
    await ctx(2, 81_000, 100_000);
    expect($(".ctx")).not.toBeNull();
    for (let i = 0; i < 3; i++) {
      await render(true); // chat_release, again and again
      await render(false);
      expect($(".ctx")).toBeNull();
    }
    await setText("three");
    await act(async () => box().dispatchEvent(new KeyboardEvent("keydown", { key: "Enter", bubbles: true, cancelable: true })));
    await ctx(3, 55_000, 100_000); // turn 3 reports while it runs
    expect($(".ctx")!.getAttribute("aria-label")).toBe("Context 55% used · 55k of 100k tokens");
    await ctx(2, 81_000, 100_000); // a late one of turn 2 is still dropped
    expect($(".ctx")!.getAttribute("aria-label")).toBe("Context 55% used · 55k of 100k tokens");
  });

  test("a later event without a window, or with bad numbers, takes the ring away: nothing is shown that is not known", async () => {
    await working();
    await ctx(1, 5000, 100_000);
    expect($(".ctx")).not.toBeNull();
    await ctx(1, 5000, null);
    expect($(".ctx")).toBeNull();
    await ctx(2, 6000, 100_000);
    expect($(".ctx")).not.toBeNull();
    await tauri.emit(CONTEXT, { chat: "c", turn: 2, used: "6000", window: 100_000 });
    expect($(".ctx")).toBeNull();
  });
});

describe("the style", () => {
  test("a 28 px slot, a 24 px ring with a 3 px line, filled clockwise from 12, no disc, no animation, tokens only", () => {
    const css = readFileSync("web/src/styles/app.css", "utf8");
    const tokensCss = readFileSync("web/src/styles/tokens.css", "utf8");
    const rule = (sel: string) => css.match(new RegExp(`\\n${sel.replaceAll(".", "\\.").replaceAll("[", "\\[").replaceAll("]", "\\]")} \\{([^}]*)\\}`))?.[1] ?? "";
    expect(rule(".ctx")).toMatch(/width: var\(--round\); height: var\(--round\);.*flex: none;.*display: inline-grid; place-items: center;/);
    expect(rule(".ctx")).toMatch(/--ctx-fill: var\(--accent\)/);
    expect(rule(".ctx::before")).toMatch(/content: "";/); // generated content is empty: no text drawn by the style either
    expect(rule(".ctx::before")).toMatch(/width: var\(--ctx-size\); height: var\(--ctx-size\); border-radius: var\(--r-round\);/);
    expect(rule(".ctx::before")).toMatch(/conic-gradient\(var\(--ctx-fill\) calc\(var\(--used, 0\) \* 1%\), var\(--soft\) 0\)/);
    expect(rule('.ctx[data-high]')).toMatch(/--ctx-fill: var\(--err\)/);
    expect(tokensCss).toMatch(/--ctx-size: 24px;/);
    expect(tokensCss).toMatch(/--round: 28px;/);
    expect(tokensCss).toMatch(/--ctx-line: 3px;/);
    expect(css).toMatch(/textarea \{[^}]*padding: 4px var\(--s1\) 4px var\(--s2\);/); // the box is 4 + 28 + 4 = 36
    // no disc behind it, no motion, and the old spinner is gone (the steps' small `.spin-s` stays)
    expect(rule(".ctx") + rule(".ctx::before")).not.toMatch(/animation|transition|background: var\(--soft\);/);
    expect(css).not.toMatch(/\.spin(?![-\w])/);
    // the steps' small spinner still turns: it needs `@keyframes spin` (Tester, #97)
    expect(css).toMatch(/\.spin-s \{[^}]*animation: spin 1s linear infinite;/);
    expect(css).toMatch(/@keyframes spin \{ to \{ transform: rotate\(1turn\); \} \}/);
  });
});

// S19: Codex compacted the chat's context: a divider where it happened, and no ring until the new count comes
describe("compaction", () => {
  const compacted = (turn = tauri.turn) => tauri.emit(COMPACTED, { chat: "c", turn });
  const piece = (turn: number, item: string, text: string) => tauri.emit(PIECE, { turn, item, text });
  const divider = () => [...host.querySelectorAll(".compacted")].map((e) => e.textContent);
  const order = () => [...$(".codex")!.children].map((e) => (e.classList.contains("compacted") ? "—" : (e.textContent ?? "")));

  test("in a running turn it sits between the messages, clears the ring, and stays after the turn ends", async () => {
    await working();
    await ctx(1, 100_000, 258_000);
    await piece(1, "m1", "before");
    await compacted();
    await piece(1, "m2", "after");
    expect($(".ctx")).toBeNull(); // the old 39 % is gone and nothing is guessed in its place
    expect(divider()).toEqual([T.compacted]);
    await ctx(1, 20_000, 258_000);
    expect($(".ctx")!.getAttribute("aria-label")).toBe("Context 8% used · 20k of 258k tokens");
    await tauri.resolve("chat_send", ["before", "after"]);
    expect(divider()).toEqual([T.compacted]);
    expect(order().join("|")).toMatch(/before.*\|—\|.*after/);
  });

  test("after a turn it ended: a line under that turn, no ring, and the new count brings the ring back", async () => {
    await working();
    await ctx(1, 100_000, 258_000);
    await piece(1, "m1", "answer");
    await tauri.resolve("chat_send", ["answer"]);
    expect($(".ctx")).not.toBeNull();
    await compacted(1);
    expect(divider()).toEqual([T.compacted]);
    expect($(".ctx")).toBeNull();
    await ctx(1, 9_000, 258_000);
    expect($(".ctx")).not.toBeNull();
  });

  test("a chat opened from the saved list: a compaction of its last turn (Rust counts from 0) shows under the last message", async () => {
    tauri = fakeTauri();
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    mounted = true;
    await act(async () => root.render(<App api={tauri.api} />));
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [{ items: [{ kind: "user", text: "hi" }, { kind: "answer", text: "old" }] }], lastTurn: 1 });
    await tauri.emit(COMPACTED, { chat: "c", turn: 1 });
    expect(divider()).toEqual([T.compacted]);
  });

  test("a compaction event of a turn older than the ring's state, or without a turn number, shows nothing", async () => {
    await working();
    await ctx(1);
    await tauri.emit(COMPACTED, { chat: "c" });
    await tauri.emit(COMPACTED, { chat: "c", turn: "1" });
    expect(divider()).toEqual([]);
    expect($(".ctx")).not.toBeNull();
  });
});
