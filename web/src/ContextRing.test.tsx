// S13: the context ring in the text box (docs/design/context-ring/spec.md), with a fake Tauri. Sample numbers only.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { readFileSync } from "node:fs";
import { ChatPane as App } from "./App.tsx";
import { type Api } from "./chat.ts";
import { T } from "./copy.ts";
import { CONTEXT, HIGH, contextOf, percent, tokens } from "./ContextRing.tsx";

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
      if (next.turn !== undefined) value = { turn: next.turn, text: value, parts: [value] };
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
    expect([p(206_399), p(206_400)].map((x) => x >= HIGH)).toEqual([true, true]); // 79.99 % rounds to 80: red from the whole 80
    expect(p(203_000)).toBe(79);
  });

  test("tokens: whole numbers under 1,000, k for thousands, M with one decimal from 1,000,000", () => {
    expect([0, 7, 812, 999, 1000, 1499, 1500, 12_987, 108_400, 258_000, 475_000, 999_499, 999_500, 1_000_000, 1_234_567, 20_000_000].map(tokens)).toEqual(
      ["0", "7", "812", "999", "1k", "1k", "2k", "13k", "108k", "258k", "475k", "999k", "1.0M", "1.0M", "1.2M", "20.0M"],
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
    const css = readFileSync("web/src/app.css", "utf8");
    const tokensCss = readFileSync("web/src/tokens.css", "utf8");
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
    expect(css).not.toMatch(/\.spin(?![-\w])|@keyframes spin\b/);
    expect(css).toMatch(/\.spin-s \{/);
  });
});
