// S36 PR 4: the rule card and its lines in the chat (docs/stories/S36-bot-rules.md), with a fake Tauri. Sample text only.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, expect, test } from "vitest";
import { ChatPane as App } from "../../app/ChatPane.tsx";
import { type Api, RULES_UNREAD } from "../chat/chat.ts";
import { ACTIVITY } from "../folder/folder.ts";
import { SUGGESTION, type Suggestion } from "../memory/SuggestCard.tsx";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void };

function fakeTauri() {
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const pending: Record<string, Pending[]> = {};
  const handlers: Record<string, ((e: { payload: unknown }) => void)[]> = {};
  const api: Api = {
    invoke: <T,>(cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "models_list" || cmd === "chat_model") return Promise.reject({ kind: "internal" });
      calls.push([cmd, args]);
      return new Promise<T>((resolve, reject) => (pending[cmd] ??= []).push({ resolve: resolve as (v: unknown) => void, reject }));
    },
    listen: async (event, handler) => {
      (handlers[event] ??= []).push(handler as (e: { payload: unknown }) => void);
      return () => (handlers[event] = (handlers[event] ?? []).filter((h) => h !== handler));
    },
  };
  const settle = async (cmd: string, how: "resolve" | "reject", value: unknown) => {
    const next = pending[cmd]?.shift();
    if (!next) throw new Error(`no pending ${cmd}`);
    await act(async () => next[how](value));
  };
  return {
    api,
    calls,
    count: (cmd: string) => calls.filter(([c]) => c === cmd).length,
    resolve: (cmd: string, value: unknown = null) => settle(cmd, "resolve", value),
    reject: (cmd: string, kind: string) => settle(cmd, "reject", { kind, message: `english text for ${kind}` }),
    emit: async (event: string, payload: unknown) => act(async () => (handlers[event] ?? []).forEach((h) => h({ payload }))),
  };
}

let root: Root | undefined, host: HTMLDivElement, tauri: ReturnType<typeof fakeTauri>;
let opened = 0;
const $ = <E extends Element = HTMLElement>(sel: string) => host.querySelector<E>(sel);
const card = () => $('[data-testid="rule-card"]');
const lines = () => [...host.querySelectorAll('[data-testid="rule-line"]')].map((l) => l.querySelector(".sum")!.textContent);
const buttons = (of = card()) => [...(of?.querySelectorAll("button") ?? [])].map((b) => b.textContent);
const button = (label: string) => [...host.querySelectorAll("button")].find((b) => b.textContent === label) ?? null;
const box = () => $<HTMLTextAreaElement>("footer textarea")!;
const field = () => card()!.querySelector("textarea")!;
const active = () => document.activeElement;

async function click(label: string) {
  const b = button(label);
  expect(b, label).not.toBeNull();
  await act(async () => b!.click());
}
async function key(target: Element, init: KeyboardEventInit) {
  const e = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  await act(async () => target.dispatchEvent(e));
  return e;
}
async function setField(el: HTMLTextAreaElement, value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!;
  await act(async () => {
    set.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
  });
}
const rule = (id: string, text: string, extra: Partial<Suggestion> = {}): Suggestion => ({ chat: "c", turn: 1, suggestionId: id, text, rule: true, outside: false, ...extra });

async function mount(bot?: string) {
  tauri = fakeTauri();
  opened = 0;
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  await act(async () => root!.render(<App api={tauri.api} bot={bot ? { name: bot } : undefined} onOpenRules={() => opened++} />));
  await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0 });
  await setField(box(), "Always answer in Thai");
  await key(box(), { key: "Enter" });
}
const answer = () => tauri.resolve("chat_send", { turn: 1, text: "Done.", parts: ["Done."] });
/** One answered turn whose suggestions are `cards` */
async function answered(cards: Suggestion[], bot?: string) {
  await mount(bot);
  for (const s of cards) await tauri.emit(SUGGESTION, s);
  await answer();
}
const activity = (item: string, detail: object) => tauri.emit(ACTIVITY, { turn: 1, item, kind: "memory", phase: "completed", status: "declined", detail });

afterEach(async () => {
  if (!root) return;
  await act(async () => root!.unmount());
  root = undefined;
  host.remove();
});

