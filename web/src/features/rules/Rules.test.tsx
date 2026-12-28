// S36 PR 5: the Rules section of Bot settings against a small store that stands in for Rust. Sample text only.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, expect, test } from "vitest";
import { BS } from "../../copy/botsettings.ts";
import { R } from "../../copy/rules.ts";
import type { Api } from "../chat/chat.ts";
import { BotRules } from "./Rules.tsx";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

function store(...texts: string[]) {
  let n = 0;
  const make = (text: string) => ({ id: `id${++n}`, text });
  const s = {
    rules: texts.map(make),
    calls: [] as [string, Record<string, unknown> | undefined][],
    /** the next call of a command rejects with this kind */
    fail: {} as Record<string, string | undefined>,
    add: (text: string) => void s.rules.push(make(text)),
    api: {
      listen: async () => () => {},
      invoke: async (cmd: string, args?: Record<string, unknown>) => {
        s.calls.push([cmd, args]);
        const kind = s.fail[cmd];
        if (kind) {
          delete s.fail[cmd];
          throw { kind, message: "english" };
        }
        const { id, text, at } = (args ?? {}) as { id?: string; text?: string; at?: number };
        if (cmd === "rule_list") return s.rules.map((r) => ({ ...r }));
        if (cmd === "rule_create") {
          const rule = make(text!);
          s.rules.splice(at ?? s.rules.length, 0, rule);
          return rule;
        }
        if (cmd === "rule_update") s.rules.find((r) => r.id === id)!.text = text!;
        if (cmd === "rule_delete") s.rules = s.rules.filter((r) => r.id !== id);
        return null;
      },
    } as Api,
  };
  return s;
}

let root: Root | undefined, host: HTMLDivElement;
let escaped = 0;
/** Esc that got past the section, as the page would hear it */
const escape = (e: KeyboardEvent) => e.key === "Escape" && escaped++;
afterEach(async () => {
  await act(async () => root?.unmount());
  host.remove();
  document.body.removeEventListener("keydown", escape);
  escaped = 0;
});
async function mount(s: ReturnType<typeof store>) {
  host = document.body.appendChild(document.createElement("div"));
  document.body.addEventListener("keydown", escape);
  root = createRoot(host);
  await act(async () => root!.render(<BotRules api={s.api} bot="rev" name="Coder" />));
}

const $ = <E extends Element = HTMLElement>(sel: string) => host.querySelector<E>(sel);
const field = () => $<HTMLTextAreaElement>(".mem-panel textarea")!;
const rows = () => [...host.querySelectorAll(".mem-list li")].map((li) => li.textContent);
const button = (label: string) => [...host.querySelectorAll("button")].find((b) => b.textContent === label)!;
const click = (el: Element) => act(async () => (el as HTMLElement).click());
const active = () => document.activeElement;
const writes = (s: ReturnType<typeof store>) => s.calls.filter(([c]) => c !== "rule_list");
async function type(text: string) {
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(field(), text);
    field().dispatchEvent(new Event("input", { bubbles: true }));
  });
}
const esc = (el: Element) => act(async () => void el.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true, cancelable: true })));

test("add, edit and cancel: focus goes into the field and back where it came from; Esc closes the field only", async () => {
  const s = store("one");
  await mount(s);
  await click(button(R.add));
  expect(active()).toBe(field());
  await esc(field());
  expect([field(), escaped, active()]).toEqual([null, 0, button(R.add)]);
  await click(button(R.add));
  await type("two\nlines");
  await click(button(R.settings.save));
  expect(writes(s)).toEqual([["rule_create", { bot: "rev", text: "two lines" }]]);
  expect(rows()).toEqual(["one", "two lines"]);
  expect(active()).toBe(button(R.add));

  await click(button("one"));
  expect([field().value, active(), field().selectionStart]).toEqual(["one", field(), 3]);
  await click(button(R.cancel));
  expect(active()).toBe(button("one"));
  await click(button("one"));
  await type("first");
  await click(button(R.settings.save));
  expect(s.calls.at(-2)).toEqual(["rule_update", { bot: "rev", id: "id1", text: "first" }]);
  expect(active()).toBe(button("first"));
});

test.each([
  ["rule_secret", R.settings.refused.secret],
  ["rule_hidden", R.settings.refused.hidden],
  ["rule_same", R.chat.done.already],
  ["rule_full", R.settings.full],
])("%s keeps the text, returns focus and stays said until the text changes", async (kind, words) => {
  const s = store("one");
  await mount(s);
  await click(button(R.add));
  await type("sample");
  s.fail.rule_create = kind;
  await click(button(R.settings.save));
  expect([field().value, active()]).toEqual(["sample", field()]);
  expect($(".mem-panel .rule-err")!.textContent).toBe(words);
  expect(button(R.settings.save).disabled).toBe(true);
  expect(host.textContent).not.toContain("english");
  await type("sample 2");
  expect($(".mem-panel .rule-err")).toBeNull();
  expect(button(R.settings.save).disabled).toBe(false);
});

