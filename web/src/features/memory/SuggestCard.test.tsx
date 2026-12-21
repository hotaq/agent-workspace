// S11 PR 3: the suggestion card in the chat (docs/design/S11-memory/spec.md, "Suggestion card"), with a fake Tauri.
// Sample notes only; never the owner's chats.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { readFileSync } from "node:fs";
import { ChatPane as App } from "../../app/ChatPane.tsx";
import { type Api } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { ACTIVITY } from "../folder/folder.ts";
import { SUGGESTION, type Suggestion, chars, problemOf } from "./SuggestCard.tsx";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void; turn?: number; args?: Record<string, unknown> };

function fakeTauri() {
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const pending: Record<string, Pending[]> = {};
  const handlers: Record<string, ((e: { payload: unknown }) => void)[]> = {};
  let turns = 0;
  const api: Api = {
    invoke: <T,>(cmd: string, args?: Record<string, unknown>) => {
      calls.push([cmd, args]);
      const turn = cmd === "chat_send" ? ++turns : undefined;
      return new Promise<T>((resolve, reject) => (pending[cmd] ??= []).push({ resolve: resolve as (v: unknown) => void, reject, turn, args }));
    },
    listen: async (event, handler) => {
      (handlers[event] ??= []).push(handler as (e: { payload: unknown }) => void);
      return () => (handlers[event] = (handlers[event] ?? []).filter((h) => h !== handler));
    },
  };
  const settle = async (cmd: string, how: "resolve" | "reject", value: unknown) => {
    const next = pending[cmd]?.shift();
    if (!next) throw new Error(`no pending ${cmd}`);
    if (next.turn !== undefined && how === "resolve") value = { turn: next.turn, text: value, parts: [value] };
    await act(async () => next[how](value));
  };
  return {
    api,
    calls,
    count: (cmd: string) => calls.filter(([c]) => c === cmd).length,
    resolve: (cmd: string, value: unknown = null) => settle(cmd, "resolve", value),
    reject: (cmd: string, kind: string) => settle(cmd, "reject", { kind, message: `english text for ${kind}` }),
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
const card = () => $('[data-testid="suggest-card"]');
const buttons = () => [...(card()?.querySelectorAll<HTMLButtonElement>(".ask-btns button, .ask-line .meta button") ?? [])];
const button = (label: string) => buttons().find((b) => b.textContent === label) ?? null;
const box = () => host.querySelector<HTMLTextAreaElement>("footer textarea")!;
const lines = () => [...host.querySelectorAll(".codex p.after")].map((p) => p.textContent);

async function key(target: Element, init: KeyboardEventInit) {
  const e = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  await act(async () => target.dispatchEvent(e));
  return e;
}
async function click(el: Element | null) {
  expect(el).not.toBeNull();
  await act(async () => (el as HTMLElement).click());
}
async function setField(el: HTMLTextAreaElement, value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!;
  await act(async () => {
    set.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
  });
}
async function send(text: string) {
  await setField(box(), text);
  await key(box(), { key: "Enter" });
}
const sug = (id: string, text: string, turn = tauri.turn, folder?: string): Suggestion => ({ chat: "c", turn, suggestionId: id, text, ...(folder ? { folder } : {}) });

/** A chat with one answered turn whose suggestions are `notes` (the events come before the answer, as they may) */
async function answered(notes: Suggestion[] | ((turn: number) => Suggestion[]), claude = false) {
  tauri = fakeTauri();
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  mounted = true;
  await act(async () => root.render(<App api={tauri.api} claude={claude} />));
  await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
  await send("Seed the demo table");
  for (const s of typeof notes === "function" ? notes(tauri.turn) : notes) await tauri.emit(SUGGESTION, s);
  expect(card()).toBeNull(); // no card before its turn's answer has ended here
  await tauri.resolve("chat_send", "Done: 20 sample rows are in fixtures/demo.json.");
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

describe("S11 suggestion card", () => {
  test("after the answer: the S10 card, Dismiss first and focused with its ring after a key, one at a time", async () => {
    await answered((n) => [sug("a", "The demo data lives in fixtures/demo.json.", n, "demo-app"), sug("b", "Run pnpm seed to load it.", n, "demo-app")]);
    const c = card()!;
    expect(c.classList.contains("ask-card")).toBe(true);
    expect(c.getAttribute("role")).toBe("alertdialog");
    expect(c.querySelector("h2")!.textContent).toBe(T.memo.title("demo-app"));
    expect(c.querySelector("p.why")!.textContent).toBe(`${T.memo.suggests(T.engine.codex)}The demo data lives in fixtures/demo.json.`);
    expect(buttons().map((b) => b.textContent)).toEqual([T.memo.dismiss, T.memo.edit, T.memo.accept]);
    expect(buttons().map((b) => b.className)).toEqual(["act", "act quiet", "act quiet"]);
    expect(document.activeElement).toBe(button(T.memo.dismiss));
    expect(button(T.memo.dismiss)!.dataset.ring).toBe("off");
    await key(button(T.memo.dismiss)!, { key: "Tab" });
    expect(button(T.memo.dismiss)!.dataset.ring).toBe("on");
    expect(c.querySelector(".ask-note")!.textContent).toBe(T.memo.note("demo-app"));
    expect(c.querySelector(".ask-more")!.textContent).toBe("1 more suggestion after this one");
    expect(host.querySelectorAll('[data-testid="suggest-card"]')).toHaveLength(1);
  });

  test("S26 a Claude chat's card names Claude, shows the whole note and says where it goes (I27)", async () => {
    const whole = `${"Sample note. ".repeat(38)}End.`.slice(0, 500);
    await answered((n) => [sug("a", whole, n, "demo-app")], true);
    expect(card()!.querySelector("p.why")!.textContent).toBe(`${T.memo.suggests(T.engine.claude)}${whole}`);
    expect(card()!.querySelector(".ask-note")!.textContent).toBe(T.memo.note("demo-app"));
  });

  test("a text-only chat's card names all chats", async () => {
    await answered((n) => [sug("a", "Answer in Thai.", n)]);
    expect(card()!.querySelector("h2")!.textContent).toBe(T.memo.titleAll);
    expect(card()!.querySelector(".ask-note")!.textContent).toBe(T.memo.noteAll);
    expect(card()!.querySelector(".ask-more")).toBeNull();
  });

  test("Dismiss: Rust is told, the card leaves its line, the next one comes with focus, then focus goes to the box", async () => {
    await answered((n) => [sug("a", "one", n), sug("b", "two", n)]);
    await click(button(T.memo.dismiss));
    expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_dismiss", { suggestionId: "a" }]);
    expect(lines()).toEqual([T.memo.dismissed]);
    expect(card()!.querySelector("q")!.textContent).toBe("two");
    expect(document.activeElement).toBe(button(T.memo.dismiss));
    await key(card()!, { key: "Escape" }); // Esc = Dismiss
    expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_dismiss", { suggestionId: "b" }]);
    expect(card()).toBeNull();
    expect(lines()).toEqual([T.memo.dismissed, T.memo.dismissed]);
    expect(document.activeElement).toBe(box());
    expect(tauri.count("chat_stop")).toBe(0);
  });

  test("Accept saves the suggestion as it is (no scope from the screen), once", async () => {
    await answered((n) => [sug("a", "Use tabs.", n, "demo-app")]);
    await click(button(T.memo.accept));
    expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_save", { suggestionId: "a" }]);
    // while it saves nothing else ends the card; the buttons stay focusable (aria-disabled)
    expect(buttons().map((b) => b.getAttribute("aria-disabled"))).toEqual(["true", "true", "true"]);
    await click(button(T.memo.accept));
    expect(tauri.count("memory_suggestion_save")).toBe(1);
    await tauri.resolve("memory_suggestion_save", { id: "x", text: "Use tabs.", updatedAt: 1 });
    expect(card()).toBeNull();
    expect(lines()).toEqual([T.memo.saved]);
  });

  test("Edit → Save note: the field, a {n} / 500 counter in characters, Save off when empty or too long", async () => {
    await answered((n) => [sug("a", "Use tabs.", n)]);
    await click(button(T.memo.edit));
    const field = card()!.querySelector<HTMLTextAreaElement>("textarea.field")!;
    expect(field.value).toBe("Use tabs.");
    expect(document.activeElement).toBe(field);
    expect(field.getAttribute("aria-label")).toBe(T.memo.field);
    expect(card()!.querySelector(".ask-count")!.textContent).toBe("9 / 500");
    expect(buttons().map((b) => b.textContent)).toEqual([T.memo.dismiss, T.memo.save]);
    await setField(field, "ก".repeat(500)); // characters, not bytes
    expect(card()!.querySelector(".ask-count")!.textContent).toBe("500 / 500");
    expect(button(T.memo.save)!.disabled).toBe(false);
    await setField(field, "ก".repeat(501));
    expect(button(T.memo.save)!.disabled).toBe(true);
    expect(field.getAttribute("aria-invalid")).toBe("true");
    await setField(field, "   ");
    expect(button(T.memo.save)!.disabled).toBe(true);
    await setField(field, "Use tabs, 2 wide.");
    await click(button(T.memo.save));
    expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_save", { suggestionId: "a", text: "Use tabs, 2 wide." }]);
    await tauri.resolve("memory_suggestion_save", {});
    expect(lines()).toEqual([T.memo.saved]);
  });

  test("errors are role=alert, never echo the note, and Dismiss still works", async () => {
    await answered((n) => [sug("a", "Use tabs.", n, "demo-app"), sug("b", "two", n, "demo-app"), sug("c", "three", n, "demo-app")]);
    // the scope is full: Accept off, Edit still on
    await click(button(T.memo.accept));
    await tauri.reject("memory_suggestion_save", "memory_full");
    const alert = card()!.querySelector('[role="alert"]')!;
    expect(alert.textContent).toBe(T.memo.full("demo-app"));
    expect(button(T.memo.accept)!.disabled).toBe(true);
    expect(button(T.memo.edit)!.disabled).toBe(false);
    // a secret in the edited text: the line turns red, the text stays
    await click(button(T.memo.edit));
    const field = card()!.querySelector<HTMLTextAreaElement>("textarea.field")!;
    await setField(field, "token sample-not-a-real-key");
    await click(button(T.memo.save));
    await tauri.reject("memory_suggestion_save", "secret_detected");
    expect(card()!.querySelector('[role="alert"]')!.textContent).toBe(T.memo.secret);
    expect(field.getAttribute("aria-invalid")).toBe("true");
    expect(field.value).toBe("token sample-not-a-real-key");
    expect(card()!.querySelector('[role="alert"]')!.textContent).not.toContain("sample-not-a-real-key");
    await click(button(T.memo.dismiss));
    expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_dismiss", { suggestionId: "a" }]);
    // the write failed: the reason, and Accept turns into Try again
    await click(button(T.memo.accept));
    await tauri.reject("memory_suggestion_save", "memory_unsafe");
    expect(card()!.querySelector('[role="alert"]')!.textContent).toBe(T.memo.failed(T.memo.reason.memory_unsafe));
    expect(button(T.memo.tryAgain)).not.toBeNull();
    await click(button(T.memo.tryAgain));
    expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_save", { suggestionId: "b" }]);
    await tauri.resolve("memory_suggestion_save", {});
    // Rust no longer has it (Stop, the chat released): the card closes with its line
    await click(button(T.memo.accept));
    await tauri.reject("memory_suggestion_save", "suggestion_gone");
    expect(card()).toBeNull();
    expect(lines()).toEqual([T.memo.dismissed, T.memo.saved, T.memo.gone]);
  });

  test("Stop dismisses the cards that wait (Rust drops them on Stop); a repeated or late event shows nothing again", async () => {
    await answered((n) => [sug("a", "one", n)]);
    const first = tauri.turn;
    await send("next question");
    await click($("button.stop"));
    expect(card()).toBeNull();
    expect(lines()).toEqual([T.memo.dismissed]);
    await tauri.emit(SUGGESTION, sug("a", "one", first));
    expect(card()).toBeNull();
  });

  test("the error words and the style rules", () => {
    expect(problemOf({ kind: "secret_detected", message: "" }, "x").kind).toBe("secret");
    // all memory full is "full" too: Accept off, Edit on, no dead Try again (UX/UI #94)
    expect(problemOf({ kind: "memory_store_full", message: "" }, "x")).toEqual({ kind: "full", text: T.memo.storeFull });
    expect(problemOf(undefined, "x").text).toBe(T.memo.failed(T.memo.reason.other));
    expect(chars("กขค👍")).toBe(4);
    const css = readFileSync("web/src/styles/app.css", "utf8");
    // the longest note (500 characters with no space) wraps inside the card at 420 px
    expect(css).toMatch(/\.ask-card\[data-kind="memo"\] \.why q \{ overflow-wrap: anywhere; \}/);
    expect(css).toMatch(/\.ask-card \.field\[aria-invalid="true"\] \{ box-shadow: inset 0 0 0 1px var\(--err\); \}/);
    // a long folder name with no spaces wraps in the title (Tester #94, 6; the e2e measures it)
    expect(css).toMatch(/\.ask-card\[data-kind="memo"\] h2 > span \{ min-width: 0; overflow-wrap: anywhere; \}/);
    expect(css).toMatch(/\.act\[aria-disabled="true"\] \{ background: var\(--hover\);/); // direction A: faint fill, no line
  });

  // Tester #94 round 1, block 1
  test("one card at a time in the whole chat: an old turn's card first, with the count, then the new turn's", async () => {
    await answered((n) => [sug("a", "one", n)]);
    await send("next question");
    await tauri.emit(SUGGESTION, sug("b", "two"));
    await tauri.resolve("chat_send", "Done again.");
    expect(host.querySelectorAll('[data-testid="suggest-card"]')).toHaveLength(1);
    expect(card()!.querySelector("q")!.textContent).toBe("one");
    expect(card()!.querySelector(".ask-more")!.textContent).toBe("1 more suggestion after this one");
    expect(card()!.closest(".reply")!.classList.contains("latest")).toBe(false); // under its own (first) answer
    await click(button(T.memo.dismiss));
    expect(host.querySelectorAll('[data-testid="suggest-card"]')).toHaveLength(1);
    expect(card()!.querySelector("q")!.textContent).toBe("two");
    expect(card()!.querySelector(".ask-more")).toBeNull();
    expect(card()!.closest(".reply")!.classList.contains("latest")).toBe(true);
  });

  // Tester #94 round 1, block 2
  test("Esc in the box while a card is open: Dismiss, the draft stays; in the next turn it never stops the turn", async () => {
    await answered((n) => [sug("a", "one", n), sug("b", "two", n), sug("c", "three", n)]);
    await setField(box(), "my draft");
    box().focus();
    let e = await key(box(), { key: "Escape" });
    expect(e.defaultPrevented).toBe(true);
    expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_dismiss", { suggestionId: "a" }]);
    expect(box().value).toBe("my draft");
    expect(document.activeElement).toBe(box());
    // the next turn runs with card b still open: Esc dismisses b, and only then does Esc stop the turn
    await send("next question");
    expect(card()!.querySelector("q")!.textContent).toBe("two");
    await key(box(), { key: "Escape" });
    expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_dismiss", { suggestionId: "b" }]);
    expect(tauri.count("chat_stop")).toBe(0);
    expect(card()!.querySelector("q")!.textContent).toBe("three");
    await key(box(), { key: "Escape" });
    expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_dismiss", { suggestionId: "c" }]);
    expect(tauri.count("chat_stop")).toBe(0);
    e = await key(box(), { key: "Escape" });
    expect(tauri.count("chat_stop")).toBe(1);
    expect(lines()).toEqual([T.memo.dismissed, T.memo.dismissed, T.memo.dismissed]);
  });

  // Tester #94 round 1, block 4
  test("Accept, then Dismiss or Esc while it saves: nothing happens; the line says Saved to memory", async () => {
    await answered((n) => [sug("a", "one", n)]);
    await click(button(T.memo.accept));
    await click(button(T.memo.dismiss));
    await key(card()!, { key: "Escape" });
    await key(box(), { key: "Escape" });
    await click(button(T.memo.edit));
    expect(tauri.count("memory_suggestion_dismiss")).toBe(0);
    expect(card()!.querySelector("textarea")).toBeNull();
    await tauri.resolve("memory_suggestion_save", { id: "x", text: "one", updatedAt: 1 });
    expect(card()).toBeNull();
    expect(lines()).toEqual([T.memo.saved]);
    expect(document.activeElement).toBe(box()); // focus was in the card: it goes on to the box
  });

  test("a save in flight when Stop closes the cards: if it won, the line says Saved to memory", async () => {
    await answered((n) => [sug("a", "one", n)]);
    await click(button(T.memo.accept));
    await send("next question");
    await click($("button.stop"));
    expect(lines()).toEqual([T.memo.dismissed]);
    await tauri.resolve("memory_suggestion_save", { id: "x", text: "one", updatedAt: 1 });
    expect(lines()).toEqual([T.memo.saved]);
  });

  test("a chat let go in Codex (released): its cards close as gone and never come back", async () => {
    tauri = fakeTauri();
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    mounted = true;
    const show = (released: boolean) => act(async () => root.render(<App api={tauri.api} released={released} />));
    await show(false);
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
    await send("Seed the demo table");
    await tauri.emit(SUGGESTION, sug("a", "one"));
    await tauri.resolve("chat_send", "Done.");
    expect(card()).not.toBeNull();
    await show(true);
    expect(card()).toBeNull();
    expect(lines()).toEqual([T.memo.gone]);
    await tauri.emit(SUGGESTION, sug("b", "late one", 1)); // offered just before Rust let it go
    await show(false);
    await tauri.emit(SUGGESTION, sug("a", "one", 1));
    await tauri.emit(SUGGESTION, sug("z", "never seen, from before the release", 1)); // FLOW 6: stale by its turn
    expect(card()).toBeNull();
    expect(tauri.count("memory_suggestion_dismiss")).toBe(0);
    // a turn after it came back offers cards again
    await send("next question");
    await tauri.emit(SUGGESTION, sug("n", "new one"));
    await tauri.resolve("chat_send", "Done again.");
    expect(card()!.querySelector("q")!.textContent).toBe("new one");
  });
});

describe("S28 PR 4 the model's All-chats card", () => {
  const model = (id: string, text: string, turn = tauri.turn): Suggestion => ({ ...sug(id, text, turn), model: true });
  const memLine = () => $('[data-testid="mem-line"]');

  test("Cancel is the default; Save leaves a line with Undo; Undo removes it and sends nothing to the model", async () => {
    await answered((n) => [model("a", "Deploys go through staging.", n)]);
    expect(card()!.getAttribute("aria-label")).toBe(T.memo.all.title);
    expect(card()!.querySelector(".ask-card, h2")).toBeNull(); // a flat line, not a card
    expect(buttons().map((b) => b.textContent)).toEqual([`${T.memo.all.cancel}Esc`, T.memo.all.save]);
    expect(document.activeElement).toBe(buttons()[0]);
    await click(button(T.memo.all.save));
    await tauri.resolve("memory_suggestion_save", { id: "m1", text: "Deploys go through staging.", updatedAt: 1 });
    expect(card()).toBeNull();
    expect(memLine()!.textContent).toContain(`${T.memo.line.savedAll}“Deploys go through staging.”`);
    const sent = tauri.count("chat_send");
    await click([...host.querySelectorAll<HTMLButtonElement>(".mem-step button")].find((b) => b.textContent === T.memo.line.undo)!);
    expect(tauri.calls.at(-1)).toEqual(["memory_undo", { folder: null, id: "m1", confirmed: false }]);
    await tauri.resolve("memory_undo", true);
    expect(memLine()!.textContent).toContain(T.memo.line.removed);
    expect(tauri.count("chat_send")).toBe(sent);
  });

  test("Cancel leaves a struck line and no Undo", async () => {
    await answered((n) => [model("a", "Deploys go through staging.", n)]);
    await click(buttons()[0]);
    expect(card()).toBeNull();
    expect(memLine()!.textContent).toContain(T.memo.line.notSaved);
    expect(memLine()!.textContent).toContain(T.memo.line.cancelled);
    expect(host.querySelector(".mem-step .mini")).toBeNull();
  });

  test("a memory tool's save in a turn's steps: Undo takes it out of its store and marks the line", async () => {
    tauri = fakeTauri();
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    mounted = true;
    await act(async () => root.render(<App api={tauri.api} />));
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
    await send("Seed the demo table");
    await tauri.emit(ACTIVITY, { chat: "c", turn: tauri.turn, item: "i1", kind: "memory", phase: "completed", status: "completed", detail: { tool: "memory_save", id: "m7", scope: "all", text: "Uses pnpm, not npm." } });
    await tauri.resolve("chat_send", "Done.");
    expect(memLine()!.textContent).toContain(`${T.memo.line.savedAll}“Uses pnpm, not npm.”`);
    await click([...host.querySelectorAll<HTMLButtonElement>(".mem-step button")].find((b) => b.textContent === T.memo.line.undo)!);
    expect(tauri.calls.at(-1)).toEqual(["memory_undo", { folder: null, id: "m7", confirmed: false }]);
    await tauri.resolve("memory_undo", true);
    expect(memLine()!.textContent).toContain(T.memo.line.removed);
  });
});
