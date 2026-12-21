// S11 PR 3 in the real built page (WebKit) with a fake Tauri: the card for a note Codex suggests, at 1200 and 420 px
// wide and 480 px high, with the longest note (500 characters, ending in one 135-character word). Sample data only.
import { expect, test, type Page } from "@playwright/test";
import { argsOf, emit, fakeTauri, settle } from "./fake-tauri.ts";

const DIR = "/Users/x/Projects/demo-app";
const pane = "section.pane:not([hidden])";
const ANSWER = "Done: 20 sample rows are in fixtures/demo.json. Run `pnpm seed` to load them.";
// 500 characters: words, then one long unbroken run (a path or token-like word must still wrap)
const LONGEST = `${"The demo data lives in fixtures/demo.json; regenerate it with pnpm seed. ".repeat(5)}${"x".repeat(200)}`.slice(0, 500);
const SHOTS = process.env.SHOTS_DIR; // set to keep the screenshots for review

async function answered(page: Page, width: number, notes: string[]) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 480 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "c1", folder: DIR });
  const box = page.locator(`${pane} textarea`);
  await expect(box).toBeEnabled();
  await box.fill("Seed the demo table with sample rows");
  await box.press("Enter");
  await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Working");
  for (const [i, text] of notes.entries()) await emit(page, "chat://suggestion", { chat: "c1", turn: 1, suggestionId: `s${i}`, text, folder: "demo-app" });
  await settle(page, "chat_send", true, { turn: 1, text: ANSWER, parts: [ANSWER] });
  await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Ready");
  await ended(page);
}

/** The turn has ended under the card: no waiting line, no stream mark; the "⋯" there is the reply's More menu (S9) */
async function ended(page: Page) {
  await expect(page.locator(`${pane} .codex .wait, ${pane} .codex .mark`)).toHaveCount(0);
  const more = page.locator(`${pane} .reply.latest .acts .reply-more`);
  await expect(more).toBeVisible();
  await expect(more).toHaveAttribute("aria-label", "More");
}

/** Nothing of the card reaches past the window's edge or makes the page scroll sideways */
async function fits(page: Page, width: number) {
  const card = page.locator(`${pane} [data-testid=suggest-card]`);
  const b = (await card.boundingBox())!;
  expect(b.x).toBeGreaterThanOrEqual(0);
  expect(b.x + b.width).toBeLessThanOrEqual(width);
  const over = await card.evaluate((c) => [...c.querySelectorAll("*")].filter((e) => e.getBoundingClientRect().right > c.getBoundingClientRect().right + 0.5).length);
  expect(over).toBe(0);
  expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
}

