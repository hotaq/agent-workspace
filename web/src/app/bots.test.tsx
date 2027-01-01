// S33 PR 6b on screen: bot rows, New bot, pins, tabs, unread, keyboard and focus. A fake Tauri stands in for Rust (the
// contract of PR 6a); never a real engine.
import { describe, expect, test, vi } from "vitest";
import { MAX_PANES, scopedApi } from "./Chats.tsx";
import { B } from "../copy/bots.ts";
import { chatsPanel, click, dom, fakeHub, key, mountShell, NO_FOLDERS, row, send, useHarness } from "../lib/test/chat-harness.tsx";
import type { BotInfo, BotListing } from "../features/bots/listing.ts";

useHarness();

const bot = (id: string, name: string, over: Partial<BotInfo> = {}): BotInfo => ({ id, name, role: "Code", color: 2, chats: 0, unread: 0, ...over });
const listing = (bots: BotInfo[], over: Partial<BotListing> = {}): BotListing =>
  ({ bots: [bot("default", "Default", { role: "General", color: 8 }), ...bots], pins: [], hidden: 0, broken: [], partial: false, ...over });

/** The window after start: one Default chat in the list; `list`: what `bot_list` answers (null: not yet) */
async function start(list: BotListing | null) {
  const hub = fakeHub(true);
  const host = await mountShell(hub, MAX_PANES, true);
  await hub.resolve("chat_list", undefined, { chats: [row("a", 0, "Old chat")], next: null });
  await hub.resolve("chat_new");
  await hub.resolve("chat_folders", undefined, NO_FOLDERS);
  if (list) await hub.resolve("bot_list", undefined, list);
  const rows = () => [...host.querySelectorAll<HTMLElement>("nav [data-bot]")];
  const botRow = (id: string) => host.querySelector<HTMLButtonElement>(`nav [data-bot="${id}"]`)!;
  return { hub, host, rows, botRow, ...dom(host) };
}
const names = (els: HTMLElement[]) => els.map((e) => e.querySelector("b")!.textContent);
const menuItem = (host: HTMLElement) => host.querySelector<HTMLElement>('.bot-menu[role="menu"] [role="menuitem"]')!;
const contextMenu = async (el: HTMLElement) => key(el, { key: "F10", shiftKey: true });
const input = async (el: HTMLInputElement, value: string) => {
  const { act } = await import("react");
  await act(async () => {
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!.call(el, value);
    el.dispatchEvent(new Event("input", { bubbles: true }));
  });
};

