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

async function open(id = "rev", rev = REV) {
  const hub = fakeHub(true);
  const host = await mountShell(hub, MAX_PANES, true);
  await hub.resolve("chat_list", undefined, { chats: [row("a", 0, "Old chat")], next: null });
  await hub.resolve("chat_new");
  await hub.resolve("chat_folders", undefined, NO_FOLDERS);
  await hub.resolve("bot_list", undefined, listing([rev]));
  const botRow = (of: string) => host.querySelector<HTMLButtonElement>(`nav [data-bot="${of}"]`);
  await key(botRow(id)!, { key: "F10", shiftKey: true });
  await click([...host.querySelectorAll('.bot-menu [role="menuitem"]')].find((e) => e.textContent === B.settings)!);
  await act(async () => void (await import("../features/bots/BotSettings.tsx")));
  await hub.resolve("bot_list", undefined, listing([rev])); // S35: read again on opening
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

  test("a category named like an object member shows its rule (I79)", async () => {
    const w = await open();
    const names = ["constructor", "toString", "__proto__"];
    await w.hub.resolve("note_list", undefined, { notes: names.map((folder) => ({ folder, shared: true })) });
    await w.hub.resolve("access_get", undefined, { rules: names.map((target) => ({ agent: "rev", kind: "folder", target, level: "always" })) });
    for (const name of names) expect(w.$(`.lvl[aria-label="${name}"] button:nth-child(1)`)!.getAttribute("aria-pressed")).toBe("true");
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
    // two presses, the first fails and the second is kept: nothing is left to say
    await click(at(2));
    await click(at(3));
    await w.hub.reject("access_set", undefined, "internal");
    await w.hub.resolve("access_set", undefined, { rules: [] });
    expect(w.page()!.textContent).not.toContain(BS.failed);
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
    await click(w.button(BS.chooseAnother));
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

  test("Open memory shows the bot's own tab beside its work folder, and closing comes back to the button", async () => {
    const w = await open("rev", { ...REV, folder: "/sample/demo-app" });
    await act(async () => w.button(BS.openMemory).focus());
    await click(w.button(BS.openMemory));
    const mem = () => w.$('section[aria-label="Memory"]')!;
    const tabs = () => [...mem().querySelectorAll<HTMLButtonElement>('[role="tab"]')];
    expect(tabs().map((t) => [t.textContent!.trim(), t.getAttribute("aria-selected")])).toEqual([["All chats", "false"], ["Review", "true"], ["demo-app", "false"]]);
    expect(w.hub.calls.filter(([c]) => c === "memory_list" || c === "memory_model_list")).toEqual([["memory_list", { bot: "rev" }], ["memory_model_list", { bot: "rev" }]]);
    await w.hub.resolve("memory_list", undefined, { notes: [], bytes: 0, limit: 8192 });
    await w.hub.resolve("memory_model_list", undefined, { notes: [{ id: "m1", text: "From a page", updatedAt: 0, engine: "codex", outside: true }], bytes: 0, limit: 8192 });
    expect(mem().textContent).toContain("Only Review reads these.");
    await click(mem().querySelector('button[aria-label="More for this memory"]'));
    await click(mem().querySelector('.menu [role="menuitem"]'));
    expect(mem().querySelector(".pin-ask")!.textContent).toContain("Pin this? New chats with Review will read it first");
    const sees = mem().querySelector<HTMLDetailsElement>("details.sees")!;
    expect(sees.querySelector("summary")!.textContent).toBe("What a new chat with Review sees in demo-app");
    await act(async () => { sees.open = true; sees.dispatchEvent(new Event("toggle")); });
    expect(w.hub.calls.at(-1)).toEqual(["memory_preview", { folder: "/sample/demo-app", bot: "rev" }]);
    await key(tabs()[1]!, { key: "ArrowRight" });
    expect(tabs()[2]!.getAttribute("aria-selected")).toBe("true");
    expect(w.hub.calls.filter(([c]) => c === "memory_list").at(-1)).toEqual(["memory_list", { folder: "/sample/demo-app" }]);
    await key(tabs()[2]!, { key: "ArrowRight" });
    expect(tabs()[0]!.getAttribute("aria-selected")).toBe("true");
    await key(tabs()[0]!, { key: "Escape" });
    await act(async () => {});
    expect(w.page()).not.toBeNull();
    expect(document.activeElement).toBe(w.button(BS.openMemory));
  });

  test("a refused bots file shows its sentence on the bot's tab, with nothing to add to", async () => {
    const w = await open();
    await click(w.button(BS.openMemory));
    await w.hub.reject("memory_list", undefined, "bot_unsafe", { path: "bots.json" });
    const panel = w.$('section[aria-label="Memory"] [role="tabpanel"]')!.textContent;
    expect(panel).toContain(B.unsafe);
    expect(panel).toContain(B.unsafeFile("bots.json"));
    expect(panel).not.toContain("No memories yet");
    expect(panel).not.toContain("Add a memory");
  });

  const HOME = "/Users/x";
  const OWN = `${HOME}/Thoth/Bots/Review`, PROJECT = `${HOME}/Projects/demo-app`;
  const fullPath = (w: Awaited<ReturnType<typeof open>>) => [...w.page()!.querySelectorAll("*")].some((e) => [e.textContent, e.getAttribute("title"), e.getAttribute("aria-label")].some((t) => t?.includes(HOME)));
  const workRow = (w: Awaited<ReturnType<typeof open>>) => [...w.page()!.querySelectorAll<HTMLElement>(".bot-line")].find((e) => e.textContent!.startsWith(BS.workFolder))!;
  const buttons = (row: HTMLElement) => [...row.querySelectorAll("button")].map((b) => b.textContent);

  test.each([
    ["not made yet", {}, BS.ownLater, [BS.chooseAnother]],
    ["made", { ownFolder: OWN }, "~/Thoth/Bots/Review", [BS.chooseAnother]],
  ])("S35: the Work folder row, the bot's own folder %s", async (_, over, text, expected) => {
    const w = await open("rev", { ...REV, ...over });
    expect(workRow(w).querySelector("small")!.textContent).toBe(text);
    expect(buttons(workRow(w))).toEqual(expected);
    expect(fullPath(w)).toBe(false);
  });

  test("S35: Use bot’s folder takes a project folder away and leaves the focus on Choose another…", async () => {
    const w = await open("rev", { ...REV, folder: PROJECT, ownFolder: OWN });
    expect(workRow(w).querySelector("small")!.textContent).toBe("~/Projects/demo-app");
    expect(buttons(workRow(w))).toEqual([BS.change, BS.useOwn]);
    expect(fullPath(w)).toBe(false);
    await click(w.button(BS.useOwn));
    expect(w.hub.calls.at(-1)![1]).toMatchObject({ bot: "rev", folder: "" });
    expect(document.activeElement).toBe(w.button(BS.chooseAnother));
    expect(workRow(w).querySelector("small")!.textContent).toBe("~/Thoth/Bots/Review");
    // the save fails: the project folder comes back, with why
    await w.hub.reject("bot_save", undefined, "internal");
    expect(workRow(w).querySelector("small")!.textContent).toBe("~/Projects/demo-app");
    expect(workRow(w).textContent).toContain(BS.failed);
  });

  test.each([
    ["no folder", {}, ""],
    ["its own", { ownFolder: OWN }, " So does the folder ~/Thoth/Bots/Review, with all its files."],
    ["a project folder", { folder: PROJECT }, " So does the folder ~/Projects/demo-app, with all its files."],
    ["both", { ownFolder: OWN, folder: PROJECT }, " So do the folders ~/Thoth/Bots/Review and ~/Projects/demo-app, with all their files."],
    ["its own chosen as the project", { ownFolder: OWN, folder: OWN }, " So does the folder ~/Thoth/Bots/Review, with all its files."],
  ])("S35: the delete box says which folders stay: %s", async (_, over, kept) => {
    const w = await open("rev", { ...REV, ...over });
    await click(w.button(BS.deleteOpen));
    await w.hub.resolve("bot_chats", undefined, { chats: [], next: null, total: 1 });
    await w.hub.resolve("bot_chats", undefined, { chats: [], next: null, total: 0 });
    expect(w.$(".bot-ask p")!.textContent).toBe(`1 chat and its memory will be deleted. This can’t be undone. Your notes stay.${kept}`);
    expect(fullPath(w)).toBe(false);
  });
});
