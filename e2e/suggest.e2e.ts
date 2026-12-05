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
    const field = card.getByRole("textbox", { name: "Note" });
    await expect(field).toBeFocused();
    await expect(field).toHaveValue(LONGEST);
    await expect(card.locator(".ask-count")).toHaveText("500 / 500");
    await fits(page, width);
    await field.press("End");
    await field.pressSequentially("!");
    await expect(card.locator(".ask-count")).toHaveText("501 / 500");
    await expect(card.getByRole("button", { name: "Save note" })).toBeDisabled();
    await field.press("Backspace");
    await card.getByRole("button", { name: "Save note" }).click();
    expect(await argsOf(page, "memory_suggestion_save")).toEqual({ chat: "c1", suggestionId: "s0", text: LONGEST });
    await settle(page, "memory_suggestion_save", false, { kind: "memory_full", message: "full" });
    const alert = card.getByRole("alert");
    await expect(alert).toHaveText("Memory for demo-app is full (8,192 bytes). Shorten or delete a note on the Memory page, then try again.");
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

  test(`Accept at ${width}: saved, one line, the status stays Ready`, async ({ page }) => {
    await answered(page, width, ["Answer in Thai."]);
    const card = page.locator(`${pane} [data-testid=suggest-card]`);
    await card.getByRole("button", { name: "Accept" }).click();
    expect(await argsOf(page, "memory_suggestion_save")).toEqual({ chat: "c1", suggestionId: "s0" });
    await settle(page, "memory_suggestion_save", true, { id: "0000000000000001", text: "Answer in Thai.", updatedAt: 1 });
    await expect(card).toHaveCount(0);
    await expect(page.locator(`${pane} .codex p.after`)).toHaveText(["Saved to memory"]);
    await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Ready");
  });
}