test("a rule card is not a memory card; Add rule saves once, the line has Undo, and focus is kept", async () => {
  await answered([rule("a", "Answer in Thai.")], "Coder");
  expect($(".ask-card")).toBeNull();
  expect(card()!.textContent).toContain("Make this a rule?“Answer in Thai.”Coder will follow it in every new chat.");
  expect(buttons()).toEqual(["Don’t addEsc", "Edit", "Add rule"]);
  expect(active()!.textContent).toBe("Don’t addEsc"); // the box is empty, the chat at its end
  await click("Add rule");
  await click("Add rule");
  await key(card()!.querySelector("button")!, { key: "Escape" }); // while the save is in flight: nothing
  expect(tauri.calls.filter(([c]) => c.startsWith("rule_") || c.startsWith("memory_"))).toEqual([["rule_card_accept", { suggestionId: "a" }]]);
  await tauri.resolve("rule_card_accept", { id: "r1", text: "Answer in Thai." });
  expect(card()).toBeNull();
  expect(lines()).toEqual(["Rule added“Answer in Thai.”Undo"]);
  expect($("header .status")!.textContent).toContain("Rule added “Answer in Thai.”");
  expect(active()).toBe(box());
  await click("Undo");
  expect(tauri.calls.at(-1)).toEqual(["rule_undo", { id: "r1", text: "Answer in Thai." }]);
  await tauri.resolve("rule_undo");
  expect(lines()).toEqual(["Rule removed“Answer in Thai.”New chats won’t follow it."]);
  expect($('[data-testid="rule-line"]')!.classList.contains("off")).toBe(true);
});

test("Don't add and Esc in the card save nothing; Esc from the box leaves the card", async () => {
  await answered([rule("a", "one"), rule("b", "two")]);
  expect(card()!.textContent).toContain("Default will follow it");
  box().focus();
  await key(box(), { key: "Escape" });
  expect(tauri.count("memory_suggestion_dismiss")).toBe(0);
  await click("Don’t addEsc");
  expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_dismiss", { suggestionId: "a" }]);
  await key(card()!.querySelector("button")!, { key: "Escape" });
  expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_dismiss", { suggestionId: "b" }]);
  expect(lines()).toEqual(["Not a rule“one”", "Not a rule“two”"]);
  expect(tauri.count("rule_card_accept")).toBe(0);
});

test("Edit: Esc goes back to the question, too long turns Add rule off, a refused text stays in the field", async () => {
  await answered([rule("a", "Name files in full.")]);
  await click("Edit");
  expect(active()).toBe(field());
  await setField(field(), "changed");
  expect((await key(field(), { key: "Escape" })).defaultPrevented).toBe(true);
  expect(card()!.textContent).toContain("“Name files in full.”");
  expect(active()!.textContent).toBe("Edit");
  expect(tauri.count("memory_suggestion_dismiss")).toBe(0);

  await click("Edit");
  await setField(field(), "😀".repeat(201));
  expect(button("Add rule")!.disabled).toBe(true);
  expect(card()!.querySelector(".bad")!.textContent).toBe("1 character too long. Make it shorter to add it.");
  await setField(field(), "  ");
  expect(button("Add rule")!.disabled).toBe(true);
  await setField(field(), "line one\r\nline two");
  expect(field().value).toBe("line one line two");
  expect((await key(field(), { key: "Enter" })).defaultPrevented).toBe(true);
  button("Add rule")!.focus();
  await click("Add rule");
  expect(tauri.calls.at(-1)).toEqual(["rule_card_accept", { suggestionId: "a", text: "line one line two" }]);
  await tauri.reject("rule_card_accept", "rule_secret");
  expect(field().value).toBe("line one line two");
  expect(card()!.querySelector('[role="alert"]')!.textContent).toBe("Rule not added. It looks like a password or key.");
  expect(document.getElementById(field().getAttribute("aria-describedby")!)!.textContent).toContain("password or key");
  expect(active()).toBe(field());
  expect(host.textContent).not.toContain("english text");
  await setField(field(), "line one");
  expect(card()!.querySelector('[role="alert"]')).toBeNull();
  await click("Add rule");
  await tauri.resolve("rule_card_accept", { id: "r1", text: "line one" });
  expect(lines()).toEqual(["Rule added“line one”Undo"]);
});

