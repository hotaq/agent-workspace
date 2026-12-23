// The Memory page as one list (docs/design/memory-simple). Sample text only; never the owner's chats.
import { act } from "react";
import { createRoot } from "react-dom/client";
import { describe, expect, test, vi } from "vitest";
import type { Api } from "../chat/chat.ts";
import { click, dom, fakeHub, key as hubKey, mountShell, row as chatRow, send, setNarrow, shell, type Hub, useHarness } from "../../lib/test/chat-harness.tsx";
import { folderNames, MemoryPage } from "./MemoryPage.tsx";
import { bot, byBot, type Fake, note, scopeOf, useMemoryPage } from "./memory.test.kit.tsx";

useHarness();

const none = { notes: [], bytes: 0, limit: 8192 };
/** The window's page asks for folders, then both stores of "every bot" (`bot_list` is left waiting) */
async function answerPage(hub: Hub, own: unknown[] = []) {
  await hub.resolve("memory_folders", undefined, { folders: [], unreadable: 0, hidden: 0, failed: [] });
  await hub.resolve("memory_list", undefined, { ...none, notes: own });
  await hub.resolve("memory_model_list", undefined, none);
}
/** A window with the bot list answered, so the page knows who the bots are */
async function withBots() {
  const hub = fakeHub(true);
  const host = await mountShell(hub);
  await hub.resolve("bot_list", undefined, { bots: [], pins: [], hidden: 0, broken: [], partial: false });
  await hub.resolve("chat_list");
  await hub.resolve("chat_new", undefined, { chat: "made" });
  return { hub, host, ...dom(host) };
}

test("Memory waits for a delete before listing again after close and reopen", async () => {
  const { $, hub } = await withBots();
  await click($(".memory-entry"));
  await answerPage(hub, [note("local", "Deleted memory sample")]);
  await click($(".mem-row"));
  await click([...document.querySelectorAll("button")].find((b) => b.textContent === "Delete")!);
  await click($(".memory-close"));
  await click($(".memory-entry"));
  expect(hub.count("memory_list")).toBe(1);
  expect(hub.count("memory_folders")).toBe(1);

  await hub.resolve("memory_delete");
  await answerPage(hub);
  expect($(".pane.mem")!.textContent).toContain("Nothing yet. Tell any bot what to remember");
  expect($(".pane.mem")!.textContent).not.toContain("Deleted memory sample");
  expect($(".mem-gone")).toBeNull();
});

test("the narrow chat header receives focus after closing Memory and then the drawer", async () => {
  setNarrow(true);
  const { $, hub } = await shell();
  await click($(".list-toggle"));
  await click($(".memory-entry"));
  await click($(".memory-close"));
  const memory = $(".memory-entry")!;
  expect(document.activeElement).toBe(memory);
  await hubKey(memory, { key: "Escape" });
  expect($("nav.chats")).toBeNull();
  expect(document.activeElement).toBe($(".list-toggle"));
  expect(hub.count("memory_add")).toBe(0);
});

test("a reply that ends behind Memory is unread until the chat is displayed again", async () => {
  const { $, hub, rowOf, boxOf, marks } = await shell([chatRow("a")]);
  await click(rowOf("a"));
  await hub.resolve("chat_open", "a");
  await send(boxOf("a"), "Sample question");
  await click($(".memory-entry"));
  await hub.resolve("chat_send", "a", "Sample answer");
  expect($(".bot-row")!.getAttribute("data-unread")).toBe("true"); // the Default row: the chats are covered by Memory
  await click($(".memory-close"));
  expect(marks()).toEqual([]);
  expect($(".bot-row")!.hasAttribute("data-unread")).toBe(false);
});