for (const width of [1200, 420]) {
  test(`the suggestion card at ${width}×480: the longest note, Dismiss first, Esc, Edit with its counter, an error`, async ({ page }) => {
    await answered(page, width, [LONGEST, "Run pnpm seed to load it."]);
    const card = page.locator(`${pane} [data-testid=suggest-card]`);
    await expect(card).toBeVisible();
    await expect(card.locator("h2")).toHaveText("Remember this for demo-app?");
    await expect(card.locator(".ask-more")).toHaveText("1 more suggestion after this one");
    const dismiss = card.getByRole("button", { name: "Dismiss" });
    await expect(dismiss).toBeFocused();
    await expect(dismiss).toHaveAttribute("data-ring", "off");
    // 28 px buttons, Dismiss first
    const heights = await card.locator(".ask-btns button").evaluateAll((bs) => bs.map((b) => [b.textContent, Math.round(b.getBoundingClientRect().height)]));
    expect(heights).toEqual([["Dismiss", 28], ["Edit", 28], ["Accept", 28]]);
    await fits(page, width);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/suggest-${width}.png` });

    // Edit: the field holds the whole note, the counter is under it, the card still fits
    await card.getByRole("button", { name: "Edit" }).click();
    const field = card.getByRole("textbox", { name: "Memory" });
    await expect(field).toBeFocused();
    await expect(field).toHaveValue(LONGEST);
    await expect(card.locator(".ask-count")).toHaveText("500 / 500");
    await fits(page, width);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/suggest-edit-${width}.png` });
    await field.press("End");
    await field.pressSequentially("!");
    await expect(card.locator(".ask-count")).toHaveText("501 / 500");
    await expect(card.getByRole("button", { name: "Save memory" })).toBeDisabled();
    await field.press("Backspace");
    await card.getByRole("button", { name: "Save memory" }).click();
    expect(await argsOf(page, "memory_suggestion_save")).toEqual({ chat: "c1", suggestionId: "s0", text: LONGEST });
    await settle(page, "memory_suggestion_save", false, { kind: "memory_full", message: "full" });
    const alert = card.getByRole("alert");
    await expect(alert).toHaveText("Memory for demo-app is full (8,192 bytes). Shorten or delete a memory on the Memory page, then try again.");
    await fits(page, width);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/suggest-full-${width}.png` });

    // Dismiss still works; Esc dismisses the next one; focus goes back to the box
    await card.getByRole("button", { name: "Dismiss" }).click();
    expect(await argsOf(page, "memory_suggestion_dismiss")).toEqual({ chat: "c1", suggestionId: "s0" });
    await expect(card.locator("q")).toHaveText("Run pnpm seed to load it.");
    await expect(card.getByRole("button", { name: "Dismiss" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(card).toHaveCount(0);
    await expect(page.locator(`${pane} textarea`)).toBeFocused();
    await expect(page.locator(`${pane} .codex p.after`)).toHaveText(["Dismissed", "Dismissed"]);
  });

  test(`at ${width} buttons that can't be pressed look it: all while saving, Accept when memory is full (UX/UI #94 round 2)`, async ({ page }) => {
    await answered(page, width, ["Answer in Thai."]);
    const card = page.locator(`${pane} [data-testid=suggest-card]`);
    const colors = () => card.locator(".ask-btns button, .ask-note").evaluateAll((es) => es.map((e) => getComputedStyle(e).color));
    const [dismiss, edit, accept, note] = await colors();
    expect(edit).toBe(accept);
    expect(edit).not.toBe(note); // pressable quiet buttons are ink, the note line is gray
    expect(dismiss).not.toBe(note);
    await card.getByRole("button", { name: "Accept" }).click();
    expect(await colors()).toEqual([note, note, note, note]); // waiting for the save: all three look off
    await settle(page, "memory_suggestion_save", false, { kind: "memory_full", message: "full" });
    await expect(card.getByRole("alert")).toBeVisible();
    expect(await colors()).toEqual([dismiss, edit, note, note]); // memory full: only Accept is off
  });

  test(`Accept at ${width}: saved, one line, the status stays Ready`, async ({ page }) => {
    await answered(page, width, ["Answer in Thai."]);
    const card = page.locator(`${pane} [data-testid=suggest-card]`);
    await card.getByRole("button", { name: "Accept" }).click();
    expect(await argsOf(page, "memory_suggestion_save")).toEqual({ chat: "c1", suggestionId: "s0" });
    await settle(page, "memory_suggestion_save", true, { id: "0000000000000001", text: "Answer in Thai.", updatedAt: 1 });
    await expect(card).toHaveCount(0);
    await expect(page.locator(`${pane} .codex p.after`)).toHaveText(["Saved to memory"]);
    await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Ready");
    await ended(page);
  });
}