test("refusals: the card stays for a full list or a failed write, goes for a rule already there or a gone card", async () => {
  await answered([rule("a", "one"), rule("b", "two"), rule("c", "three")], "Coder");
  for (const [kind, said] of [["rule_full", "Rule not added. Coder already has 20 rules."], ["rule_unreadable", "Rule not added. Thoth can’t read Coder’s rules."], ["rule_not_saved", "Nothing was saved. Try again."]] as const) {
    await click("Add rule");
    await tauri.reject("rule_card_accept", kind);
    expect(card()!.querySelector('[role="alert"]')!.textContent).toBe(said);
  }
  await click("Edit"); // the failed save is not the field's fault: no red edge there
  expect(card()!.querySelector(".bad")).toBeNull();
  await key(field(), { key: "Escape" });
  await click("Add rule");
  await tauri.reject("rule_card_accept", "rule_same");
  expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_dismiss", { suggestionId: "a" }]);
  expect(lines()).toEqual(["Already a rule“one”"]);
  await click("Add rule");
  await tauri.reject("rule_card_accept", "suggestion_gone");
  expect(lines()).toEqual(["Already a rule“one”"]);
  expect(card()!.textContent).toContain("“three”");
  expect(host.textContent).not.toContain("english text");
});

const old = { id: "r0", text: "Answer in Thai." };

test("replace: Keep old keeps, Keep both adds, Replace swaps and its Undo brings the old rule back", async () => {
  await answered([rule("a", "Answer in English.", { replaces: old }), rule("b", "Be short.", { replaces: old }), rule("c", "Answer in English.", { replaces: old })], "Coder");
  expect(buttons()).toEqual(["Keep oldEsc", "Keep both", "Replace"]);
  expect(card()!.querySelector(".two")!.textContent).toBe("Old “Answer in Thai.” New “Answer in English.”");
  await click("Keep oldEsc");
  expect(tauri.calls.at(-1)).toEqual(["memory_suggestion_dismiss", { suggestionId: "a" }]);
  await click("Keep both");
  expect(tauri.calls.at(-1)).toEqual(["rule_card_accept", { suggestionId: "b" }]);
  await tauri.resolve("rule_card_accept", { id: "r2", text: "Be short." });
  await click("Replace");
  expect(tauri.calls.at(-1)).toEqual(["rule_card_replace", { suggestionId: "c" }]);
  await tauri.resolve("rule_card_replace", { id: "r3", text: "Answer in English." });
  expect(lines()).toEqual(["Old rule kept“Answer in Thai.”", "Rule added“Be short.”Undo", "Rule replaced“Answer in English.”Undo"]);
  await act(async () => ($('[data-testid="rule-line"]:last-of-type button') as HTMLButtonElement).click());
  expect(tauri.calls.at(-1)).toEqual(["rule_undo", { id: "r3", text: "Answer in English.", old: "Answer in Thai." }]);
  await tauri.resolve("rule_undo");
  expect(lines()[2]).toBe("Old rule is back“Answer in Thai.”");
});

test("replace of a rule that changed saves nothing and says so, with Open rules", async () => {
  await answered([rule("a", "Answer in English.", { replaces: old })]);
  await click("Replace");
  await tauri.reject("rule_card_replace", "rule_changed");
  expect(card()).toBeNull();
  expect(lines()).toEqual(["Rule not replaced. The old rule was changed or deleted, so nothing was saved.Open rules"]);
  await click("Open rules");
  expect(opened).toBe(1);
});

test("Undo: a changed rule says so; a failed write keeps Undo", async () => {
  await answered([rule("a", "one")]);
  await click("Add rule");
  await tauri.resolve("rule_card_accept", { id: "r1", text: "one" });
  await click("Undo");
  await tauri.reject("rule_undo", "rule_not_saved");
  expect(lines()).toEqual(["Rule added“one”Not undone. Try again.Undo"]);
  await click("Undo");
  await tauri.reject("rule_undo", "rule_changed");
  expect(lines()).toEqual(["Not undone. This rule was changed or deleted.Open rules"]);
});

test("a card takes no focus while the owner has typed something", async () => {
  await mount();
  await tauri.emit(SUGGESTION, rule("a", "one"));
  box().focus();
  await setField(box(), "next message");
  await answer();
  expect(card()).not.toBeNull();
  expect(active()).toBe(box());
});

test("Stop takes the card away and leaves no line", async () => {
  await mount();
  await tauri.emit(SUGGESTION, rule("a", "one"));
  await key(box(), { key: "Escape" }); // Stop
  await tauri.resolve("chat_stop");
  await tauri.reject("chat_send", "stopped");
  await tauri.emit(SUGGESTION, rule("a", "one"));
  expect(card()).toBeNull();
  expect(lines()).toEqual([]);
});