test("the preview shows each owner file's state and never the text of a Claude file it doesn't send", async () => {
  const sample = "Sample line\n@docs/sample.md";
  const file = (state: string, over: Record<string, unknown> = {}) => ({ name: "CLAUDE.md", state, text: null, cut: false, ...over });
  const cases: [Record<string, unknown>, string][] = [
    [file("missing"), "There’s no file here, so nothing from it is sent."],
    [file("empty"), "The file is empty, so nothing from it is sent."],
    [file("link"), "Not sent: it’s a symbolic link."],
    [file("permissions"), "Not sent: its permissions let other users change it."],
    [file("unreadable"), "Not sent: Thoth couldn’t read it."],
    [file("too_long"), "Not sent: it’s longer than 32 KiB."],
    [file("secret"), "Not sent: it looks like it holds a key or password."],
    [file("sent", { text: sample }), "Sent to Claude in every new chat."],
  ];
  for (const [claudeFile, line] of cases) {
    const sent = claudeFile.state === "sent";
    const preview = { notes: "", codexFile: { name: "AGENTS.md", state: "link", text: null, cut: false }, codexDir: "/opt/sample/codex-home", claudeFile };
    const invoke = vi.fn(async (command: string) =>
      command === "memory_preview" ? preview : command === "memory_folders" ? { folders: [], unreadable: 0, hidden: 0, failed: [] } : none);
    const host = document.createElement("div");
    document.body.appendChild(host);
    const root = createRoot(host);
    try {
      await act(async () => root.render(<MemoryPage api={{ invoke, listen: async () => () => {} } as Api} folder={null} bots={[]}
        reload={async () => {}} guard={{ current: null }} behind={false} onClose={() => {}} />));
      const sees = host.querySelector<HTMLDetailsElement>("details.sees")!;
      await act(async () => { sees.open = true; sees.dispatchEvent(new Event("toggle")); });
      const text = sees.textContent ?? "";
      expect(text).toContain(line);
      expect(text).toContain("Can’t be shown here (symbolic link). Codex may still read it.");
      expect(text, "the heading names the folder that was read").toContain("Your Codex file /opt/sample/codex-home/AGENTS.md");
      expect(text).not.toContain("~/.codex/AGENTS.md");
      expect(text.includes("Sample line"), line).toBe(sent);
      expect(text.includes("Lines starting with @"), line).toBe(sent);
      expect(sees.querySelector(".mem-file-line.warn") !== null, line).toBe(line.startsWith("Not sent"));
    } finally {
      await act(async () => root.unmount());
      host.remove();
    }
  }
});

test("two folders of one name show the folders above, never a path", () => {
  expect([...folderNames(["/sample/one/app", "/sample/two/app", "/sample/notes"]).values()])
    .toEqual(["app folder in one", "app folder in two", "notes folder"]);
});