test("a write that fails says so and Save stays on", async () => {
  const s = store();
  await mount(s);
  await click(button(R.add));
  await type("sample");
  s.fail.rule_create = "rule_not_saved";
  await click(button(R.settings.save));
  expect($(".mem-panel .rule-err")!.textContent).toBe(BS.failed);
  expect([button(R.settings.save).disabled, active()]).toEqual([false, field()]);
  await click(button(R.settings.save));
  expect(rows()).toEqual(["sample"]);
});

test("delete keeps the row for Undo, which puts the rule back in its place", async () => {
  const s = store("one", "two", "three");
  await mount(s);
  await click(button("two"));
  await click(button(R.settings.delete));
  expect(rows()).toEqual(["one", R.settings.deleted + R.undo, "three"]);
  expect(active()).toBe(button(R.undo));
  s.fail.rule_create = "rule_not_saved";
  await click(button(R.undo));
  expect(rows()[1]).toBe(R.settings.deleted + R.chat.problem.notUndoneYet() + R.undo);
  await click(button(R.undo));
  expect(s.calls.at(-2)).toEqual(["rule_create", { bot: "rev", text: "two", at: 1 }]);
  expect(rows()).toEqual(["one", "two", "three"]);
  expect(active()).toBe(button("two"));
});

test("rules added in a chat while the page is open are all kept", async () => {
  const s = store("one");
  await mount(s);
  await click(button("one"));
  await type("mine");
  s.add("from the chat");
  await click(button(R.settings.save));
  expect(rows()).toEqual(["mine", "from the chat"]);
  await click(button("mine"));
  await click(button(R.settings.delete));
  s.add("another");
  await click(button(R.undo));
  expect(rows()).toEqual(["mine", "from the chat", "another"]);
  expect(s.rules.map((r) => r.text)).toEqual(["mine", "from the chat", "another"]);
});

test("a rule deleted meanwhile: what is typed stays and saves as a new rule", async () => {
  const s = store("one");
  await mount(s);
  await click(button("one"));
  await type("mine");
  s.rules = [];
  s.fail.rule_update = "rule_changed";
  await click(button(R.settings.save));
  expect([field().value, active()]).toEqual(["mine", field()]);
  await click(button(R.settings.save));
  expect(rows()).toEqual(["mine"]);
});

test("rules.json refused: the two lines, Show in Finder with nothing from the page, and Try again", async () => {
  const s = store("one");
  s.fail.rule_list = "rule_unreadable";
  await mount(s);
  expect(host.textContent).toContain(R.settings.unreadable("Coder") + R.settings.stuck);
  await click(button(R.settings.show));
  expect(s.calls.at(-1)).toEqual(["rule_reveal", undefined]);
  expect(host.textContent).not.toContain(R.settings.noFinder);
  s.fail.rule_reveal = "rule_not_shown";
  s.fail.rule_list = "rule_unreadable";
  await click(button(R.settings.show));
  expect(host.textContent).toContain(R.settings.noFinder);
  s.rules = []; // moved away
  await click(button(R.settings.tryAgain));
  expect(host.textContent).toContain(R.settings.none);
  expect(active()).toBe(button(R.add));
});

test("Show in Finder when the file is gone already: the list is read again", async () => {
  const s = store();
  s.fail.rule_list = "rule_unreadable";
  await mount(s);
  s.fail.rule_reveal = "rule_not_shown";
  await click(button(R.settings.show));
  expect(host.textContent).toContain(R.settings.none);
});

test("another failure to read offers no file to move", async () => {
  const s = store();
  s.fail.rule_list = "bots_unsafe";
  await mount(s);
  expect(host.textContent).not.toContain(R.settings.stuck);
  expect(button(R.settings.show)).toBeUndefined();
});

test("the file turns unreadable on Save: what is typed comes back after Try again", async () => {
  const s = store("one");
  await mount(s);
  await click(button(R.add));
  await type("sample");
  s.fail.rule_create = "rule_unreadable";
  await click(button(R.settings.save));
  expect(active()).toBe(button(R.settings.tryAgain));
  await click(button(R.settings.tryAgain));
  expect([field().value, active()]).toEqual(["sample", field()]);
});