test("a save that finishes after Stop still shows its line, and the status says it", async () => {
  await answered([rule("a", "one")]);
  await click("Add rule");
  await setField(box(), "Next");
  await key(box(), { key: "Enter" }); // a second turn, so there is something to stop
  await key(box(), { key: "Escape" }); // Stop
  await tauri.resolve("chat_stop");
  await tauri.reject("chat_send", "stopped");
  await tauri.resolve("rule_card_accept", { id: "r1", text: "one" });
  expect(lines()).toEqual(["Rule added“one”Undo"]);
  expect($("header .status")!.textContent).toContain("Rule added “one”");
});

test("a rule that is one already is quoted when the row carries it", async () => {
  await mount("Coder");
  await activity("m1", { tool: "rule_add", error: "rule_same", text: "one" });
  await answer();
  expect(lines()).toEqual(["Already a rule“one”"]);
});

test("a chat told nothing of its rules says so once, under the running turn, and opens the rules", async () => {
  await mount("Coder");
  await tauri.emit(RULES_UNREAD, { chat: "a" });
  await tauri.emit(RULES_UNREAD, { chat: "a" });
  await answer();
  expect(lines()).toEqual(["This chat started without Coder’s rules. Thoth can’t read them.Open rules"]);
  await click("Open rules");
  expect(opened).toBe(1);
});

test("a rule_add Rust refused shows its rule line, never a memory line or Rust's words", async () => {
  await mount("Coder");
  await activity("m2", { tool: "rule_add", error: "rule_full", message: "english" });
  await activity("m3", { tool: "rule_add", error: "rule_same", message: "english" });
  await activity("m4", { tool: "rule_add", error: "rule_turn", message: "english" });
  await answer();
  expect(lines()).toEqual([
    "Rule not added. Coder already has 20 rules.Open rules",
    "Already a rule",
  ]);
  expect($('[data-testid="memory-line"]')).toBeNull();
  expect(host.textContent).not.toContain("english");
  await click("Open rules");
  expect(opened).toBe(1);
});

const WARNING = "This rule may come from something this chat read, like a file, web page or note. Add it only if you asked for it.";
/** The ids a screen reader reads with the card, as text */
const described = () => card()!.getAttribute("aria-describedby")!.split(" ").map((id) => document.getElementById(id)!.textContent);

test("a card of a chat with other text warns while it asks, edits and replaces, and no press saves before Add rule", async () => {
  await answered([rule("a", "Answer in Thai.", { outside: true })], "Coder");
  expect(described()).toEqual(["“Answer in Thai.”", WARNING, "Coder will follow it in every new chat."]);
  expect(card()!.querySelector(".say")!.textContent).not.toContain("other text"); // outside the quoted rule
  expect(buttons()).toEqual(["Don’t addEsc", "Edit", "Add rule"]);
  expect(active()!.textContent).toBe("Don’t addEsc");
  await click("Edit");
  expect(described()).toEqual([WARNING, "Coder will follow it in every new chat."]);
  await setField(field(), "a".repeat(201)); // what is wrong stays right under the field, before the warning
  expect(card()!.querySelector(".bad")!.compareDocumentPosition(card()!.querySelector(".from")!) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(tauri.count("rule_card_accept")).toBe(0);
});

test("a replace card with other text shows both in full, warns, and says what Replace does", async () => {
  await answered([rule("a", "Answer in Thai.", { outside: true, replaces: { id: "r0", text: "Answer in English." } })], "Coder");
  expect(described()).toEqual(["Old “Answer in English.” New “Answer in Thai.”", "The new rule may come from something this chat read, like a file, web page or note. Save it only if you asked for it.", "Replace deletes the old rule. Your choice applies to every new chat."]);
});

test("only outside: false hides the warning; a card that does not say warns", async () => {
  await answered([rule("a", "one")]);
  expect(card()!.textContent).not.toContain(WARNING);
  await act(async () => root!.unmount());
  host.remove();
  await answered([rule("b", "two", { outside: undefined })]);
  expect(card()!.textContent).toContain(WARNING);
});

test("the second click of a double click presses nothing on the next card", async () => {
  await answered([rule("a", "one"), rule("b", "two")]);
  const press = async (label: string, detail: number) => act(async () => void button(label)!.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, detail })));
  await press("Don’t addEsc", 1);
  expect(card()!.textContent).toContain("“two”");
  await press("Add rule", 2);
  await press("Don’t addEsc", 2);
  expect(card()!.textContent).toContain("“two”");
  expect(tauri.count("rule_card_accept")).toBe(0);
  expect(tauri.count("memory_suggestion_dismiss")).toBe(1);
  await press("Add rule", 1);
  expect(tauri.count("rule_card_accept")).toBe(1);
});