describe("bot rows (S33)", () => {
  test("Default alone before the list and with no bot: no tabs, no pins, a row menu with Bot settings only, and no bot_seen for a chat", async () => {
    const w = await start(null);
    expect(names(w.rows())).toEqual(["Default"]);
    expect(w.$(".bot-first")).toBeNull(); // the owner may well have bots
    await w.hub.resolve("bot_list", undefined, listing([]));
    expect(w.$('[role="tablist"]')).toBeNull();
    await click(w.$(".bot-more"));
    expect([...w.host.querySelectorAll('.bot-menu [role^="menuitem"]')].map((e) => e.textContent)).toEqual([B.settings]);
    await key(w.$(".bot-menu [role^='menuitem']")!, { key: "Escape" });
    expect(w.$(".bot-first")!.textContent).toContain(B.first.title);
    await click(w.rowOf("Old chat"));
    await w.hub.resolve("chat_open", "a");
    expect(w.hub.count("bot_seen")).toBe(0); // I35
  });

  test("each row: name, role tag, the newest chat's title and the unread count; its click opens that chat", async () => {
    const latest = { ...row("r", 0, "Review the diff"), bot: "rev" };
    const w = await start(listing([bot("rev", "Review", { latest, chats: 1, unread: 2 })]));
    expect(names(w.rows())).toEqual(["Default", "Review"]);
    const r = w.botRow("rev");
    expect(r.querySelector(".bot-tag")!.textContent).toBe("Code");
    expect(r.querySelector(".p")!.textContent).toContain("Review the diff");
    expect(r.querySelector(".sr")!.textContent).toContain(B.replies(2));
    await click(r);
    expect(w.hub.calls.filter(([c]) => c === "chat_open").at(-1)![1]).toMatchObject({ chat: "r" });
    await w.hub.resolve("chat_open", "r");
    expect(w.botRow("rev").getAttribute("aria-current")).toBe("true");
    expect(w.pane()!.querySelector(".bot-who b")!.textContent).toBe("Review");
    expect(w.hub.has("bot_seen")).toBe(true); // I35: a bot exists
    // Chats in the header asks for this bot's chats, older ones too
    chatsPanel(w.host);
    expect(w.hub.calls.filter(([c]) => c === "bot_chats").at(-1)![1]).toEqual({ bot: "rev" });
  });

  test("order: newest chat first with Default among the bots, no chat last, pins as pinned; focus stays on a row that moves", async () => {
    const at = (id: string, days: number, over: Partial<BotInfo> = {}) => bot(id, id, { latest: { ...row(id, days), bot: id }, chats: 1, ...over });
    const bots = (oldDays: number) => listing([bot("idle", "idle", { unread: 1 }), at("old", oldDays, { unread: 1 }), at("new", 1, { unread: 1 }), at("p1", 0), bot("p2", "p2")], { pins: ["p2", "p1"] });
    const w = await start(bots(3));
    expect(names(w.rows())).toEqual(["p2", "p1", "Default", "new", "old", "idle"]);
    const tabs = [...w.host.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
    await click(tabs[1]);
    expect(names(w.rows())).toEqual(["new", "old", "idle"]);
    await click(tabs[0]);
    // a refused unpin reads the list again: "old" now has the newest chat
    await contextMenu(w.botRow("p1"));
    await click(menuItem(w.host));
    await w.hub.reject("bot_pin", undefined, "busy");
    w.botRow("default").focus();
    // a browser drops focus from a node that moves (React gives it back); happy-dom does not, so the list does it here
    const ul = w.botRow("default").closest("ul")!;
    const move = ul.insertBefore.bind(ul);
    ul.insertBefore = <T extends Node>(node: T, next: Node | null) => {
      if (node.contains(document.activeElement)) (document.activeElement as HTMLElement).blur();
      return move(node, next) as T;
    };
    await w.hub.resolve("bot_list", undefined, bots(-1));
    expect(names(w.rows())).toEqual(["p2", "p1", "old", "Default", "new", "idle"]);
    expect(document.activeElement).toBe(w.botRow("default"));
  });

  test("tabs: Unread lists only the bots with an unread reply, and says when there is none; arrows move between them", async () => {
    const w = await start(listing([bot("rev", "Review", { unread: 1 }), bot("w", "Writer")]));
    const tabs = () => [...w.host.querySelectorAll<HTMLButtonElement>('[role="tab"]')];
    expect(tabs()[1].textContent).toBe(`${B.unread}1`);
    await click(tabs()[1]);
    expect(names(w.rows())).toEqual(["Review"]);
    await key(tabs()[1], { key: "ArrowLeft" });
    expect(tabs()[0].getAttribute("aria-selected")).toBe("true");
    expect(document.activeElement).toBe(tabs()[0]);
    const none = await start(listing([bot("w", "Writer")]));
    await click(none.host.querySelectorAll('[role="tab"]')[1]);
    expect(none.$(".bot-none")!.textContent).toContain(B.noneUnread.title);
  });

  test("pins: at 3 the menu item is off and says why; below 3 Pin asks bot_pin and the bot becomes a tile with focus", async () => {
    const four = ["a1", "b1", "c1", "d1"].map((id) => bot(id, id.toUpperCase()));
    const full = await start(listing(four, { pins: ["a1", "b1", "c1"] }));
    await contextMenu(full.botRow("d1"));
    expect(menuItem(full.host).getAttribute("aria-disabled")).toBe("true");
    expect(menuItem(full.host).textContent).toBe(`${B.pin}${B.pinsFull(3)}`);
    await click(menuItem(full.host));
    expect(full.hub.count("bot_pin")).toBe(0);
    await key(menuItem(full.host), { key: "Escape" });
    expect(full.$(".bot-menu")).toBeNull();
    expect(document.activeElement).toBe(full.botRow("d1"));

    const w = await start(listing(four, { pins: ["a1", "b1"] }));
    await contextMenu(w.botRow("d1"));
    await click(menuItem(w.host));
    expect(w.hub.calls.at(-1)).toEqual(["bot_pin", { bot: "d1", pinned: true }]);
    await w.hub.resolve("bot_pin", undefined, ["a1", "b1", "d1"]);
    expect(w.botRow("d1").className).toBe("bot-tile");
    expect(document.activeElement).toBe(w.botRow("d1"));
  });
});

describe("New bot (S33)", () => {
  test("+ opens the form on the name; a refusal shows at its field; Create bot opens a new chat of the bot", async () => {
    const w = await start(listing([]));
    await click(w.$(`button[aria-label="${B.newBot}"]`));
    const name = () => w.$<HTMLInputElement>(".new-bot input.field:not([role])")!;
    expect(document.activeElement).toBe(name());
    const submit = () => w.$<HTMLButtonElement>('.new-bot button[type="submit"]')!;
    expect(submit().disabled).toBe(true);
    await input(name(), "Review");
    await click(submit());
    expect(w.hub.calls.at(-1)).toEqual(["bot_create", { name: "Review", role: "General", color: 1, instructions: "", engine: "codex", model: "" }]);
    await w.hub.reject("bot_create", undefined, "secret_detected", { why: "name" });
    expect(w.$(".new-bot")!.textContent).toContain(B.create.error.name_secret);
    await input(name(), "Reviewer");
    await click(submit());
    await w.hub.resolve("bot_create", undefined, { id: "rev", name: "Reviewer", role: "General", color: 1 });
    expect(w.$(".new-bot")).toBeNull();
    expect(w.pane()!.querySelector(".bot-who b")!.textContent).toBe("Reviewer");
    expect(w.hub.calls.filter(([c]) => c === "chat_new").at(-1)![1]).toMatchObject({ bot: "rev" });
  });

  test("S37: on Claude the form offers the four newer models and starts on Sonnet 5.6", async () => {
    const w = await start(listing([]));
    await click(w.$(`button[aria-label="${B.newBot}"]`));
    await click([...w.host.querySelectorAll(".new-bot button[aria-pressed]")].find((b) => b.textContent === "Claude") ?? null);
    const select = w.$<HTMLSelectElement>(".new-bot select")!;
    expect([...select.options].map((o) => o.textContent)).toEqual(["Claude Fable 5.2", "Claude Opus 5.6", "Claude Sonnet 5.6", "Claude Haiku 5.5"]);
    expect(select.value).toBe("claude-sonnet-5-6");
  });

  test("Esc closes the page and focus goes back to +", async () => {
    const w = await start(listing([]));
    const plus = () => w.$(`button[aria-label="${B.newBot}"]`)!;
    await click(plus());
    await key(document.activeElement!, { key: "Escape" });
    expect(w.$(".new-bot")).toBeNull();
    expect(document.activeElement).toBe(plus());
  });

  test("the bot limit, known before or told by Rust: focus is on Close, so Esc closes the page", async () => {
    const known = await start(listing(Array.from({ length: 20 }, (_, i) => bot(`b${i}`, `Bot ${i}`))));
    await click(known.$(`button[aria-label="${B.newBot}"]`));
    expect(document.activeElement!.textContent).toBe(B.create.close);
    await key(document.activeElement!, { key: "Escape" });
    expect(known.$(".new-bot")).toBeNull();

    const told = await start(listing([]));
    await click(told.$(`button[aria-label="${B.newBot}"]`));
    await input(told.$<HTMLInputElement>(".new-bot input.field:not([role])")!, "Review");
    await click(told.$('.new-bot button[type="submit"]'));
    await told.hub.reject("bot_create", undefined, "bot_too_many");
    expect(document.activeElement!.textContent).toBe(B.create.close);
    await key(document.activeElement!, { key: "Escape" });
    expect(told.$(".new-bot")).toBeNull();
  });
});

describe("a refused bot file (S33, I32, I36)", () => {
  test.each([
    ["bots.json", "Default"],
    ["assign.json", B.allChats],
    ["bots", B.allChats], // Rust's word when it has no file name: any value but bots.json is All chats
  ])("%s: the notice names the file, the one row is %s, and + is off", async (file, label) => {
    const w = await start(listing([], { unsafe: file, hidden: file === "bots.json" ? 2 : 0 }));
    const note = w.$(".bot-unsafe")!.textContent!;
    expect(note).toContain(B.unsafeFile(file));
    expect(note.includes(B.hidden(2))).toBe(file === "bots.json");
    expect(names(w.rows())).toEqual([label]);
    expect(w.$<HTMLButtonElement>(`button[aria-label="${B.newBot}"]`)!.disabled).toBe(true);
  });
});

describe("a bot not known to the screen (S33, Security M1)", () => {
  const latest = { ...row("r", 0, "Review the diff"), bot: "rev" };
  const good = () => listing([bot("rev", "Review", { latest, chats: 1 })]);
  /** The window with a saved chat of Review in the list, `bot_list` still unanswered; its search opens that chat */
  async function early() {
    const hub = fakeHub(true);
    const host = await mountShell(hub, MAX_PANES, true);
    await hub.resolve("chat_list", undefined, { chats: [row("a", 0, "Old chat"), latest], next: null });
    await hub.resolve("chat_new");
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);
    const d = dom(host);
    const find = (text: string) => input(d.$<HTMLInputElement>('nav input[type="search"]')!, text);
    const openReview = async () => {
      await find("review");
      await click(d.rowsShown()[0]);
      await hub.resolve("chat_open", "r");
    };
    const newChats = () => hub.calls.filter(([c]) => c === "chat_new").map(([, a]) => a);
    const head = () => d.pane()!.querySelector(".bot-who b")!.textContent;
    return { hub, host, ...d, find, openReview, newChats, head };
  }
  const newChat = () => key(window, { key: "n", metaKey: true });

  test("list not answered: no name (never Default); ⌘N waits for it, then makes the bot's chat", async () => {
    const w = await early();
    await w.openReview();
    expect(w.head()).toBe("");
    await w.find("");
    const before = w.newChats().length;
    await newChat();
    expect(w.newChats().length).toBe(before); // nothing is made while the bot is unknown
    while (w.hub.has("bot_list")) await w.hub.resolve("bot_list", undefined, good());
    expect(w.newChats().at(-1)).toEqual({ bot: "rev" });
    expect(w.head()).toBe("Review");
  });

  test("list failed: Unknown bot, one line with Try again, no chat is made and the typed text stays", async () => {
    const w = await early();
    await w.hub.reject("bot_list", undefined, "internal");
    expect(w.$(".bot-unsafe")!.textContent).toBe(`${B.listFailed}${B.retry}`);
    await w.openReview();
    expect(w.head()).toBe("Unknown bot");
    expect(chatsPanel(w.host)!.getAttribute("aria-label")).toBe(B.chatsOf("Unknown bot"));
    expect(w.$("nav section")!.textContent).toContain("Unknown bot"); // the search result
    await w.find("");
    const before = w.newChats().length;
    await newChat();
    await send(w.boxOf(), "private question");
    await w.hub.reject("bot_list", undefined, "internal");
    expect(w.newChats().length).toBe(before);
    expect(w.pane()!.querySelector(".err")!.textContent).toContain(B.listFailed);
    expect(w.pane()!.querySelector(".err")!.textContent).toContain(B.cantStart);
    expect(w.$(".bot-first")).toBeNull(); // the owner may well have bots
    expect(w.boxOf().value).toBe("private question");
    expect(w.hub.count("chat_send")).toBe(0);
  });

  test("bots.json refused while a bot's chat is open: ⌘N makes no chat", async () => {
    const w = await early();
    await w.hub.resolve("bot_list", undefined, good());
    await click(w.$('nav [data-bot="rev"]')!);
    await w.hub.resolve("chat_open", "r");
    await send(w.boxOf(), "hello");
    await w.hub.resolve("chat_send", "r");
    const refused = listing([], { unsafe: "bots.json", hidden: 1 });
    while (w.hub.has("bot_seen")) await w.hub.resolve("bot_seen", undefined, null);
    await w.hub.resolve("bot_list", undefined, refused);
    expect(w.head()).toBe("Unknown bot");
    const before = w.newChats().length;
    await newChat();
    while (w.hub.has("bot_list")) await w.hub.resolve("bot_list", undefined, refused);
    expect(w.newChats().length).toBe(before);
    expect(w.pane()!.querySelector(".err")!.textContent).toContain(B.unsafe);
  });

  test("bots.json refused: the lists are read again, so a hidden chat is in no search and no panel", async () => {
    const w = await early();
    await w.hub.resolve("bot_list", undefined, good());
    await click(w.$('nav [data-bot="rev"]')!);
    await w.hub.resolve("chat_open", "r");
    await send(w.boxOf(), "hello");
    await w.hub.resolve("chat_send", "r");
    const reads = w.hub.count("chat_list");
    while (w.hub.has("bot_seen")) await w.hub.resolve("bot_seen", undefined, null);
    await w.hub.resolve("bot_list", undefined, listing([], { unsafe: "bots.json", hidden: 1 }));
    expect(w.hub.count("chat_list")).toBe(reads + 1);
    await w.hub.resolve("chat_list", undefined, { chats: [row("a", 0, "Old chat")], next: null }); // Rust leaves it out
    await w.hub.resolve("chat_folders", undefined, NO_FOLDERS);
    await w.find("review");
    expect(w.rowsShown()).toEqual([]);
    expect(w.head()).toBe("Unknown bot");
  });

  test("assign.json fixed (Try again): the lists are read again, and the open chat is its bot's, not Default's", async () => {
    const hub = fakeHub(true);
    const host = await mountShell(hub, MAX_PANES, true);
    const { rows: _, ...noBot } = { rows: 0, ...latest, bot: undefined }; // Rust names no bot while it can't read the file
    await hub.resolve("chat_list", undefined, { chats: [row("a", 0, "Old chat"), noBot], next: null });
    await hub.resolve("chat_new");
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);
    await hub.resolve("bot_list", undefined, listing([], { unsafe: "assign.json" }));
    const d = dom(host);
    await click(d.$(".bot-chats-btn")!);
    await click(d.rowsShown().find((r) => r.textContent!.includes("Review the diff"))!);
    await hub.resolve("chat_open", "r");
    await click(d.$(".bot-unsafe button")!);
    await hub.resolve("bot_list", undefined, good());
    await hub.resolve("chat_list", undefined, { chats: [row("a", 0, "Old chat"), latest], next: null });
    await hub.resolve("chat_folders", undefined, NO_FOLDERS);
    expect(d.pane()!.querySelector(".bot-who b")!.textContent).toBe("Review");
    await click(host.querySelector('nav [data-bot="default"]')!);
    expect(d.rowsShown().map((r) => r.textContent).join()).not.toContain("Review the diff");
  });

  test("assign.json refused while a bot's chat is open: a new chat asks for that bot, never Default (I46)", async () => {
    const w = await early();
    await w.hub.resolve("bot_list", undefined, good());
    await click(w.$('nav [data-bot="rev"]')!);
    await w.hub.resolve("chat_open", "r");
    await send(w.boxOf(), "hello");
    await w.hub.resolve("chat_send", "r");
    const refused = listing([bot("rev", "Review")], { unsafe: "assign.json" });
    while (w.hub.has("bot_seen")) await w.hub.resolve("bot_seen", undefined, null);
    await w.hub.resolve("bot_list", undefined, refused);
    const before = w.newChats().length;
    await newChat();
    await click(w.$(".bot-chats-btn")!); // and New chat in the panel
    await click(chatsPanel(w.host)!.querySelector("button")!);
    while (w.hub.has("bot_list")) await w.hub.resolve("bot_list", undefined, refused);
    expect(w.newChats().slice(before).length).toBeGreaterThan(0);
    for (const args of w.newChats().slice(before)) expect(args).toEqual({ bot: "rev" });
  });

  test("Try again in the chat works after the list failed: the list is read again, so the bot has its name (I47)", async () => {
    const w = await early();
    await w.hub.reject("bot_list", undefined, "internal");
    await w.openReview();
    await w.find("");
    await newChat();
    await w.hub.reject("bot_list", undefined, "internal");
    await click(w.pane()!.querySelector<HTMLButtonElement>(".err button.act")!);
    await w.hub.resolve("bot_list", undefined, good()); // the chat's own question
    await w.hub.resolve("chat_new");
    while (w.hub.has("bot_list")) await w.hub.resolve("bot_list", undefined, good());
    expect(w.head()).toBe("Review");
    expect(w.$(".bot-unsafe")).toBeNull();
  });

  test("a bot's chats asked for before the file was refused are dropped (I48)", async () => {
    const w = await early();
    await w.hub.resolve("bot_list", undefined, good());
    await click(w.$('nav [data-bot="rev"]')!);
    await w.hub.resolve("chat_open", "r");
    await click(w.$(".bot-chats-btn")!);
    expect(w.hub.has("bot_chats")).toBe(true);
    await send(w.boxOf(), "hello");
    await w.hub.resolve("chat_send", "r");
    while (w.hub.has("bot_seen")) await w.hub.resolve("bot_seen", undefined, null);
    await w.hub.resolve("bot_list", undefined, listing([], { unsafe: "bots.json", hidden: 1 }));
    await w.hub.resolve("chat_list", undefined, { chats: [row("a", 0, "Old chat")], next: null });
    await w.hub.resolve("bot_chats", undefined, { chats: [{ ...row("h", 0, "Hidden notes"), bot: "rev" }], next: null, total: 1 });
    if (!chatsPanel(w.host)) await click(w.$(".bot-chats-btn")!);
    expect(chatsPanel(w.host)!.textContent).not.toContain("Hidden notes");
  });

  test("bots.json and another file refused: one notice with one Try again", async () => {
    const w = await start(listing([], { unsafe: "bots.json", broken: ["seen.json"] }));
    expect(w.host.querySelectorAll(".bot-unsafe").length).toBe(1);
    expect(w.host.querySelectorAll(".bot-unsafe button").length).toBe(1);
    expect(w.$(".bot-unsafe")!.textContent).toContain(B.broken["seen.json"]);
  });

  test("other refused files: one line each, by name; mcp.json turns New bot off", async () => {
    const w = await start(listing([], { broken: ["mcp.json", "layout.json", "seen.json"] }));
    expect([...w.host.querySelectorAll(".bot-unsafe p")].map((p) => p.textContent)).toEqual(["mcp.json", "layout.json", "seen.json"].map((f) => B.broken[f]));
    expect(w.$<HTMLButtonElement>(`button[aria-label="${B.newBot}"]`)!.disabled).toBe(true);
  });

  test("Undo from a chat sends that chat (I34, I44)", () => {
    const hub = fakeHub(true);
    void scopedApi(hub.api, { chat: "mine" }, () => {}).invoke("memory_undo", { folder: null, id: "m1", confirmed: false, chat: "other" });
    expect(hub.calls.at(-1)).toMatchObject(["memory_undo", { chat: "mine" }]);
  });
});

