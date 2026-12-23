// S33 PR 8c on screen: the Bot settings page saves as it goes, keeps a refused field, and deletes by typed name. A fake
// Tauri stands in for Rust; never a real engine.
import { act } from "react";
import { describe, expect, test } from "vitest";
import { MAX_PANES } from "./Chats.tsx";
import { B } from "../copy/bots.ts";
import { BS } from "../copy/botsettings.ts";
import { click, dom, fakeHub, key, mountShell, NO_FOLDERS, row, typeIn, useHarness } from "../lib/test/chat-harness.tsx";
import type { BotInfo, BotListing } from "../features/bots/listing.ts";
import { effectiveLevel } from "../features/notes/level.ts";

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
    await w.hub.reject("bot_save", undefined, "secret_detected", { why: "name" });
    expect(w.page()).not.toBeNull();
    expect(w.input().value).toBe("Default");
    expect(w.input().getAttribute("aria-invalid")).toBe("true");
    expect(document.activeElement).toBe(w.input());
    // the next switch goes with the saved name, not the refused one
    await click(w.$('input[type="radio"][aria-label="' + B.create.colours[0] + '"]'));
    expect(w.hub.calls.at(-1)![1]).toMatchObject({ name: "Review", color: 1 });
  });

  test("refused Instructions keep their reason when leaving puts the focus back", async () => {
    const w = await open();
    const area = w.$<HTMLTextAreaElement>('[data-field="instructions"] textarea')!;
    await act(async () => area.focus());
    await act(async () => {
      Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!.call(area, "key");
      area.dispatchEvent(new Event("input", { bubbles: true }));
    });
    await act(async () => w.input().focus());
    await w.hub.reject("bot_save", undefined, "secret_detected", { why: "instructions" });
    await w.leave();
    await w.hub.reject("bot_save", undefined, "secret_detected", { why: "instructions" });
    expect(document.activeElement).toBe(area);
    expect(area.getAttribute("aria-invalid")).toBe("true");
    expect(w.page()!.textContent).toContain(BS.secretInstructions);
  });

  test("delete asks for the name; what is left is said, and Try again finishes and goes to Default", async () => {
    const w = await open();
    await click(w.button(BS.deleteOpen));
    await w.hub.resolve("bot_chats", undefined, { chats: [], next: null, total: 2 });
    await w.hub.resolve("bot_chats", undefined, { chats: [], next: null, total: 1 });
    expect(document.activeElement).toBe(w.button(BS.cancel));
    expect(w.button(BS.delete(3)).disabled).toBe(true);
    await typeIn(w.$<HTMLInputElement>(".bot-ask input")!, "Review");
    await act(async () => w.button(BS.delete(3)).focus()); // as from the keyboard
    await click(w.button(BS.delete(3)));
    expect(w.hub.calls.at(-1)).toEqual(["bot_delete", { bot: "rev" }]);
    expect(w.button(BS.deleting).getAttribute("aria-disabled")).toBe("true");
    expect(document.activeElement).toBe(w.button(BS.deleting));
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

  test("a rule on a category reaches its subcategories: the level shown is the real one, and it is lowered at the parent (I74)", async () => {
    const w = await open();
    await w.hub.resolve("note_list", undefined, { notes: [{ folder: "Work/Private", shared: true }] });
    await w.hub.resolve("access_get", undefined, { rules: [{ agent: "rev", kind: "folder", target: "Work", level: "always" }] });
    const shows = (folder: string) => [...w.$(`.lvl[aria-label="${folder}"]`)!.querySelectorAll("button")].map((b) => [b.getAttribute("aria-pressed") === "true", b.disabled]);
    // Always, When relevant, Never
    expect(shows("Work/Private")).toEqual([[true, false], [false, true], [false, true]]);
    expect(w.page()!.textContent).toContain(BS.notesFrom("Always", "Work", false));
    // Work holds no note of its own, and still has a row that turns both off
    await click(w.$('.lvl[aria-label="Work"] button:nth-child(3)'));
    expect(w.hub.calls.at(-1)).toEqual(["access_set", { agent: "rev", kind: "folder", target: "Work", level: "never" }]);
    await w.hub.resolve("access_set", undefined, { rules: [] });
    expect(shows("Work/Private")).toEqual([[false, false], [false, false], [true, false]]);
    // a rule of its own goes on top of what the parent gives
    expect(effectiveLevel({ Work: "relevant", "Work/Private": "always" }, "Work/Private")).toEqual({ level: "always", floor: "relevant", from: "Work" });
    expect(effectiveLevel({ Wor: "always", "Work/Private/x": "always" }, "Work/Private")).toEqual({ level: "never", floor: "never", from: undefined });
  });

  test("levels are asked one at a time and drawn from the answer (I75)", async () => {
    const w = await open();
    await w.hub.resolve("note_list", undefined, { notes: [{ folder: "Home", shared: true }] });
    await w.hub.resolve("access_get", undefined, { rules: [] });
    const at = (n: number) => w.$<HTMLButtonElement>(`.lvl[aria-label="Home"] button:nth-child(${n})`)!;
    await click(at(1));
    await click(at(2));
    expect(w.hub.count("access_set")).toBe(1);
    await w.hub.resolve("access_set", undefined, { rules: [{ agent: "rev", kind: "folder", target: "Home", level: "always" }] });
    expect(w.hub.count("access_set")).toBe(2);
    await w.hub.reject("access_set", undefined, "internal");
    expect(at(1).getAttribute("aria-pressed")).toBe("true");
    expect(w.page()!.textContent).toContain(BS.failed);
  });

  test("switches end on what was saved, also when an earlier save failed (I76)", async () => {
    const w = await open();
    await w.hub.resolve("mcp_servers_list", undefined, [{ name: "alpha" }, { name: "beta" }]);
    const sw = (name: string) => w.$(`.sw[aria-label="${BS.use(name)}"]`)!;
    await click(sw("alpha"));
    await click(sw("beta"));
    await w.hub.reject("bot_save", undefined, "internal");
    await w.hub.resolve("bot_save", undefined, { ...REV, mcp: ["alpha", "beta"] });
    expect([sw("alpha"), sw("beta")].map((s) => s.getAttribute("aria-checked"))).toEqual(["true", "true"]);
    expect(w.page()!.textContent).not.toContain(BS.failed);
  });

  test("a failed delete says nothing changed only when the list confirms it, and the Codex line stays (I77)", async () => {
    const w = await open();
    await click(w.button(BS.deleteOpen));
    await w.hub.resolve("bot_chats", undefined, { chats: [], next: null, total: 1 });
    await w.hub.resolve("bot_chats", undefined, { chats: [], next: null, total: 0 });
    await typeIn(w.$<HTMLInputElement>(".bot-ask input")!, "Review");
    await click(w.button(BS.delete(1)));
    await w.hub.reject("bot_delete", undefined, "internal");
    await w.hub.reject("bot_list", undefined, "internal");
    expect(w.page()!.textContent).toContain(BS.deleteFailed);
    expect(w.page()!.textContent).not.toContain(BS.nothingChanged);
    await click(w.button(BS.delete(1)));
    await w.hub.resolve("bot_delete", undefined, { deleted: false, chatsLeft: 1, why: ["not_listed"] });
    await w.hub.resolve("bot_list", undefined, listing([{ ...REV, deleting: true }]));
    expect(w.$(".bot-ask")!.textContent).toContain(BS.codexPart);
    await click(w.button(BS.retry));
    await w.hub.resolve("bot_delete", undefined, { deleted: false, chatsLeft: 1, why: ["not_signed_in"] });
    expect(w.$(".bot-ask")!.textContent).toContain(BS.codexPart);
  });

  test("the folder window's answer is dropped once the page is closed (I78)", async () => {
    const w = await open();
    await click(w.button(BS.choose));
    await w.leave();
    expect(w.page()).toBeNull();
    await w.hub.resolve("chat_choose_folder", undefined, "/tmp/sample");
    expect(w.hub.count("bot_save")).toBe(0);
  });

  test("Default: no fields and no delete", async () => {
    const w = await open("default");
    expect(w.page()!.textContent).toContain(BS.defaultLead);
    expect(w.$("[data-field]")).toBeNull();
    expect(w.button(BS.deleteOpen)).toBeUndefined();
  });
});
