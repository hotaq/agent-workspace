// S36 PR 5 in the real built page (WebKit) with a fake Tauri: the Rules section of Bot settings at 420 and 1200 px,
// by keyboard. Sample data only.
import { expect, type Page, test } from "@playwright/test";
import { argsOf, emit, fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.SHOTS_DIR; // set to keep the screenshots for review
const BOT = { id: "rev", name: "Review", role: "General", color: 1, chats: 0, unread: 0 };
const DEFAULT = { id: "default", name: "Default", role: "General", color: 8, chats: 0, unread: 0 };
const A = { id: "a", text: "ตอบเป็นภาษาไทยเสมอ" };
const B = { id: "b", text: "บอกชื่อไฟล์และเลขบรรทัดของทุกปัญหา" };
const NEW = "Ask before you change a file.";
const LONG = "Keep answers short and plain. ".repeat(7);
const pane = "section.pane:not([hidden])";

async function start(page: Page, width: number) {
  await fakeTauri(page);
  await page.addInitScript(() => { (globalThis as unknown as { isTauri: boolean }).isTauri = true; });
  await page.setViewportSize({ width, height: 760 });
  await page.goto("/");
  await settle(page, "bot_list", true, { bots: [DEFAULT, BOT], pins: [], hidden: 0, broken: [], partial: false });
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "c1", folder: null });
  await expect(page.locator(`${pane} textarea`)).toBeEnabled();
}

async function open(page: Page, width: number, name: string, rules: unknown[] | string) {
  await start(page, width);
  if (width <= 560) await page.locator("button.list-toggle:visible").click();
  await page.locator(`.bot-row[data-bot=${name === "Default" ? "default" : "rev"}]`).hover();
  await page.getByRole("button", { name: `More for ${name}` }).click();
  await page.getByRole("menuitem", { name: "Bot settings" }).click();
  if (typeof rules === "string") await settle(page, "rule_list", false, { kind: rules, message: "x" });
  else await settle(page, "rule_list", true, rules);
  await expect(page.getByRole("heading", { name: "Rules" })).toBeVisible();
}

/** Nothing sticks out of the window; keeps the picture when asked */
async function fits(page: Page, width: number, name: string) {
  const main = page.locator(".pane.settings main");
  expect(await main.evaluate((e) => e.scrollWidth - e.clientWidth), `${name} at ${width}`).toBeLessThanOrEqual(0);
  for (const el of await main.locator(".mem-row, .mem-panel, .mem-gone, .rule-err, .rule-bar button, .rule-full").all()) {
    const r = (await el.boundingBox())!;
    expect(r.x + r.width, `${name} at ${width}`).toBeLessThanOrEqual(width);
  }
  if (!SHOTS) return;
  await page.getByRole("heading", { name: "Rules" }).evaluate((e) => e.scrollIntoView({ block: "start" }));
  await page.waitForTimeout(150); // the focus ring comes a moment later
  await page.screenshot({ path: `${SHOTS}/${name}-${width}.png` });
}

/** WebKit on macOS leaves buttons out of Tab unless Alt is held */
const tab = (page: Page, back = false) => page.keyboard.press(back ? "Alt+Shift+Tab" : "Alt+Tab");