describe("sidebar folders (S33 PR 7)", () => {
  const WORK = "00000000000000a1";
  const HOME = "00000000000000a2";
  const at = (id: string, name: string, days: number, over: Partial<BotInfo> = {}) => bot(id, name, { latest: { ...row(id, days), bot: id }, chats: 1, ...over });
  const bots = [bot("idle", "Idle"), at("old", "Old", 3), at("new", "New", 1, { unread: 1 }), at("pin", "Pin", 2)];
  const folders = (work: string[] = ["idle", "old", "new", "pin"], home: string[] = []) => [{ id: WORK, name: "Work", bots: work }, { id: HOME, name: "Home", bots: home }];
  const list = (over: Partial<BotListing> = {}) => listing(bots, { pins: ["pin"], folders: folders(), ...over });
  type W = Awaited<ReturnType<typeof start>>;
  const group = (w: W, id: string) => w.host.querySelector<HTMLElement>(`nav [data-folder="${id}"]`)!;
  const inside = (w: W, id: string) => names([...group(w, id).querySelectorAll<HTMLElement>("[data-bot]")]);
  const head = (w: W, id: string) => group(w, id).querySelector<HTMLButtonElement>(".bot-fold-btn")!;
  const items = (w: W) => [...w.host.querySelectorAll<HTMLElement>('.bot-menu [role^="menuitem"]')];
  const item = (w: W, text: string) => items(w).find((i) => i.textContent === text)!;
  const sent = (w: W) => w.hub.calls.filter(([c]) => c === "bot_folder").map(([, a]) => (a as { edit: unknown }).edit);
  const field = (w: W) => w.host.querySelector<HTMLInputElement>(`nav input[aria-label="${B.folderName}"]`)!;
  const pointer = async (el: Element | Window, type: string, over: object = {}) => {
    const { act } = await import("react");
    await act(async () => {
      el.dispatchEvent(new PointerEvent(type, { bubbles: true, pointerType: "mouse", button: 0, buttons: type === "pointermove" ? 1 : 0, ...over }));
    });
  };

  test("a folder's bots, newest chat first and no chat last; the rest under Unassigned; pins stay on top; Unread is flat; a header folds", async () => {
    const w = await start(list());
    expect(names(w.rows())).toEqual(["Pin", "New", "Old", "Idle", "Default"]);
    expect(inside(w, WORK)).toEqual(["New", "Old", "Idle"]);
    expect(inside(w, "")).toEqual(["Default"]);
    expect(head(w, WORK).textContent).toBe("Work3");
    await click(head(w, WORK));
    expect(head(w, WORK).getAttribute("aria-expanded")).toBe("false");
    expect(names(w.rows())).toEqual(["Pin", "Default"]);
    await click(w.host.querySelectorAll('[role="tab"]')[1]);
    expect(names(w.rows())).toEqual(["New"]);
    expect(w.$("nav [data-folder]")).toBeNull();
    expect(w.$("nav .bot-new")).toBeNull();
    await contextMenu(w.botRow("new"));
    expect(item(w, B.moveToFolder)).toBeUndefined();
  });

  test("folded is remembered: a folder folded in layout.json starts folded; a fold shows at once, is written behind, and a failed write says nothing", async () => {
    const [work, home] = folders();
    const w = await start(list({ folders: [{ ...work, closed: true }, home] })); // what the next start reads
    const open = () => head(w, WORK).getAttribute("aria-expanded");
    expect(open()).toBe("false");
    expect(sent(w)).toEqual([]);
    await click(head(w, WORK));
    expect(open()).toBe("true"); // before Rust answers
    expect(sent(w)).toEqual([{ do: "fold", folder: WORK, closed: false }]);
    await click(head(w, WORK));
    expect(sent(w).at(-1)).toEqual({ do: "fold", folder: WORK, closed: true });
    await w.hub.reject("bot_folder", undefined, "bot_unsafe");
    await w.hub.reject("bot_folder", undefined, "bot_unsafe");
    expect(open()).toBe("false");
    expect(w.$("nav .bot-fail")).toBeNull();
    await click(head(w, "")); // Unassigned is not in layout.json: folded for this session only
    expect(head(w, "").getAttribute("aria-expanded")).toBe("false");
    expect(sent(w)).toHaveLength(2);
  });

  test("New folder: Esc sends nothing, Enter saves and focus goes to the new folder", async () => {
    const w = await start(listing(bots));
    const add = () => w.host.querySelector<HTMLButtonElement>("nav .bot-new")!;
    await click(add());
    expect(document.activeElement).toBe(field(w));
    await input(field(w), "Work");
    await key(field(w), { key: "Escape" });
    expect(sent(w)).toEqual([]);
    expect(document.activeElement).toBe(add());
    await click(add());
    await input(field(w), "  Work ");
    await key(field(w), { key: "Enter", isComposing: true });
    expect(sent(w)).toEqual([]);
    await key(field(w), { key: "Enter" });
    expect(sent(w)).toEqual([{ do: "new", name: "Work" }]);
    await w.hub.resolve("bot_folder", undefined, [{ id: WORK, name: "Work", bots: [] }]);
    expect(document.activeElement).toBe(head(w, WORK));
  });

  test("Rename: Enter saves, Esc keeps the name; Delete asks, says the bots move to Unassigned, then deletes", async () => {
    const w = await start(list());
    const menu = async () => click(group(w, WORK).querySelector<HTMLElement>(".bot-fold .bot-more")!);
    await menu();
    await click(item(w, B.rename));
    expect(field(w).value).toBe("Work");
    await input(field(w), "Job");
    await key(field(w), { key: "Escape" });
    expect(sent(w)).toEqual([]);
    expect(document.activeElement).toBe(head(w, WORK));
    await menu();
    await click(item(w, B.rename));
    await input(field(w), "Job");
    await key(field(w), { key: "Enter" });
    expect(sent(w)).toEqual([{ do: "rename", folder: WORK, name: "Job" }]);
    await w.hub.resolve("bot_folder", undefined, [{ id: WORK, name: "Job", bots: ["idle", "old"] }, folders()[1]]);
    expect(head(w, WORK).textContent).toBe("Job2");

    await menu();
    await click(item(w, B.deleteFolder));
    const ask = () => w.host.querySelector<HTMLElement>('nav [role="alertdialog"]');
    expect(ask()!.textContent).toContain("Old and Idle move to Unassigned. No bot or chat is deleted.");
    expect(document.activeElement!.textContent).toBe(B.cancel);
    await key(ask()!, { key: "Escape" });
    expect(ask()).toBeNull();
    await menu();
    await click(item(w, B.deleteFolder));
    await click(ask()!.querySelector<HTMLElement>(".danger")!);
    expect(sent(w).at(-1)).toEqual({ do: "delete", folder: WORK });
    await w.hub.resolve("bot_folder", undefined, [folders()[1]]);
    expect(group(w, WORK)).toBeNull();
    expect(inside(w, "")).toContain("Old");
    expect(document.activeElement).toBe(w.host.querySelector("nav .bot-new"));
  });

  test("Move to folder in the row's menu does by keyboard what a drag does; New folder… takes the bot with it", async () => {
    const w = await start(list());
    await contextMenu(w.botRow("old"));
    await click(item(w, B.moveToFolder));
    expect(items(w).filter((i) => i.getAttribute("role") === "menuitemradio").map((i) => [i.textContent, i.getAttribute("aria-checked")]))
      .toEqual([["Work", "true"], ["Home", "false"], [B.unassigned, "false"]]);
    await click(item(w, "Home"));
    expect(sent(w)).toEqual([{ do: "move", bot: "old", folder: HOME }]);
    expect(inside(w, WORK)).toContain("Old"); // not before Rust has written it
    await w.hub.resolve("bot_folder", undefined, folders(["idle", "new"], ["old"]));
    expect(inside(w, HOME)).toEqual(["Old"]);
    expect(document.activeElement).toBe(w.botRow("old"));
    await contextMenu(w.botRow("pin")); // a pinned tile has it too
    await click(item(w, B.moveToFolder));
    await click(item(w, B.newFolderMore));
    await input(field(w), "Study");
    await key(field(w), { key: "Enter" });
    expect(sent(w).at(-1)).toEqual({ do: "new", name: "Study", bot: "pin" });
  });

  test("a move Rust refuses leaves the row where it was and says so", async () => {
    const w = await start(list());
    await contextMenu(w.botRow("old"));
    await click(item(w, B.moveToFolder));
    await click(item(w, B.unassigned));
    expect(sent(w)).toEqual([{ do: "move", bot: "old", folder: null }]);
    await w.hub.reject("bot_folder", undefined, "bot_unsafe");
    expect(inside(w, WORK)).toContain("Old");
    expect(w.$('nav .bot-fail[role="alert"]')!.textContent).toBe(B.folderFail.move("Old"));
    await w.hub.resolve("bot_list", undefined, list({ folders: [], pins: [], broken: ["layout.json"] }));
    expect(w.$(".bot-unsafe")!.textContent).toContain(B.broken["layout.json"]);
    expect([w.$("nav .bot-new"), w.$("nav [data-folder]")]).toEqual([null, null]);
    await contextMenu(w.botRow("old"));
    expect([...w.host.querySelectorAll('.bot-menu [role^="menuitem"]')].map((e) => e.textContent)).toEqual([B.settings]);
  });

  test("a folder name Rust refuses comes back to be typed again; it takes focus only after Enter, and Esc drops it with the message", async () => {
    const { act } = await import("react");
    const w = await start(list());
    const fail = () => w.$('nav .bot-fail[role="alert"]');
    const sentName = { do: "rename", folder: WORK, name: "Job" };
    await click(group(w, WORK).querySelector<HTMLElement>(".bot-fold .bot-more")!);
    await click(item(w, B.rename));
    await input(field(w), "Job");
    await key(field(w), { key: "Enter" });
    await w.hub.reject("bot_folder", undefined, "bot_unsafe");
    expect([field(w).value, document.activeElement === field(w)]).toEqual(["Job", true]);
    expect(fail()!.textContent).toContain(B.folderFail.rename);
    // the same name again is still a change; saved by leaving, so it comes back without taking focus
    await act(async () => field(w).blur());
    expect(sent(w)).toEqual([sentName, sentName]);
    await w.hub.reject("bot_folder", undefined, "bot_unsafe");
    expect([field(w).value, document.activeElement === field(w)]).toEqual(["Job", false]);
    await act(async () => field(w).focus());
    await key(field(w), { key: "Escape" });
    expect([field(w), fail()]).toEqual([null, null]);
    expect(head(w, WORK).textContent).toBe("Work3");
  });

  test("a new folder that fails keeps its name and its bot; naming another starts without the old message", async () => {
    const w = await start(list());
    const fail = () => w.$('nav .bot-fail[role="alert"]');
    await contextMenu(w.botRow("old"));
    await click(item(w, B.moveToFolder));
    await click(item(w, B.newFolderMore));
    await input(field(w), "Study");
    await key(field(w), { key: "Enter" });
    await w.hub.reject("bot_folder", undefined, "bot_unsafe");
    expect(field(w).value).toBe("Study");
    await key(field(w), { key: "Enter" });
    expect(sent(w)).toEqual([{ do: "new", name: "Study", bot: "old" }, { do: "new", name: "Study", bot: "old" }]);
    await w.hub.reject("bot_folder", undefined, "bot_unsafe");
    await key(field(w), { key: "Escape" });
    expect(fail()).toBeNull();
    await contextMenu(w.botRow("old"));
    await click(item(w, B.moveToFolder));
    await click(item(w, B.unassigned));
    await w.hub.reject("bot_folder", undefined, "bot_unsafe");
    expect(fail()).not.toBeNull();
    await click(w.host.querySelector<HTMLElement>("nav .bot-new")!);
    expect([fail(), field(w).value]).toEqual([null, ""]);
  });

  test("the folder's Delete question goes away on a press outside it", async () => {
    const w = await start(list());
    const ask = () => w.host.querySelector<HTMLElement>('nav [role="alertdialog"]');
    await click(group(w, WORK).querySelector<HTMLElement>(".bot-fold .bot-more")!);
    await click(item(w, B.deleteFolder));
    await pointer(ask()!.querySelector("p")!, "pointerdown");
    expect(ask()).not.toBeNull();
    await pointer(w.botRow("new"), "pointerdown");
    expect(ask()).toBeNull();
    expect(sent(w)).toEqual([]);
  });

  test("chats whose bot isn't in the list are counted under it; with a refused file the old line says it alone (I37)", async () => {
    const w = await start(list({ hidden: 2 }));
    expect(w.$(".bot-orphans")!.textContent).toBe("2 chats are hidden: their bot isn’t in the list. They aren’t deleted.");
    expect(B.orphans(1)).toBe("1 chat is hidden: its bot isn’t in the list. It isn’t deleted.");
    const off = await start(listing([], { unsafe: "bots.json", hidden: 2 }));
    expect(off.$(".bot-unsafe")!.textContent).toContain(B.hidden(2));
    expect(off.$(".bot-orphans")).toBeNull();
  });

  test("drag: a mouse drag onto a folder moves the bot and its click opens nothing; Esc and a small slip move nothing", async () => {
    const w = await start(list());
    const opens = () => w.hub.count("chat_open");
    const drag = async (bot: string, onto: Element, x = 40) => {
      await pointer(w.botRow(bot), "pointerdown", { clientX: 0, clientY: 0 });
      await pointer(onto, "pointermove", { clientX: x, clientY: 0 });
    };
    await drag("old", head(w, HOME), 2);
    await pointer(head(w, HOME), "pointerup");
    expect(sent(w)).toEqual([]);

    await drag("old", head(w, HOME));
    expect(group(w, HOME).hasAttribute("data-drop")).toBe(true);
    expect(head(w, HOME).textContent).toBe(`Home${B.moveHere("Home")}`);
    expect(w.$(".bot-ghost")!.textContent).toBe("Old");
    await key(w.botRow("old"), { key: "Escape" });
    expect(w.$(".bot-ghost")).toBeNull();
    await pointer(w.botRow("old"), "pointerup");
    await click(w.botRow("old")); // the click that ends the drag
    expect(sent(w)).toEqual([]);

    await vi.advanceTimersByTimeAsync(1);
    await drag("old", head(w, WORK)); // where it is already
    expect(group(w, WORK).hasAttribute("data-drop")).toBe(false);
    await pointer(head(w, WORK), "pointerup");
    await drag("old", head(w, HOME));
    await pointer(head(w, HOME), "pointerup");
    expect(sent(w)).toEqual([{ do: "move", bot: "old", folder: HOME }]);
    await click(w.botRow("old"));
    expect(opens()).toBe(0);
    await vi.advanceTimersByTimeAsync(1);
    await w.hub.resolve("bot_folder", undefined, folders(["idle", "new"], ["old"]));
    // out again: Unassigned takes a drop even when it has only just appeared
    await drag("old", head(w, ""));
    await pointer(head(w, ""), "pointerup");
    expect(sent(w).at(-1)).toEqual({ do: "move", bot: "old", folder: null });
    // a release the page never heard: the next move with no button down ends the drag and moves nothing
    await w.hub.resolve("bot_folder", undefined, folders(["idle", "new"], ["old"]));
    const writes = sent(w).length;
    await drag("old", head(w, ""));
    await pointer(head(w, ""), "pointermove", { clientX: 41, buttons: 0 });
    expect(w.$(".bot-ghost")).toBeNull();
    await pointer(head(w, ""), "pointerup");
    expect(sent(w)).toHaveLength(writes);
    await vi.advanceTimersByTimeAsync(1); // the last drop's click eater leaves the window by a timer
  });

  test("drag: the list scrolls by the clock, as fast at 60 Hz, 120 Hz and on slow frames; a late frame counts 100 ms", async () => {
    const w = await start(list());
    const nav = w.$("nav")!;
    let top = 5000, now = 0;
    Object.defineProperties(nav, {
      scrollHeight: { value: 10_100 }, clientHeight: { value: 100 },
      scrollTop: { get: () => top, set: (to: number) => { top = Math.max(0, Math.min(10_000, Math.trunc(to))); } },
    });
    const queued: FrameRequestCallback[] = [];
    const raf = vi.spyOn(window, "requestAnimationFrame").mockImplementation((f) => queued.push(f));
    const frames = (gap: number, n: number) => {
      for (let i = 0; i < n; i++) {
        now += gap;
        for (const f of queued.splice(0)) f(now);
      }
    };
    /** How far the list goes up in `n` frames, `gap` ms apart, from rest */
    const up = async (gap: number, n: number) => {
      await pointer(nav, "pointermove", { clientX: 5, clientY: 10 }); // beside the list: it rests
      frames(gap, 1);
      const from = top;
      await pointer(nav, "pointermove", { clientX: 0, clientY: 10 });
      frames(gap, n);
      return from - top;
    };
    await pointer(w.botRow("old"), "pointerdown", { clientX: 0, clientY: 100 });
    // the first frame's 8 px, then one second: 480 px at any frame rate
    for (const hz of [60, 120, 20]) expect(await up(1000 / hz, hz + 1), `${hz} Hz`).toBeCloseTo(488, -1);
    expect(await up(1000, 2)).toBe(8 + 48);
    top = 30;
    expect(await up(1000 / 60, 10)).toBe(30);
    expect(queued).toEqual([]); // at the edge the frames stop
    raf.mockRestore();
    await key(w.botRow("old"), { key: "Escape" });
    await pointer(w.botRow("old"), "pointerup");
    await vi.advanceTimersByTimeAsync(1);
  });

  test("drag: a frame that moves nothing does not end the list's scroll, and the frames stop at the edge", async () => {
    const w = await start(list());
    const nav = w.$("nav")!;
    let top = 24, writes = 0;
    Object.defineProperties(nav, {
      scrollHeight: { value: 124 }, clientHeight: { value: 100 },
      // the third write moves nothing
      scrollTop: { get: () => top, set: (to: number) => { if (++writes !== 3) top = Math.max(0, Math.min(24, to)); } },
    });
    const still = async () => {
      await vi.advanceTimersByTimeAsync(200);
      const done = writes;
      await vi.advanceTimersByTimeAsync(200);
      expect(writes).toBe(done);
    };
    await pointer(w.botRow("old"), "pointerdown", { clientX: 0, clientY: 100 });
    await pointer(nav, "pointermove", { clientX: 0, clientY: 10 }); // jsdom's list box is all zeros: under 32 is "up"
    await still();
    expect(top).toBe(0);
    writes = 0;
    await pointer(nav, "pointermove", { clientX: 0, clientY: 100 }); // and the other way, to the bottom
    await still();
    expect(top).toBe(24);
    await key(w.botRow("old"), { key: "Escape" });
    await pointer(w.botRow("old"), "pointerup");
    await vi.advanceTimersByTimeAsync(1);
  });
});