// Tester #94 round 1: blocks 3, 6 and 2 in the real page
for (const width of [1200, 420]) {
  test(`at ${width}×480 Follow off (reading above) when a card comes: the reading position and focus stay (FLOW 6)`, async ({ page }) => {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 480 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "c1", folder: DIR });
    const box = page.locator(`${pane} textarea`);
    await box.fill("Explain the seed script");
    await box.press("Enter");
    const long = Array.from({ length: 30 }, (_, i) => `Paragraph ${i + 1}: the seed script reads fixtures/demo.json and writes 20 sample rows.`).join("\n\n");
    await settle(page, "chat_send", true, { turn: 1, text: long, parts: [long] });
    await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Ready");
    const main = page.locator(`${pane} main`);
    await main.evaluate((m) => { m.scrollTop = 145; m.dispatchEvent(new Event("scroll")); });
    expect(await main.evaluate((m) => m.scrollHeight - m.scrollTop - m.clientHeight)).toBeGreaterThan(48); // Follow off (FOLLOW_PX)
    const before = await page.evaluate(() => document.activeElement?.outerHTML.slice(0, 60));
    await emit(page, "chat://suggestion", { chat: "c1", turn: 1, suggestionId: "s0", text: LONGEST, folder: "demo-app" });
    const card = page.locator(`${pane} [data-testid=suggest-card]`);
    await expect(card).toHaveCount(1);
    await page.waitForTimeout(300); // a scroll or focus move would have happened by now
    expect(await main.evaluate((m) => m.scrollTop)).toBe(145);
    await expect(card.getByRole("button", { name: "Dismiss" })).not.toBeFocused();
    expect(await page.evaluate(() => document.activeElement?.outerHTML.slice(0, 60))).toBe(before);
  });

  test(`at ${width}×480 a card after a long answer (Follow on: the chat at its end): Dismiss is in view above the box before it gets focus`, async ({ page }) => {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 480 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "c1", folder: DIR });
    const box = page.locator(`${pane} textarea`);
    await box.fill("Explain the seed script");
    await box.press("Enter");
    const long = Array.from({ length: 30 }, (_, i) => `Paragraph ${i + 1}: the seed script reads fixtures/demo.json and writes 20 sample rows.`).join("\n\n");
    await settle(page, "chat_send", true, { turn: 1, text: long, parts: [long] });
    await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Ready");
    await emit(page, "chat://suggestion", { chat: "c1", turn: 1, suggestionId: "s0", text: LONGEST, folder: "demo-app" });
    const dismiss = page.locator(`${pane} [data-testid=suggest-card]`).getByRole("button", { name: "Dismiss" });
    await expect(dismiss).toBeFocused();
    const [b, m, f] = await Promise.all([dismiss, page.locator(`${pane} main`), page.locator(`${pane} footer`)].map((l) => l.boundingBox()));
    expect(b!.y).toBeGreaterThanOrEqual(m!.y);
    expect(b!.y + b!.height).toBeLessThanOrEqual(m!.y + m!.height);
    expect(b!.y + b!.height).toBeLessThanOrEqual(f!.y);
  });

  test(`at ${width}×480 a 200-character folder name with no spaces wraps inside the card title`, async ({ page }) => {
    const folder = "f".repeat(200);
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 480 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "c1", folder: DIR });
    const box = page.locator(`${pane} textarea`);
    await box.fill("Seed the demo table with sample rows");
    await box.press("Enter");
    await emit(page, "chat://suggestion", { chat: "c1", turn: 1, suggestionId: "s0", text: "Run pnpm seed to load it.", folder });
    await settle(page, "chat_send", true, { turn: 1, text: ANSWER, parts: [ANSWER] });
    const card = page.locator(`${pane} [data-testid=suggest-card]`);
    await expect(card.locator("h2")).toHaveText(`Remember this for ${folder}?`);
    await fits(page, width);
  });

  test(`at ${width} Esc in the box with a draft while a card is open: Dismiss, the draft stays, no Stop`, async ({ page }) => {
    await answered(page, width, ["Run pnpm seed to load it."]);
    const box = page.locator(`${pane} textarea`);
    await box.fill("my draft");
    await box.press("Escape");
    expect(await argsOf(page, "memory_suggestion_dismiss")).toEqual({ chat: "c1", suggestionId: "s0" });
    await expect(page.locator(`${pane} [data-testid=suggest-card]`)).toHaveCount(0);
    await expect(box).toHaveValue("my draft");
    await expect(box).toBeFocused();
    await expect(page.locator(`${pane} .codex p.after`)).toHaveText(["Dismissed"]);
  });
}