for (const width of [420, 1200]) {
  test(`${width} px: add, edit, refused, delete and Undo by keyboard`, async ({ page }) => {
    await open(page, width, "Review", [A, B]);
    const add = page.getByRole("button", { name: "Add rule" });
    const field = page.getByRole("textbox", { name: "Rule" });
    const save = page.getByRole("button", { name: "Save", exact: true });
    const cancel = page.getByRole("button", { name: "Cancel", exact: true });
    const del = page.getByRole("button", { name: "Delete", exact: true });
    const row = (id: string) => page.locator(`[data-row="${id}"]`);
    await expect(page.locator(".mem-row")).toHaveText([A.text, B.text]);
    await fits(page, width, "01-rules");

    await add.focus();
    await page.keyboard.press("Enter");
    await expect(field).toBeFocused();
    await expect(save).toBeDisabled();
    await fits(page, width, "02-adding");
    await page.keyboard.press("Escape");
    await expect(add).toBeFocused();
    await expect(page.locator(".pane.settings")).toHaveCount(1); // Esc closed the field, not the page

    await page.keyboard.press("Enter");
    await field.fill(LONG);
    await expect(save).toBeDisabled();
    await expect(page.locator(".rule-err")).toContainText("characters too long");
    await fits(page, width, "03-too-long");

    for (const [kind, said, shot] of [
      ["rule_secret", "Rule not saved. It looks like a password or key.", "04-refused-key"],
      ["rule_hidden", "Rule not saved. It has hidden characters.", "05-refused-hidden"],
      ["rule_same", "Already a rule", "06-refused-same"],
    ] as const) {
      await field.fill(""); // a change of the words clears the refusal
      await field.fill(NEW);
      await tab(page);
      await tab(page);
      await expect(save).toBeFocused();
      await page.keyboard.press("Enter");
      expect(await argsOf(page, "rule_create")).toEqual({ bot: "rev", text: NEW });
      await settle(page, "rule_create", false, { kind, message: "x" });
      await settle(page, "rule_list", true, [A, B]);
      await expect(field).toBeFocused();
      await expect(field).toHaveValue(NEW);
      await expect(page.locator(".rule-err")).toHaveText(said);
      await expect(save).toBeDisabled();
      await fits(page, width, shot);
    }

    // a failed write: the words stay and Save stays on
    await field.fill("");
    await field.fill(NEW);
    await expect(page.locator(".rule-err")).toHaveCount(0);
    await tab(page);
    await tab(page);
    await page.keyboard.press("Enter");
    await settle(page, "rule_create", false, { kind: "rule_not_saved", message: "x" });
    await expect(page.locator(".rule-err")).toHaveText("Couldn’t save this change. Try again.");
    await expect(field).toBeFocused();
    await expect(save).toBeEnabled();
    await fits(page, width, "07-not-saved");

    // a rule added in a chat meanwhile shows after this save, and both are kept
    const chat = { id: "x", text: "Use metric units." };
    const made = { id: "n", text: NEW };
    await tab(page);
    await tab(page);
    await page.keyboard.press("Enter");
    await settle(page, "rule_create", true, made);
    await settle(page, "rule_list", true, [A, B, chat, made]);
    await expect(add).toBeFocused();
    await expect(page.locator(".mem-row")).toHaveText([A.text, B.text, chat.text, made.text]);
    await fits(page, width, "08-added");

    await row("a").focus();
    await page.keyboard.press("Enter");
    await expect(field).toBeFocused();
    await expect(field).toHaveValue(A.text);
    await fits(page, width, "09-editing");
    await tab(page);
    await expect(del).toBeFocused();
    await tab(page);
    await expect(cancel).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(row("a")).toBeFocused();

    await page.keyboard.press("Enter");
    await tab(page);
    await page.keyboard.press("Enter");
    expect(await argsOf(page, "rule_delete")).toEqual({ bot: "rev", id: "a" });
    await settle(page, "rule_delete", true);
    await settle(page, "rule_list", true, [B, chat, made]);
    const undo = page.getByRole("button", { name: "Undo" });
    await expect(undo).toBeFocused();
    await fits(page, width, "10-deleted");

    await page.keyboard.press("Enter");
    await settle(page, "rule_list", true, [B, chat, made]); // Undo reads the file first, for the rule's place
    expect(await argsOf(page, "rule_create")).toEqual({ bot: "rev", text: A.text, at: 0 });
    await settle(page, "rule_create", false, { kind: "rule_not_saved", message: "x" });
    await settle(page, "rule_list", true, [B, chat, made]);
    await expect(page.locator(".mem-gone .rule-err")).toHaveText("Not undone. Try again.");
    await fits(page, width, "11-undo-failed");
    await undo.focus();
    await page.keyboard.press("Enter");
    await settle(page, "rule_list", true, [B, chat, made]);
    await settle(page, "rule_create", true, { id: "a2", text: A.text });
    await settle(page, "rule_list", true, [{ id: "a2", text: A.text }, B, chat, made]);
    await expect(row("a2")).toBeFocused();
  });

  test(`${width} px: no rules, then 20 of 20`, async ({ page }) => {
    await open(page, width, "Review", []);
    await expect(page.getByText("No rules yet.")).toBeVisible();
    await fits(page, width, "12-empty");
    await page.getByRole("button", { name: "Add rule" }).focus();
    await page.keyboard.press("Enter");
    await page.getByRole("textbox", { name: "Rule" }).fill(NEW);
    await tab(page);
    await tab(page);
    await page.keyboard.press("Enter");
    const twenty = Array.from({ length: 20 }, (_, i) => ({ id: `r${i}`, text: `Sample rule number ${i + 1}.` }));
    await settle(page, "rule_create", true, twenty[0]);
    await settle(page, "rule_list", true, twenty);
    const add = page.getByRole("button", { name: "Add rule" });
    await expect(add).toBeFocused();
    await expect(add).toHaveAttribute("aria-disabled", "true");
    await page.keyboard.press("Enter");
    await expect(page.getByRole("textbox", { name: "Rule" })).toHaveCount(0);
    await page.setViewportSize({ width, height: 1400 });
    await fits(page, width, "13-twenty");
  });

  test(`${width} px: a refused rules.json: Try again, Show in Finder`, async ({ page }) => {
    await open(page, width, "Review", "rule_unreadable");
    const again = page.getByRole("button", { name: "Try again" });
    const show = page.getByRole("button", { name: "Show in Finder" });
    await expect(page.getByRole("alert")).toHaveText("Thoth can’t read Review’s rules. New chats start without them until this is fixed.");
    await expect(page.getByText("Still not working?")).toBeVisible();
    await expect(page.getByRole("button", { name: "Add rule" })).toHaveCount(0);
    await fits(page, width, "14-unread");

    await again.focus();
    await tab(page);
    await expect(show).toBeFocused();
    await page.keyboard.press("Enter");
    expect(await argsOf(page, "rule_reveal")).toEqual({}); // no path goes to Rust
    await settle(page, "rule_reveal", false, { kind: "rule_not_shown", message: "x" });
    await settle(page, "rule_list", false, { kind: "rule_unreadable", message: "x" });
    await expect(page.getByText("Finder didn’t open. Click Show in Finder again.")).toBeVisible();
    await fits(page, width, "15-finder-failed");

    await again.focus();
    await page.keyboard.press("Enter");
    await settle(page, "rule_list", true, []);
    await expect(page.getByRole("button", { name: "Add rule" })).toBeFocused();
    await fits(page, width, "16-moved-away");
  });

  test(`${width} px: another refused file has no Finder button`, async ({ page }) => {
    await open(page, width, "Review", "bot_unreadable");
    await expect(page.getByRole("button", { name: "Try again" })).toBeVisible();
    await expect(page.getByRole("button", { name: "Show in Finder" })).toHaveCount(0);
    await fits(page, width, "17-unread-other");
  });

  test(`${width} px: Default has its rules under Role`, async ({ page }) => {
    await open(page, width, "Default", [A]);
    await expect(page.getByText("Default is the bot Thoth starts with.")).toBeVisible();
    await fits(page, width, "18-default");
  });

  for (const name of ["Review", "Default"]) test(`${width} px: ${name}: a rule typed and not saved keeps the page and the field`, async ({ page }) => {
    await open(page, width, name, [A, B]);
    const field = page.getByRole("textbox", { name: "Rule" });
    const out = width <= 560 ? page.locator(".pane.settings header").getByRole("button").first() : page.locator(".pane.settings .memory-close");
    const held = page.getByRole("alert").filter({ hasText: "Save or cancel this one first." });
    await page.locator('[data-row="a"]').click();
    await field.fill(NEW);
    // another row and Add rule
    for (const other of [page.locator('[data-row="b"]'), page.getByRole("button", { name: "Add rule" })]) {
      await other.click();
      await expect(field).toHaveValue(NEW);
      await expect(field).toBeFocused();
      await expect(held).toBeVisible();
    }
    await fits(page, width, `20-held-${name.toLowerCase()}`);
    // the page's own way out, by pointer and by Esc from outside the field
    await out.click();
    await expect(field).toBeFocused();
    await page.locator(".pane.settings h2").focus();
    await page.keyboard.press("Escape");
    await expect(field).toBeFocused();
    await expect(field).toHaveValue(NEW);
    // the sidebar: the chat list gets out of the way of the reason
    if (width <= 560) await page.keyboard.press("Meta+Backslash");
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    if (width <= 560) await expect(page.locator("nav.chats")).toHaveCount(0);
    await expect(field).toBeFocused();
    await expect(field).toHaveValue(NEW);
    expect(await page.evaluate(() => (window as unknown as { __fake: { pending: { cmd: string }[] } }).__fake.pending.filter((p) => /^rule_(create|update|delete)$/.test(p.cmd)).length)).toBe(0);
    // Esc in the field drops the words, and the page lets go
    await page.keyboard.press("Escape");
    await out.click();
    await expect(page.locator(".pane.settings")).toHaveCount(0);
  });

  test(`${width} px: a rule that can't be saved still says why after another row is pressed`, async ({ page }) => {
    await open(page, width, "Review", [A, B]);
    const field = page.getByRole("textbox", { name: "Rule" });
    const save = page.getByRole("button", { name: "Save", exact: true });
    const other = page.locator('[data-row="b"]');
    await page.locator('[data-row="a"]').click();
    await field.fill(NEW);
    await save.click();
    await settle(page, "rule_update", false, { kind: "rule_secret", message: "x" });
    await settle(page, "rule_list", true, [A, B]);
    for (const [words, said, shot] of [
      [NEW, "Rule not saved. It looks like a password or key.", "21-held-refused"],
      [LONG, `${[...LONG.trim()].length - 200} characters too long. Make it shorter to save it.`, "22-held-too-long"],
    ] as const) {
      await field.fill(words);
      await other.click();
      await expect(page.getByRole("alert")).toHaveText(said);
      await expect(field).toHaveValue(words);
      await expect(field).toBeFocused();
      await expect(save).toBeDisabled();
      await fits(page, width, shot);
    }
  });

  test(`${width} px: a rule opened and not changed, or one whose file can't be read, lets the page go`, async ({ page }) => {
    await open(page, width, "Review", [A]);
    const out = width <= 560 ? page.locator(".pane.settings header").getByRole("button").first() : page.locator(".pane.settings .memory-close");
    await page.locator('[data-row="a"]').click();
    await out.click();
    await expect(page.locator(".pane.settings")).toHaveCount(0);

    if (width <= 560) await page.locator(".bot-row[data-bot=rev]").waitFor();
    await page.locator(".bot-row[data-bot=rev]").hover();
    await page.getByRole("button", { name: "More for Review" }).click();
    await page.getByRole("menuitem", { name: "Bot settings" }).click();
    await settle(page, "rule_list", true, [A]);
    await page.getByRole("button", { name: "Add rule" }).click();
    await page.getByRole("textbox", { name: "Rule" }).fill(NEW);
    await page.getByRole("button", { name: "Save", exact: true }).click();
    // leaving while the save is on its way waits for it, and the answer is that the file can't be read
    await out.click();
    await expect(page.locator(".pane.settings")).toHaveCount(1);
    await settle(page, "rule_create", false, { kind: "rule_unreadable", message: "x" });
    await expect(page.locator(".pane.settings")).toHaveCount(0);
  });

  test(`${width} px: a held Enter or the second click of a double click on Delete only deletes`, async ({ page }) => {
    await open(page, width, "Review", [A, B]);
    const del = page.getByRole("button", { name: "Delete", exact: true });
    const creates = () => page.evaluate(() => (window as unknown as { __fake: { pending: { cmd: string }[] } }).__fake.pending.filter((p) => p.cmd === "rule_create").length);
    await page.locator('[data-row="a"]').click();
    await del.focus();
    await page.keyboard.down("Enter");
    await settle(page, "rule_delete", true);
    await settle(page, "rule_list", true, [B]);
    await expect(page.getByRole("button", { name: "Undo" })).toBeFocused();
    await page.keyboard.down("Enter"); // still held: a repeat
    await page.keyboard.up("Enter");
    expect(await creates()).toBe(0);

    await page.locator('[data-row="b"]').click();
    const at = (await del.boundingBox())!;
    const [x, y] = [at.x + at.width / 2, at.y + at.height / 2];
    await page.mouse.click(x, y);
    await settle(page, "rule_delete", true);
    await settle(page, "rule_list", true, []);
    await page.mouse.down({ clickCount: 2 }); // the second press of a double click, over what moved there
    await page.mouse.up({ clickCount: 2 });
    await expect(page.getByRole("textbox", { name: "Rule" })).toHaveCount(0);
    expect(await creates()).toBe(0);
  });

  test(`${width} px: the chat says it started without rules, and quotes a rule that is one already`, async ({ page }) => {
    await start(page, width);
    const box = page.locator(`${pane} textarea`);
    await box.fill(A.text);
    await box.press("Enter");
    await expect(page.locator(`${pane} header .status`)).toHaveText(/· Working$/);
    await emit(page, "chat://rules-unread", { chat: "c1" });
    await emit(page, "chat://activity", { chat: "c1", turn: 1, item: "m0", kind: "memory", phase: "completed", status: "declined", detail: { tool: "rule_add", error: "rule_same", text: A.text } });
    await settle(page, "chat_send", true, { turn: 1, text: "ได้เลย", parts: ["ได้เลย"] });
    const lines = page.locator(`${pane} [data-testid=rule-line]`);
    await expect(lines.filter({ hasText: "This chat started without Default’s rules. Thoth can’t read them." })).toHaveCount(1);
    await expect(page.getByText(`Already a rule“${A.text}”`)).toBeVisible();
    expect(await page.locator(`${pane} main`).evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/19-chat-lines-${width}.png` });
  });
}
