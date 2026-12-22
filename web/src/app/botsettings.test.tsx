// S33 PR 8c on screen: the Bot settings page saves as it goes, keeps a refused field, and deletes by typed name. A fake
// Tauri stands in for Rust; never a real engine.
import { act } from "react";
import { describe, expect, test } from "vitest";
import { MAX_PANES } from "./Chats.tsx";
import { B } from "../copy/bots.ts";
import { BS } from "../copy/botsettings.ts";
import { click, dom, fakeHub, key, mountShell, NO_FOLDERS, row, typeIn, useHarness } from "../lib/test/chat-harness.tsx";
import type { BotInfo, BotListing } from "../features/bots/listing.ts";

useHarness();

const bot = (id: string, name: string, over: Partial<BotInfo> = {}): BotInfo => ({ id, name, role: "Code", color: 2, chats: 0, unread: 0, ...over });
const listing = (bots: BotInfo[]): BotListing =>
  ({ bots: [bot("default", "Default", { role: "General", color: 8 }), ...bots], pins: [], hidden: 0, broken: [], partial: false });
const REV = bot("rev", "Review", { engine: "codex", instructions: "Be brief." });

async function open(id = "rev") {
  const hub = fakeHub(true);
  const host = await mountShell(hub, MAX_PANES, true);
  await hub.resolve("chat_list", undefined, { chats: [row("a", 0, "Old chat")], next: null });
  await hub.resolve("chat_new");
  await hub.resolve("chat_folders", undefined, NO_FOLDERS);
  await hub.resolve("bot_list", undefined, listing([REV]));
  const botRow = (of: string) => host.querySelector<HTMLButtonElement>(`nav [data-bot="${of}"]`);
  await key(botRow(id)!, { key: "F10", shiftKey: true });
  await click([...host.querySelectorAll('.bot-menu [role="menuitem"]')].find((e) => e.textContent === B.settings)!);
  await act(async () => void (await import("../features/bots/BotSettings.tsx")));
  const { $ } = dom(host);
  const page = () => $(`section[aria-label="${B.settings}"]`);
  const button = (label: string) => [...page()!.querySelectorAll<HTMLButtonElement>("button")].find((e) => e.textContent === label)!;
  const input = () => $<HTMLInputElement>('[data-field="name"] input')!;
  const leave = () => click(botRow("default"));
  return { hub, host, page, button, input, botRow, leave, $ };
}

describe("Bot settings (S33 PR 8c)", () => {
  test("a change is saved with every other field as saved; a refused name stays, and so does the page", async () => {
    const w = await open();
    expect(document.activeElement).toBe(w.input());
    await click(w.$('input[type="radio"][aria-label="' + B.create.colours[2] + '"]'));
    expect(w.hub.calls.at(-1)).toEqual(["bot_save", { bot: "rev", name: "Review", role: "Code", color: 3, instructions: "Be brief.", engine: "codex", model: "", effort: "", folder: "", mcp: [] }]);
    await w.hub.resolve("bot_save", undefined, { ...REV, color: 3 });
    await typeIn(w.input(), "Default");
    await w.leave();
    expect(w.hub.calls.at(-1)![1]).toMatchObject({ name: "Default", color: 3 });
    await w.hub.reject("bot_save", undefined, "bot_name_taken");
    expect(w.page()).not.toBeNull();
    expect(w.input().value).toBe("Default");
    expect(w.input().getAttribute("aria-invalid")).toBe("true");
    expect(document.activeElement).toBe(w.input());
    // the next switch goes with the saved name, not the refused one
    await click(w.$('input[type="radio"][aria-label="' + B.create.colours[0] + '"]'));
    expect(w.hub.calls.at(-1)![1]).toMatchObject({ name: "Review", color: 1 });
  });

  test("delete asks for the name; what is left is said, and Try again finishes and goes to Default", async () => {
    const w = await open();
    await click(w.button(BS.deleteOpen));
    await w.hub.resolve("bot_chats", undefined, { chats: [], next: null, total: 2 });
    await w.hub.resolve("bot_chats", undefined, { chats: [], next: null, total: 1 });
    expect(document.activeElement).toBe(w.button(BS.cancel));
    expect(w.button(BS.delete(3)).disabled).toBe(true);
    await typeIn(w.$<HTMLInputElement>(".bot-ask input")!, "Review");
    await click(w.button(BS.delete(3)));
    expect(w.hub.calls.at(-1)).toEqual(["bot_delete", { bot: "rev" }]);
    expect(w.button(BS.deleting).disabled).toBe(true);
    await w.hub.resolve("bot_delete", undefined, { deleted: false, chatsLeft: 2, why: ["not_signed_in", "not_listed"] });
    const box = () => w.$(".bot-ask")!.textContent;
    expect(box()).toContain(BS.left(2, ["not_signed_in", "not_listed"]));
    expect(box()).toContain(BS.codexPart);
    expect(w.$("[data-field]")).toBeNull();
    await click(w.button(BS.retry));
    await w.hub.resolve("bot_delete", undefined, { deleted: true, chatsLeft: 0, why: [] });
    expect(w.page()).toBeNull();
    expect(w.botRow("rev")).toBeNull();
    expect(document.activeElement).toBe(w.botRow("default"));
  });

  test("Default: no fields and no delete", async () => {
    const w = await open("default");
    expect(w.page()!.textContent).toContain(BS.defaultLead);
    expect(w.$("[data-field]")).toBeNull();
    expect(w.button(BS.deleteOpen)).toBeUndefined();
  });
});
