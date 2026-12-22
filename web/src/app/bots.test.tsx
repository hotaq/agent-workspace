// S33 PR 6b on screen: bot rows, New bot, pins, tabs, unread, keyboard and focus. A fake Tauri stands in for Rust (the
// contract of PR 6a); never a real engine.
import { describe, expect, test } from "vitest";
import { MAX_PANES } from "./Chats.tsx";
import { B } from "../copy/bots.ts";
import { chatsPanel, click, dom, fakeHub, key, mountShell, NO_FOLDERS, row, useHarness } from "../lib/test/chat-harness.tsx";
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
  test("Default alone before the list and with no bot: no tabs, no pins, no row menu, and no bot_seen for a chat", async () => {
    const w = await start(null);
    expect(names(w.rows())).toEqual(["Default"]);
    await w.hub.resolve("bot_list", undefined, listing([]));
    expect(w.$('[role="tablist"]')).toBeNull();
    expect(w.$(".bot-more")).toBeNull();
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

  test("Esc closes the page and focus goes back to +", async () => {
    const w = await start(listing([]));
    const plus = () => w.$(`button[aria-label="${B.newBot}"]`)!;
    await click(plus());
    await key(document.activeElement!, { key: "Escape" });
    expect(w.$(".new-bot")).toBeNull();
    expect(document.activeElement).toBe(plus());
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