describe("the one list", () => {
  const page = useMemoryPage();
  const { mount, q, all, button, press, key, type, choose, row, group, headings, host } = page;
  const DEMO = "/sample/demo-app";
  const BOTS = [bot("rev", "Review"), bot("trip", "Trip planner")];
  const filled: Fake = {
    own: { all: [note("o1", "Reply in Thai.")], "bot:rev": [note("r1", "Be strict.")] },
    model: { [`folder:${DEMO}`]: [byBot("f1", "Uses pnpm.")] },
    folders: { folders: [DEMO] },
  };

  test("each scope is asked once, and a row is written to its own group and store", async () => {
    const m = await mount(filled, { bots: BOTS, folder: DEMO });
    await m.rerender();
    for (const command of ["memory_list", "memory_model_list"]) {
      expect(m.calls(command).map((a) => scopeOf(a!))).toEqual(["all", "bot:rev", "bot:trip", `folder:${DEMO}`]);
    }
    expect(m.calls("memory_folders")).toHaveLength(1);
    expect(headings()).toEqual(["Every bot uses this", "Only Review uses this", "Any bot in the demo-app folder uses this"]);
    expect(group("bot:rev")!.textContent).toContain("Be strict.");
    await press(row("Uses pnpm."));
    await type("Uses pnpm 9.");
    await press(button("Save"));
    expect(m.calls("memory_model_edit")).toEqual([{ folder: DEMO, id: "f1", text: "Uses pnpm 9." }]);
    await press(row("Be strict."));
    await type("Be kind.");
    await press(button("Save"));
    expect(m.calls("memory_edit")).toEqual([{ bot: "rev", id: "r1", text: "Be kind." }]);
    expect(document.activeElement).toBe(row("Be kind."));
  });

  test("a store that fails shows what the other has, and never \"Nothing yet\"", async () => {
    let fail = true;
    await mount({ on: { memory_model_list: () => { if (fail) throw { kind: "internal" }; return none; } } });
    expect(host().textContent).toContain("Couldn’t load everything here.");
    expect(host().textContent).not.toContain("Nothing yet");
    fail = false;
    await press(button("Try again"));
    expect(host().textContent).toContain("Nothing yet. Tell any bot what to remember");
    expect(document.activeElement, "never the page itself").not.toBe(document.body);
  });

  test("no \"Nothing yet\" while a list is still on its way", async () => {
    const slow = Promise.withResolvers<unknown>();
    await mount({ on: { memory_model_list: () => slow.promise } });
    expect(host().textContent).toContain("Loading memories…");
    expect(host().textContent).not.toContain("Nothing yet");
    await act(async () => slow.resolve(none));
    expect(host().textContent).toContain("Nothing yet. Tell any bot what to remember");
  });

  for (const [kind, props] of [["bot_unsafe", {}], ["memory_unsafe", { unsafe: "/sample/home/memory.json" }]] as const) {
    test(`a refused file (${kind}) shows its name and no path`, async () => {
      const file = kind === "bot_unsafe" ? "bots.json" : "memory.json";
      await mount(kind === "bot_unsafe" ? { on: { memory_list: () => { throw { kind, path: `/sample/home/${file}` }; } } } : {}, props);
      expect(host().textContent).toContain(`The file is ${file}. No memories were deleted.`);
      expect(host().innerHTML).not.toContain("/sample/home");
      expect(button("Add a memory")).toBeNull();
      expect(host().textContent).not.toContain("Nothing yet");
    });
  }

  test("Try again keeps the lists of the bots that came back while it ran (I90)", async () => {
    let back!: () => void;
    let folders: (() => void) | null = null;
    let slow = false;
    const answer = { folders: [], unreadable: 0, hidden: 0, failed: [] };
    const m = await mount({
      model: { "bot:trip": [byBot("m1", "Window seat.")] },
      on: { memory_folders: () => slow ? new Promise((done) => { folders = () => done(answer); }) : answer },
    }, { unsafe: "/sample/home/bots.json", reload: () => new Promise<void>((done) => { back = done; }) });
    slow = true;
    await press(button("Try again"));
    await m.rerender({ unsafe: undefined, bots: [bot("trip", "Trip planner")] });
    await act(async () => back());
    await act(async () => folders!());
    expect(group("bot:trip")?.textContent).toContain("Window seat.");
    expect(q(".col")!.textContent).not.toContain("Nothing yet");
  });

  test("Try again also reads again a bot that had left with the refused file (I90)", async () => {
    let broken = true;
    const m = await mount({
      model: { "bot:trip": [byBot("m1", "Window seat.")] },
      on: { memory_list: () => {
        if (broken) throw { kind: "bot_unsafe", path: "/sample/home/bots.json" };
        return { notes: [], bytes: 0, limit: 8192 };
      } },
    }, { bots: [bot("trip", "Trip planner")] });
    await m.rerender({ bots: [] });
    broken = false;
    await press(button("Try again"));
    await m.rerender({ bots: [bot("trip", "Trip planner")] });
    expect(group("bot:trip")?.textContent).toContain("Window seat.");
  });

  test("Try again after the bot list failed shows the bots' memories, not an endless wait (I90)", async () => {
    const m = await mount({ model: { "bot:trip": [byBot("m1", "Window seat.")] } }, { bots: null, botsFailed: true });
    await press(button("Try again"));
    await m.rerender({ bots: [bot("trip", "Trip planner")], botsFailed: false });
    expect(group("bot:trip")?.textContent).toContain("Window seat.");
  });

  test("the sidebar's Try again: the page reads again what the refused file held back (I90)", async () => {
    let broken = true;
    const m = await mount({
      model: { "bot:trip": [byBot("m1", "Window seat.")] },
      on: { memory_list: () => {
        if (broken) throw { kind: "bot_unsafe", path: "/sample/home/bots.json" };
        return { notes: [], bytes: 0, limit: 8192 };
      } },
    }, { unsafe: "/sample/home/bots.json", bots: [] });
    expect(host().textContent).toContain("The file is bots.json.");
    broken = false;
    // the sidebar read the bots again: only the props change, the page's own button was not pressed
    await m.rerender({ unsafe: undefined, bots: [bot("trip", "Trip planner")] });
    expect(host().textContent).not.toContain("The file is bots.json.");
    expect(group("bot:trip")?.textContent).toContain("Window seat.");
  });

  for (const closer of ["Cancel", "Save", "Delete"]) {
    test(`a double click on ${closer}, which closes the panel, keeps the focus where the first click put it`, async () => {
      await mount({ own: { all: [note("a1", "Use metric units."), note("a2", "Reply in Thai.")] } });
      await press(row("Use metric units."));
      if (closer === "Save") await type("Use metres.");
      await act(async () => { button(closer)!.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 })); });
      expect(q("[data-panel]")).toBeNull();
      // the second press lands on whatever is there now
      const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true, detail: 2 });
      await act(async () => { q(".col")!.dispatchEvent(down); });
      expect(down.defaultPrevented).toBe(true);
      // and a later double click on plain text selects it as usual
      await act(async () => { q(".mem-head h2")!.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 })); });
      const later = new MouseEvent("mousedown", { bubbles: true, cancelable: true, detail: 2 });
      await act(async () => { q(".col")!.dispatchEvent(later); });
      expect(later.defaultPrevented).toBe(false);
    });
  }

  // the button is gone before the lists are, and the bots' lists can be the last to answer
  for (const [name, props, cleared] of [
    ["an unreadable file", { unsafe: "/sample/home/bots.json", bots: [] }, { unsafe: undefined }],
    ["memories that didn't load", { bots: null, botsFailed: true }, { botsFailed: false }],
  ] as const) {
    test(`Try again after ${name}: focus goes to the first row, never the page`, async () => {
      let answer!: () => void;
      let back!: () => void;
      const slow = new Promise<void>((done) => { answer = done; });
      const m = await mount({ on: { memory_model_list: async (a) => {
        if (a.bot) await slow;
        return { notes: a.bot ? [byBot("m1", "Window seat.")] : [], bytes: 0, limit: 8192 };
      } } }, { ...props, bots: props.bots && [], reload: () => new Promise<void>((done) => { back = done; }) });
      button("Try again")!.focus();
      await press(button("Try again"));
      await m.rerender({ ...cleared, bots: [bot("trip", "Trip planner")] });
      await act(async () => back());
      expect(document.activeElement).not.toBe(document.body);
      await act(async () => answer());
      expect(document.activeElement).toBe(row("Window seat."));
    });
  }

  test("Cancel on a memory that was already deleted: focus never falls to the page", async () => {
    let there = true;
    await mount({
      own: { all: [note("a1", "Use metric units.")] },
      on: {
        memory_model_list: (a) => ({ notes: a.bot && there ? [byBot("m1", "Window seat.")] : [], bytes: 0, limit: 8192 }),
        memory_model_edit: () => { there = false; throw { kind: "memory_not_found", message: "" }; },
      },
    }, { bots: [bot("trip", "Trip planner")] });
    await press(row("Window seat."));
    await type("Aisle seat.");
    await press(button("Save"));
    button("Cancel")!.focus();
    await press(button("Cancel"));
    expect(row("Window seat.")).toBeUndefined();
    expect(document.activeElement).toBe(row("Use metric units."));
  });

  test("a bot Rust refuses but that stays listed says it couldn't load, never \"Nothing yet\" (I91)", async () => {
    let back!: () => void;
    let refused = true;
    await mount({
      model: { "bot:trip": [byBot("m1", "Window seat.")] },
      on: { memory_list: (a) => {
        if (a.bot && refused) throw { kind: "memory_not_allowed", message: "" };
        return { notes: [], bytes: 0, limit: 8192 };
      } },
    }, { bots: [bot("trip", "Trip planner")], reload: () => new Promise<void>((done) => { back = done; }) });
    // while the bots are being asked again
    expect(q(".col")!.textContent).not.toContain("Nothing yet");
    await act(async () => back());
    expect(group("bot:trip")?.textContent).toContain("Couldn’t load everything here.");
    refused = false;
    await press(button("Try again"));
    expect(group("bot:trip")?.textContent).toContain("Window seat.");
    expect(group("bot:trip")?.textContent).not.toContain("Couldn’t load");
  });

  const gone = () => { throw { kind: "memory_not_found", message: "" }; };
  const refused = () => { throw { kind: "bot_unsafe", path: "/sample/home/bots.json" }; };
  for (const [name, fake, text, act_, lands] of [
    ["Save", { own: { all: [note("n1", "Uses pnpm")] }, on: { memory_edit: gone } }, "Uses pnpm", "Save", "Cancel"],
    ["Delete", { own: { all: [note("n1", "Uses pnpm")] }, on: { memory_delete: gone } }, "Uses pnpm", "Delete", "Cancel"],
    ["Trust it", { model: { all: [byBot("m1", "Run seed.", { outside: true })] }, on: { memory_keep_as_mine: gone } }, "Run seed.", "Trust it", "Cancel"],
    ["Trust it on a refused file", { model: { all: [byBot("m1", "Run seed.", { outside: true })] }, on: { memory_keep_as_mine: refused } }, "Run seed.", "Trust it", "Try again"],
  ] as [string, Fake, string, string, string][]) {
    test(`focus never falls to the page when ${name} fails and its button goes`, async () => {
      await mount(fake);
      await press(row(text));
      if (act_ === "Save") await type("Uses bun");
      button(act_)!.focus();
      await press(button(act_));
      expect(document.activeElement).toBe(button(lands));
    });
  }

  test("a bot's memory gone at Delete: only Cancel is left, it has focus and closes the panel", async () => {
    await mount({ model: { all: [byBot("m1", "Run seed.")] }, on: { memory_model_delete: gone } });
    await press(row("Run seed."));
    await press(button("Delete"));
    button("Delete")!.focus();
    await press(button("Delete"));
    expect(button("Delete")).toBeNull();
    expect(document.activeElement).toBe(button("Cancel"));
    await press(button("Cancel"));
    expect(q("[data-panel]")).toBeNull();
  });

  test("a mouse click in a panel leaves focus on the button, so Esc still works (WebKit focuses none)", async () => {
    await mount({ own: { all: [note("n1", "Uses pnpm")] } });
    await press(row("Uses pnpm"));
    const sw = q<HTMLButtonElement>('[role="switch"]')!;
    await act(async () => { sw.dispatchEvent(new MouseEvent("click", { bubbles: true, detail: 1 })); });
    expect(document.activeElement).toBe(sw);
  });

  test("a failed save keeps the words, and Save again works", async () => {
    let fail = true;
    const m = await mount({ on: { memory_add: (a) => { if (fail) throw { kind: "internal" }; return note("new", a.text!); } } });
    await press(button("Add a memory"));
    await type("Tabs, not spaces.");
    await press(button("Save"));
    expect(q('[role="alert"]')!.textContent).toBe("Couldn’t save this. Your words are still here.");
    expect(q<HTMLTextAreaElement>("textarea")!.value).toBe("Tabs, not spaces.");
    fail = false;
    await press(button("Save"));
    expect(m.calls("memory_add").at(-1)).toEqual({ folder: null, text: "Tabs, not spaces." });
    expect(document.activeElement).toBe(row("Tabs, not spaces."));
  });

  test("a changed draft survives another row and a request to leave", async () => {
    const m = await mount({ own: { all: [note("a", "One."), note("b", "Two.")] } });
    await press(row("One."));
    await type("One, changed.");
    await press(row("Two."));
    expect(q('[role="alert"]')!.textContent).toBe("Save or cancel this one first.");
    expect(q<HTMLTextAreaElement>("textarea")!.value).toBe("One, changed.");
    expect(document.activeElement).toBe(q("textarea"));
    let left: boolean | undefined;
    await act(async () => { left = await m.guard.current!(); });
    expect(left).toBe(false);
    await press(button("Cancel"));
    await act(async () => { left = await m.guard.current!(); });
    expect(left).toBe(true);
    expect(m.calls("memory_edit")).toHaveLength(0);
  });

  // A save draws the row and focuses it in one commit; passive effects run later. Esc lands in between here, every time
  for (const [way, begin] of [["a changed", () => press(row("One."))], ["a new", () => press(button("Add a memory"))]] as const) {
    test(`Esc in the frame that saves ${way} memory leaves the page`, async () => {
      const left: Promise<boolean>[] = [];
      const m = await mount({ own: { all: [note("a", "One.")] } }, { onClose: () => { left.push(m.guard.current!()); } });
      await begin();
      await type("Two.");
      host().addEventListener("focusin", (event) => {
        const at = event.target as Element;
        if (at.matches(".mem-row")) at.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true }));
      });
      await key("Enter");
      expect(left).toHaveLength(1);
      expect(await left[0]).toBe(true);
    });
  }

  test("a bot with no memories can be chosen in Add, and its group appears after Save", async () => {
    const m = await mount(filled, { bots: BOTS, folder: DEMO });
    expect(group("bot:trip")).toBeNull();
    await press(button("Add a memory"));
    expect(all("option").map((o) => o.textContent)).toEqual(["For every bot", "Only for Review", "Only for Trip planner", "For any bot in the demo-app folder"]);
    await choose("bot:trip");
    await type("Window seats.");
    await press(button("Save"));
    expect(m.calls("memory_add")).toEqual([{ bot: "trip", text: "Window seats." }]);
    expect(group("bot:trip")!.textContent).toContain("Window seats.");
  });

  test("focus: Add, Change, Cancel, Esc, delete of your own with Undo", async () => {
    const m = await mount({ own: { all: [note("a", "One."), note("b", "Two.")] } });
    expect(document.activeElement).toBe(button("Close Memory"));
    await press(button("Add a memory"));
    expect(document.activeElement).toBe(q("textarea"));
    await key("Escape");
    expect(document.activeElement).toBe(button("Add a memory"));
    await press(row("One."));
    expect(document.activeElement).toBe(q("textarea"));
    await press(button("Cancel"));
    expect(document.activeElement).toBe(row("One."));
    await press(row("Two."));
    await press(button("Delete"));
    expect(m.calls("memory_delete")).toEqual([{ folder: null, id: "b" }]);
    expect(document.activeElement).toBe(button("Undo"));
    expect(q(".mem-gone")!.textContent).toBe("Memory deleted.Undo");
    await press(button("Undo"));
    expect(m.calls("memory_restore")).toEqual([{ folder: null, text: "Two.", at: 1 }]);
    expect(document.activeElement).toBe(row("Two."));
    expect(m.onClose).not.toHaveBeenCalled();
    await key("Escape");
    expect(m.onClose).toHaveBeenCalledTimes(1);
  });

  test("Enter saves, but not the Enter that confirms composed text", async () => {
    const m = await mount({ own: { all: [note("a", "One.")] } });
    await press(row("One."));
    await type("สวัสดี");
    await key("Enter", { isComposing: true });
    await key("Enter", { keyCode: 229 });
    await key("Escape", { isComposing: true });
    expect(m.calls("memory_edit")).toHaveLength(0);
    expect(q("textarea")).not.toBeNull();
    await key("Enter");
    expect(m.calls("memory_edit")).toEqual([{ folder: null, id: "a", text: "สวัสดี" }]);
  });

  test("two folders of one name are told apart in the headings and the choice, with no full path", async () => {
    const paths = ["/sample/work/app", "/sample/home/app"];
    await mount({ own: Object.fromEntries(paths.map((p, i) => [`folder:${p}`, [note(`f${i}`, `Memory ${i}`)]])), folders: { folders: paths } });
    expect(headings()).toEqual(["Any bot in the app folder in home uses this", "Any bot in the app folder in work uses this"]);
    await press(button("Add a memory"));
    expect(all("option").map((o) => o.textContent)).toContain("For any bot in the app folder in work");
    expect(q("main")!.innerHTML.replace(/(id|value|data-scope|data-row|aria-labelledby)="[^"]*"/g, "")).not.toContain("/sample/");
  });

  for (const [name, fake] of [
    ["unreadable folders", { folders: { unreadable: 1 } }],
    ["a failed memory_folders", { on: { memory_folders: () => { throw { kind: "internal" }; } } }],
    ["an unreadable owner store", { folders: { failed: ["owner"] } }],
    ["an unreadable model store", { folders: { failed: ["model"] } }],
  ] as [string, Fake][]) {
    test(`${name}: the page says so, keeps the other groups and never says "Nothing yet"`, async () => {
      await mount(fake);
      expect(host().textContent).toContain("Some folder memories couldn’t be read.");
      expect(host().textContent).not.toContain("Nothing yet");
      await mount({ ...fake, own: { all: [note("a", "Still here.")] } });
      expect(row("Still here.")).toBeDefined();
    });
  }

  test("folders that are not shown are counted, and no memories is never claimed over them", async () => {
    await mount({ folders: { hidden: 1 } });
    expect(host().textContent).toContain("Memories for 1 folder are saved but not shown. The folder may have been moved or deleted.");
    expect(host().textContent).not.toContain("Nothing yet");
    await mount({ folders: { hidden: 2 } });
    expect(host().textContent).toContain("Memories for 2 folders are saved but not shown. The folders may have been moved or deleted.");
    await mount({ own: { all: [note("a", "One.")] } });
    expect(host().textContent).not.toContain("saved but not shown");
  });

  for (const [gone, kind, line] of [
    ["bot:trip", "memory_not_allowed", "That bot was deleted. Choose who uses this."],
    [`folder:${DEMO}`, "folder_refused", "Couldn’t open the demo-app folder. Choose who uses this."],
  ] as const) {
    test(`the chosen ${gone.split(":")[0]} is gone at Save: nothing is written and it is not "For every bot"`, async () => {
      const m = await mount({ on: { memory_add: () => { throw { kind }; } } }, { bots: BOTS, folder: DEMO });
      await press(button("Add a memory"));
      await choose(gone);
      await type("Keep me.");
      button("Save")!.focus();
      await press(button("Save"));
      expect(host().textContent).toContain(line);
      expect(q<HTMLTextAreaElement>("textarea")!.value).toBe("Keep me.");
      expect(q<HTMLSelectElement>("select")!.value).toBe("");
      expect(button("Save")!.disabled).toBe(true);
      await key("Enter", {}, q("textarea")!);
      expect(m.calls("memory_add")).toHaveLength(1);
      expect(m.reload).toHaveBeenCalled();
      expect(document.activeElement).toBe(q("select"));
    });
  }

  test("a bot that is not listed has no group, no choice and no call", async () => {
    // Chats leaves out a bot that is being deleted
    const m = await mount({ own: { "bot:rev": [note("r", "Old.")] } }, { bots: [BOTS[1]!] });
    expect(group("bot:rev")).toBeNull();
    await press(button("Add a memory"));
    expect(host().textContent).not.toContain("Review");
    expect(m.invoke.mock.calls.some(([, a]) => a?.bot === "rev")).toBe(false);
  });

  test("opened from a bot's settings: its group is there with its heading focused, and Add starts with it", async () => {
    await mount({ own: { all: [note("a", "One.")] } }, { bots: BOTS, bot: BOTS[1]!, fromSettings: true });
    const heading = group("bot:trip")!.querySelector("h3")!;
    expect(document.activeElement).toBe(heading);
    expect(group("bot:trip")!.textContent).toContain("Nothing yet.");
    await press(button("Add a memory"));
    expect(q<HTMLSelectElement>("select")!.value).toBe("bot:trip");
  });
});
