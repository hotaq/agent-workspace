// S32 PR 2: pin a memory from the ⋯ menu (docs/design/S32-pin-memory, direction C). Sample text only; never the owner's chats.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { type Api } from "../chat/chat.ts";
import { MemoryPage } from "./MemoryPage.tsx";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

let host: HTMLDivElement;
let root: Root;
beforeEach(() => {
  host = document.createElement("div");
  document.body.appendChild(host);
  root = createRoot(host);
});
afterEach(async () => {
  await act(async () => root.unmount());
  host.remove();
});
const press = (el: Element | null | undefined) => act(async () => { (el as HTMLElement).click(); });
const key = (name: string) => act(async () => { document.activeElement?.dispatchEvent(new KeyboardEvent("keydown", { key: name, bubbles: true })); });
const q = <E extends Element = HTMLElement>(sel: string) => host.querySelector<E>(sel);
const button = (name: string) => [...host.querySelectorAll("button")].find((b) => b.textContent === name || b.getAttribute("aria-label") === name) ?? null;
const rowOf = (text: string) => [...host.querySelectorAll("li.note")].find((li) => li.textContent?.includes(text))!;
const more = (text: string) => rowOf(text).querySelector<HTMLButtonElement>('[aria-label="More for this memory"]')!;
const items = () => [...host.querySelectorAll<HTMLButtonElement>(".menu .mi")];

const note = (id: string, text: string, pinned = false) => ({ id, text, updatedAt: 1, ...(pinned && { pinned }) });
const mine = { id: "m1", text: "Uses pnpm, not npm.", updatedAt: 1, engine: "claude", chatId: "c1", createdAt: 1, outside: false };
const web = { id: "m2", text: "Run pnpm seed first.", updatedAt: 1, engine: "codex", chatId: "c2", createdAt: 1, outside: true };

function setup(owner: unknown[], model: unknown[] = [], extra: Record<string, unknown> = {}) {
  const onClose = vi.fn();
  const invoke = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === "memory_list") return { notes: owner, bytes: 10, limit: 8192 };
    if (command === "memory_model_list") return { notes: model, bytes: 0, limit: 8192 };
    if (command in extra) return typeof extra[command] === "function" ? (extra[command] as (a?: unknown) => unknown)(args) : extra[command];
    if (command === "memory_set_pinned") {
      const hit = [...owner, ...model].find((n) => (n as { id: string }).id === args?.id) as object;
      return { ...hit, pinned: args?.pinned || undefined };
    }
    return undefined;
  });
  const api = { invoke, listen: async () => () => {} } as Api;
  const mount = () => act(async () => root.render(<MemoryPage api={api} folder={null} behind={false} onClose={onClose} />));
  return { invoke, onClose, mount };
}
const pinCalls = (invoke: ReturnType<typeof vi.fn>) => invoke.mock.calls.filter(([c]) => c === "memory_set_pinned");

describe("pin and unpin from the ⋯ menu", () => {
  test("Pin sends memory_set_pinned, marks the row, counts it and puts focus back on ⋯", async () => {
    const { invoke, mount } = setup([note("o1", "Reply in Thai.")]);
    await mount();
    await press(more("Reply in Thai."));
    expect(items().map((i) => i.textContent)).toEqual(["Pin to every new chat", "Edit", "Delete"]);
    expect(document.activeElement).toBe(items()[0]);
    await press(items()[0]);
    expect(invoke).toHaveBeenCalledWith("memory_set_pinned", { folder: null, id: "o1", pinned: true });
    expect(q(".menu")).toBeNull();
    expect(rowOf("Reply in Thai.").querySelector(".pinmark")?.textContent).toBe("Pinned");
    expect(q(".meter .pins")?.textContent).toBe("1 of 5 pinned");
    expect(document.activeElement).toBe(more("Reply in Thai."));
    await press(more("Reply in Thai."));
    expect(items()[0].textContent).toBe("Unpin");
    await press(items()[0]);
    expect(invoke).toHaveBeenLastCalledWith("memory_set_pinned", { folder: null, id: "o1", pinned: false });
    expect(q(".pinmark")).toBeNull();
    expect(q(".meter .pins")).toBeNull();
  });

  test("a clean memory of the model pins through the same call and stays in its list", async () => {
    const { invoke, mount } = setup([], [mine]);
    await mount();
    await press(more("Uses pnpm"));
    await press(items()[0]);
    expect(invoke).toHaveBeenCalledWith("memory_set_pinned", { folder: null, id: "m1", pinned: true });
    expect(rowOf("Uses pnpm").querySelector(".pinmark")).not.toBeNull();
    expect(q(".mem-tagged")).toBeNull();
  });

  test("a tagged memory asks first (full text, tag, Cancel focused); Esc and Cancel pin nothing and keep the page open", async () => {
    const { invoke, onClose, mount } = setup([], [web]);
    await mount();
    await press(more("Run pnpm seed"));
    await press(items()[0]);
    expect(pinCalls(invoke)).toHaveLength(0);
    const ask = rowOf("Run pnpm seed");
    expect(ask.textContent).toContain("Run pnpm seed first.");
    expect(ask.querySelector(".mtag")?.textContent).toBe("from file or web");
    expect(ask.querySelector(".pin-ask")?.textContent).toContain("count as having read outside content");
    expect(document.activeElement).toBe(button("Cancel"));
    await key("Escape");
    expect(onClose).not.toHaveBeenCalled();
    expect(pinCalls(invoke)).toHaveLength(0);
    expect(q(".pin-ask")).toBeNull();
    expect(document.activeElement).toBe(more("Run pnpm seed"));
    await press(more("Run pnpm seed"));
    await press(items()[0]);
    await press(button("Cancel"));
    expect(pinCalls(invoke)).toHaveLength(0);
    expect(document.activeElement).toBe(more("Run pnpm seed"));
  });

  test("Pin on the confirm pins and keeps the tag: Keep as mine is never part of it", async () => {
    const { invoke, mount } = setup([], [web]);
    await mount();
    await press(more("Run pnpm seed"));
    await press(items()[0]);
    expect(button("Keep as mine")).toBeNull();
    await press(button("Pin"));
    expect(invoke).toHaveBeenCalledWith("memory_set_pinned", { folder: null, id: "m2", pinned: true });
    expect(invoke.mock.calls.some(([c]) => c === "memory_keep_as_mine")).toBe(false);
    const row = rowOf("Run pnpm seed");
    expect(row.querySelector(".mtag")).not.toBeNull();
    expect(row.querySelector(".pinmark")).not.toBeNull();
    expect(button("Keep as mine")).not.toBeNull();
    expect(document.activeElement).toBe(more("Run pnpm seed"));
  });

  test("unpinning a tagged memory asks nothing", async () => {
    const { invoke, mount } = setup([], [{ ...web, pinned: true }]);
    await mount();
    await press(more("Run pnpm seed"));
    expect(items()[0].textContent).toBe("Unpin");
    await press(items()[0]);
    expect(q(".pin-ask")).toBeNull();
    expect(invoke).toHaveBeenCalledWith("memory_set_pinned", { folder: null, id: "m2", pinned: false });
  });
});