describe("avatar states (S33 PR 8a)", () => {
  test("the bot works while its turn runs, needs you while a card waits, and rests when the turn ends", async () => {
    const latest = { ...row("r", 0, "Review the diff"), bot: "rev" };
    const w = await start(listing([bot("rev", "Review", { latest, chats: 1 })]));
    await click(w.botRow("rev"));
    await w.hub.resolve("chat_open", "r");
    const av = (id: string) => w.botRow(id).querySelector(".bot-av")!;
    const state = () => [av("rev").hasAttribute("data-working"), av("rev").querySelector("path.needs") !== null];
    expect(state()).toEqual([false, false]);

    await send(w.boxOf(), "go");
    expect(state()).toEqual([true, false]);
    expect(av("default").hasAttribute("data-working")).toBe(false);
    expect(w.pane()!.querySelector(".bot-who .bot-av")!.hasAttribute("data-working")).toBe(true);

    const turn = w.hub.turnOf("r")!;
    await w.hub.emit("chat://approval", { chat: "r", turn, nonce: "n1", expiresInMs: 300_000, kind: "mcp", server: "s", tool: "t", arguments: "{}" });
    expect(state()).toEqual([false, true]); // waiting for the owner is still
    expect(w.botRow("rev").textContent).toContain(B.needs);

    await w.hub.emit("chat://approval-closed", { chat: "r", nonce: "n1", reason: "ended" });
    expect(state()).toEqual([true, false]);

    await w.hub.resolve("chat_send", "r", "done");
    expect(state()).toEqual([false, false]);
  });
});
