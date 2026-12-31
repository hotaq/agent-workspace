// S36 PR 5: the Rules section of Bot settings against a small store that stands in for Rust. Sample text only.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, expect, test } from "vitest";
import { BS } from "../../copy/botsettings.ts";
import { R } from "../../copy/rules.ts";
import { T } from "../../copy/strings.ts";
import type { Api } from "../chat/chat.ts";
import { BotRules, type RulesGuard } from "./Rules.tsx";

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
const guard: { current: NonNullable<RulesGuard["current"]> | null } = { current: null };
/** What the page does before it is left: true when it may go; else focus is where the guard says */
async function leave() {
  let stay: HTMLElement | null = null;
  await act(async () => void (stay = await guard.current!()));
  (stay as HTMLElement | null)?.focus();
  return !stay;
}
async function mount(s: ReturnType<typeof store>) {
  host = document.body.appendChild(document.createElement("div"));
  document.body.addEventListener("keydown", escape);
  root = createRoot(host);
  await act(async () => root!.render(<BotRules api={s.api} bot="rev" name="Coder" guard={guard} />));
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

const held = () => $(".mem-panel .rule-err")?.textContent;

test("typed words keep the page and the other rows: nothing is saved or dropped on its own", async () => {
  const s = store("one", "two");
  await mount(s);
  expect(await leave()).toBe(true);
  await click(button("one"));
  expect(await leave()).toBe(true); // opened, not changed
  await click(button("two"));
  expect(field().value).toBe("two"); // and another row opens
  await type("mine");
  for (const other of [button("one"), button(R.add)]) {
    await click(other);
    expect([field().value, held(), active()]).toEqual(["mine", T.memoryPage.finishFirst, field()]);
  }
  (active() as HTMLElement).blur();
  expect(await leave()).toBe(false);
  expect([active(), button(R.settings.save).disabled, writes(s)]).toEqual([field(), false, []]);
  await type("mine!");
  expect(held()).toBeUndefined();
  await esc(field()); // Esc and Cancel still drop the words
  expect(await leave()).toBe(true);

  await click(button(R.add));
  await type("   ");
  expect(await leave()).toBe(true);
  await type("new");
  expect(await leave()).toBe(false);
  await click(button(R.cancel));
  expect(await leave()).toBe(true);
});

test.each([
  ["a password", "rule_secret", "sample", R.settings.refused.secret],
  ["hidden characters", "rule_hidden", "sample", R.settings.refused.hidden],
  ["too long", undefined, "x".repeat(201), R.settings.tooLong(1)],
])("%s: another row or leaving keeps the reason said, focus goes back and Save stays off", async (_, kind, text, why) => {
  const s = store("one");
  await mount(s);
  await click(button(R.add));
  await type(text);
  if (kind) {
    s.fail.rule_create = kind;
    await click(button(R.settings.save));
  }
  (active() as HTMLElement).blur();
  await click(button("one"));
  expect([field().value, held(), active(), button(R.settings.save).disabled]).toEqual([text, why, field(), true]);
  expect($(".mem-panel .rule-err")!.getAttribute("role")).toBe("alert"); // said again for the press that did nothing
  (active() as HTMLElement).blur();
  expect(await leave()).toBe(false);
  expect([held(), active()]).toEqual([why, field()]);
  await type("short");
  expect(held()).toBeUndefined();
  await click(button("one"));
  expect(held()).toBe(T.memoryPage.finishFirst); // with no reason left, the line is back
});

test("leaving during a save waits for its answer", async () => {
  const s = store();
  await mount(s);
  for (const [fails, goes] of [[undefined, true], ["rule_not_saved", false]] as const) {
    await click(button(R.add));
    await type(`sample ${goes}`);
    let answer!: () => void;
    const gate = new Promise<void>((r) => (answer = r));
    const invoke = s.api.invoke;
    s.api.invoke = (async (...a: Parameters<Api["invoke"]>) => {
      if (a[0] === "rule_create") await gate;
      return invoke(...a);
    }) as Api["invoke"];
    s.fail.rule_create = fails;
    await click(button(R.settings.save));
    let said: boolean | undefined;
    const left = guard.current!().then((stay) => (said = !stay));
    await act(async () => {});
    expect(said).toBeUndefined();
    await act(async () => { answer(); await left; });
    expect(said).toBe(goes);
    s.api.invoke = invoke;
  }
});

test("a file that turns unreadable holds nobody: the field is not there to Save or Cancel", async () => {
  const s = store("one");
  await mount(s);
  await click(button(R.add));
  await type("sample");
  s.fail.rule_create = "rule_unreadable";
  await click(button(R.settings.save));
  expect(await leave()).toBe(true);
  await click(button(R.settings.tryAgain));
  expect(await leave()).toBe(false); // back on screen, so it keeps the page again
});

test("Undo keeps the order: two deleted rows in either order", async () => {
  for (const order of [[0, 1], [1, 0]]) {
    const s = store("one", "two", "three");
    await mount(s);
    for (const text of ["one", "two"]) {
      await click(button(text));
      await click(button(R.settings.delete));
    }
    const gone = () => [...host.querySelectorAll<HTMLElement>("[data-undo]")];
    const undos = gone();
    await click(undos[order[0]!]!);
    await click(gone()[0]!);
    expect([rows(), s.rules.map((r) => r.text)]).toEqual([["one", "two", "three"], ["one", "two", "three"]]);
    await act(async () => root!.unmount());
    host.remove();
  }
});

test("Undo keeps the order when the rule above went from a chat", async () => {
  for (const readFirst of [true, false]) {
    const s = store("one", "two", "three", "four");
    await mount(s);
    await click(button("three"));
    await click(button(R.settings.delete));
    s.rules = s.rules.filter((r) => r.text !== "two"); // the chat
    if (readFirst) {
      await click(button("one"));
      await type("first");
      await click(button(R.settings.save));
      expect(rows()).toEqual(["first", R.settings.deleted + R.undo, "four"]);
    }
    await click(button(R.undo));
    expect(s.rules.map((r) => r.text)).toEqual([readFirst ? "first" : "one", "three", "four"]);
    await act(async () => root!.unmount());
    host.remove();
  }
});

test("saved, deleted or undone but the list can't be read right after: focus goes to Try again", async () => {
  const s = store("one");
  await mount(s);
  const then = async (press: Element) => {
    s.fail.rule_list = "rule_unreadable";
    await click(press);
    expect(active()).toBe(button(R.settings.tryAgain));
    await click(button(R.settings.tryAgain));
  };
  await click(button(R.add));
  await type("two");
  await then(button(R.settings.save));
  await click(button("one"));
  await type("first");
  await then(button(R.settings.save));
  await click(button("first"));
  await then(button(R.settings.delete));
  expect(rows()).toEqual([R.settings.deleted + R.undo, "two"]);
});

test("a held Enter and the second click of a double click press nothing", async () => {
  const s = store("one", "two");
  await mount(s);
  await click(button("one"));
  const held = new KeyboardEvent("keydown", { key: "Enter", repeat: true, bubbles: true, cancelable: true });
  await act(async () => void button(R.settings.delete).dispatchEvent(held));
  expect(held.defaultPrevented).toBe(true);
  await click(button(R.settings.delete));
  const second = (el: Element) => act(async () => void el.dispatchEvent(new MouseEvent("click", { bubbles: true, cancelable: true, detail: 2 })));
  await second(button("two"));
  await second(button(R.undo));
  await second(button(R.add));
  expect([field(), writes(s).length]).toEqual([null, 1]);
});

test("a rule of the full length with a space at an end can be saved, as Rust trims before it counts", async () => {
  const s = store();
  await mount(s);
  await click(button(R.add));
  await type(` ${"a".repeat(200)} `);
  expect([$(".mem-panel .rule-err"), button(R.settings.save).disabled]).toEqual([null, false]);
  await type("a".repeat(201));
  expect(button(R.settings.save).disabled).toBe(true);
});

test("Try again waits while it reads", async () => {
  const s = store();
  s.fail.rule_list = "rule_unreadable";
  await mount(s);
  let answer!: () => void;
  const gate = new Promise<void>((r) => (answer = r));
  const invoke = s.api.invoke;
  s.api.invoke = (async (...a: Parameters<Api["invoke"]>) => {
    await gate;
    return invoke(...a);
  }) as Api["invoke"];
  await click(button(R.settings.tryAgain));
  expect(button(R.settings.tryAgain).getAttribute("aria-disabled")).toBe("true");
  await act(async () => answer());
  expect(host.textContent).toContain(R.settings.none);
});