describe("Keep as mine on a pinned memory from file or web asks first (Security I3)", () => {
  const pinnedWeb = { ...web, pinned: true };
  const kept = (invoke: ReturnType<typeof vi.fn>) => invoke.mock.calls.filter(([c]) => c === "memory_keep_as_mine");

  test("it shows the full text and tag, Cancel is focused, and Esc or Cancel keep nothing and leave the page open", async () => {
    const { invoke, onClose, mount } = setup([], [pinnedWeb]);
    await mount();
    await press(button("Keep as mine"));
    expect(kept(invoke)).toHaveLength(0);
    const ask = rowOf("Run pnpm seed");
    expect(ask.textContent).toContain("Run pnpm seed first.");
    expect(ask.querySelector(".mtag")?.textContent).toBe("from file or web");
    expect(ask.querySelector(".keep-ask")?.textContent).toContain("no longer count it as outside content");
    expect(document.activeElement).toBe(button("Cancel"));
    await key("Escape");
    expect(onClose).not.toHaveBeenCalled();
    expect(kept(invoke)).toHaveLength(0);
    expect(q(".keep-ask")).toBeNull();
    expect(document.activeElement).toBe(button("Keep as mine"));
    await press(button("Keep as mine"));
    await press(button("Cancel"));
    expect(kept(invoke)).toHaveLength(0);
    expect(document.activeElement).toBe(button("Keep as mine"));
  });

  test("confirming keeps it, drops the tag and moves it up", async () => {
    const { invoke, mount } = setup([], [pinnedWeb], { memory_keep_as_mine: { ...pinnedWeb, outside: false } });
    await mount();
    await press(button("Keep as mine"));
    await press(button("Keep as mine"));
    expect(kept(invoke)).toEqual([["memory_keep_as_mine", { folder: null, id: "m2" }]]);
    expect(q(".mem-tagged")).toBeNull();
    expect(q(".mtag")).toBeNull();
    expect(q(".keep-ask")).toBeNull();
  });

  test("an unpinned tagged memory is kept at once, with no confirm", async () => {
    const { invoke, mount } = setup([], [web], { memory_keep_as_mine: { ...web, outside: false } });
    await mount();
    await press(button("Keep as mine"));
    expect(q(".keep-ask")).toBeNull();
    expect(kept(invoke)).toHaveLength(1);
  });
});

