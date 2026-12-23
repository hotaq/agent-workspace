// S32 pins on the one-list Memory page: the switch of a memory's panel (docs/design/memory-simple).
// Sample text only; never the owner's chats.
import { describe, expect, test } from "vitest";
import { byBot, note, useMemoryPage } from "./memory.test.kit.tsx";

const { mount, q, button, press, row, host } = useMemoryPage();
const web = byBot("m2", "Run pnpm seed first.", { outside: true });
const sw = () => q<HTMLButtonElement>('[role="switch"]');

describe("the \"Read this first\" switch", () => {
  test("it is saved with Save, marks the row and can be turned off again", async () => {
    const m = await mount({ own: { all: [note("o1", "Reply in Thai.")] } });
    await press(row("Reply in Thai."));
    expect(sw()!.getAttribute("aria-checked")).toBe("false");
    await press(sw());
    expect(m.calls("memory_set_pinned")).toHaveLength(0);
    await press(button("Save"));
    expect(m.calls("memory_set_pinned")).toEqual([{ folder: null, id: "o1", pinned: true }]);
    expect(m.calls("memory_edit")).toHaveLength(0);
    expect(row("Reply in Thai.").querySelector(".pinmark")!.textContent).toBe("Read first");
    await press(row("Reply in Thai."));
    await press(sw());
    await press(button("Save"));
    expect(q(".pinmark")).toBeNull();
  });

  test("with 5 read first already, another can't be; a pinned one can still be turned off", async () => {
    const owner = ["One", "Two", "Three", "Four", "Five"].map((t, i) => note(`p${i}`, t, { pinned: true }));
    const m = await mount({ own: { all: [...owner, note("f", "Six")] } });
    await press(row("Six"));
    expect(sw()!.getAttribute("aria-disabled")).toBe("true");
    expect(host().textContent).toContain("5 memories are read first here already. Turn one off to use this.");
    await press(sw());
    expect(sw()!.getAttribute("aria-checked")).toBe("false");
    await press(button("Cancel"));
    await press(row("One"));
    expect(sw()!.getAttribute("aria-disabled")).toBeNull();
    expect(m.calls("memory_set_pinned")).toHaveLength(0);
  });

  test("when Rust says the limit is reached, the panel stays and a fixed line says why", async () => {
    await mount({ own: { all: [note("o1", "Reply in Thai.")] }, on: { memory_set_pinned: () => { throw { kind: "memory_pin_limit", message: "ignored" }; } } });
    await press(row("Reply in Thai."));
    await press(sw());
    await press(button("Save"));
    expect(host().textContent).toContain("5 memories are read first here already. Turn one off to use this.");
    expect(host().textContent).not.toContain("ignored");
    expect(q("textarea")).not.toBeNull();
  });

  test("when the memory file can't be read or written, it says so, for the switch of the panel and of a memory to check", async () => {
    const unreadable = () => { throw { kind: "memory_unsafe", message: "ignored" }; };
    const words = "The memory file can’t be used right now. Nothing was changed.";
    await mount({ model: { all: [byBot("m1", "Window seat."), { ...web, pinned: true }] }, on: { memory_set_pinned: unreadable } });
    await press(row("Window seat."));
    await press(sw());
    await press(button("Save"));
    expect(q(".mem-panel")!.textContent).toContain(words);
    await press(button("Cancel"));
    await press(row("Run pnpm seed"));
    await press(sw());
    expect(q(".mem-panel")!.textContent).toContain(words);
    expect(sw()!.getAttribute("aria-checked")).toBe("true");
  });
});

describe("a memory that waits for a check", () => {
  test("not pinned: there is no switch, so it can't be pinned before it is trusted", async () => {
    await mount({ model: { all: [web] } });
    await press(row("Run pnpm seed"));
    expect(sw()).toBeNull();
    expect(button("Save")).toBeNull();
  });

  test("pinned: it can be unpinned at once, and not pinned again; Keep as mine is no part of it", async () => {
    const m = await mount({ model: { all: [{ ...web, pinned: true }] } });
    await press(row("Run pnpm seed"));
    expect(q(".mem-panel .src")!.textContent).toContain("It is pinned, so new chats read it first.");
    expect(sw()!.getAttribute("aria-checked")).toBe("true");
    await press(sw());
    expect(m.calls("memory_set_pinned")).toEqual([{ folder: null, id: "m2", pinned: false }]);
    expect(sw()!.getAttribute("aria-checked")).toBe("false");
    expect(sw()!.getAttribute("aria-disabled")).toBe("true");
    expect(host().textContent).toContain("New chats no longer read it first. To turn this on again, trust it first.");
    await press(sw());
    expect(m.calls("memory_set_pinned")).toHaveLength(1);
    expect(m.calls("memory_keep_as_mine")).toHaveLength(0);
  });
});