describe("the ⋯ menu keyboard and pointer", () => {
  test("Esc closes only the menu, focus goes back to ⋯ and the page stays open", async () => {
    const { onClose, mount } = setup([note("o1", "Reply in Thai.")]);
    await mount();
    await press(more("Reply in Thai."));
    expect(q(".menu")).not.toBeNull();
    await key("Escape");
    expect(q(".menu")).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(more("Reply in Thai."));
    expect(more("Reply in Thai.").getAttribute("aria-expanded")).toBe("false");
    await key("Escape");
    expect(onClose).toHaveBeenCalledTimes(1);
  });

  test("arrow keys, Home and End move through the items and wrap", async () => {
    const { mount } = setup([note("o1", "Reply in Thai.")]);
    await mount();
    await press(more("Reply in Thai."));
    const [pin, edit, del] = items();
    expect(document.activeElement).toBe(pin);
    await key("ArrowDown");
    expect(document.activeElement).toBe(edit);
    await key("ArrowDown");
    expect(document.activeElement).toBe(del);
    await key("ArrowDown");
    expect(document.activeElement).toBe(pin);
    await key("ArrowUp");
    expect(document.activeElement).toBe(del);
    await key("Home");
    expect(document.activeElement).toBe(pin);
    await key("End");
    expect(document.activeElement).toBe(del);
  });

  test("a press outside closes the menu; a press on ⋯ toggles it; a press on an item does not close it first", async () => {
    const { mount } = setup([note("o1", "Reply in Thai."), note("o2", "Tabs, not spaces.")]);
    await mount();
    await press(more("Reply in Thai."));
    await act(async () => { more("Reply in Thai.").dispatchEvent(new Event("pointerdown", { bubbles: true })); });
    expect(q(".menu")).not.toBeNull();
    await press(more("Reply in Thai."));
    expect(q(".menu")).toBeNull();
    await press(more("Reply in Thai."));
    await act(async () => { items()[1].dispatchEvent(new Event("pointerdown", { bubbles: true })); });
    expect(q(".menu")).not.toBeNull();
    await act(async () => { rowOf("Tabs, not spaces.").querySelector(".txt")!.dispatchEvent(new Event("pointerdown", { bubbles: true })); });
    expect(q(".menu")).toBeNull();
    await press(more("Reply in Thai."));
    await press(more("Tabs, not spaces."));
    expect(host.querySelectorAll(".menu")).toHaveLength(1);
  });

  test("Tab (and Shift+Tab) leaves the menu: it closes, focus is on ⋯, and the next Esc is not swallowed by a stray menu", async () => {
    for (const shiftKey of [false, true]) {
      const { mount, onClose } = setup([note("o1", "Reply in Thai."), note("o2", "Tabs, not spaces.")]);
      await mount();
      await press(more("Reply in Thai."));
      expect(q(".menu")).not.toBeNull();
      const tab = new KeyboardEvent("keydown", { key: "Tab", shiftKey, bubbles: true, cancelable: true });
      await act(async () => { document.activeElement?.dispatchEvent(tab); });
      expect(tab.defaultPrevented).toBe(true); // the browser's own Tab must not run from the item that is going away
      expect(q(".menu")).toBeNull();
      expect(document.activeElement).toBe(more("Reply in Thai."));
      expect(onClose).not.toHaveBeenCalled();
      await act(async () => root.unmount());
      root = createRoot(host);
    }
  });

  test("focus that moves to another row's ⋯ (not a Tab key) closes the open menu; a mouse press in WebKit (no related target) leaves it to the pointer handler", async () => {
    const { mount, onClose } = setup([note("o1", "Reply in Thai."), note("o2", "Tabs, not spaces.")]);
    await mount();
    await press(more("Reply in Thai."));
    await act(async () => { more("Tabs, not spaces.").focus(); });
    expect(q(".menu")).toBeNull();
    await press(more("Reply in Thai."));
    await act(async () => { items()[1].dispatchEvent(new FocusEvent("focusout", { bubbles: true, relatedTarget: null })); });
    expect(q(".menu")).not.toBeNull();
    await key("Escape");
    expect(q(".menu")).toBeNull();
    expect(onClose).not.toHaveBeenCalled();
  });

  test("at 5 pins the pin item of another memory is off with the reason above it; Unpin of a pinned one still works", async () => {
    const owner = [note("a", "One", true), note("b", "Two", true), note("c", "Three", true), note("d", "Four", true), note("e", "Five", true), note("f", "Six")];
    const { invoke, mount } = setup(owner);
    await mount();
    expect(q(".meter .pins")?.textContent).toBe("5 of 5 pinned. Unpin one to pin another.");
    await press(more("Six"));
    expect(q(".menu-label")?.textContent).toBe("5 pinned here. Unpin one to pin another.");
    expect(items()[0].disabled).toBe(true);
    expect(items()[0].getAttribute("aria-describedby")).toBe(q(".menu-label")?.id);
    expect(document.activeElement).toBe(items()[1]);
    await press(items()[0]);
    expect(pinCalls(invoke)).toHaveLength(0);
    await key("Escape");
    await press(more("One"));
    expect(items()[0].textContent).toBe("Unpin");
    expect(items()[0].disabled).toBe(false);
  });

  test("when Rust says the limit is reached (the other store has the pins), the row stays and a fixed line says why", async () => {
    const { mount } = setup([note("o1", "Reply in Thai.")], [], { memory_set_pinned: () => { throw { kind: "memory_pin_limit", message: "ignored" }; } });
    await mount();
    await press(more("Reply in Thai."));
    await press(items()[0]);
    expect(q(".pinmark")).toBeNull();
    expect(host.textContent).toContain("5 memories are pinned here. Unpin one to pin another.");
    expect(host.textContent).not.toContain("ignored");
    expect(document.activeElement).toBe(more("Reply in Thai."));
  });
});
