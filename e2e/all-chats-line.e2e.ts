// S28 round 3 (direction A) in the real built page (WebKit) with a fake Tauri: the model's "save for all chats" is ONE flat
// line (no box), at 1200 and 420 px: Cancel first and focused with its ring after a key, Esc cancels, Save leaves the saved
// line 8 px under it. A chat with no folder shows one muted warning. Sample data only.
import { expect, test, type Page } from "@playwright/test";
import { argsOf, emit, fakeTauri, settle } from "./fake-tauri.ts";

const pane = "section.pane:not([hidden])";
const NOTE = "Keep answers short.";
const ANSWER = "I’ll save that for every chat once you confirm.";
const SHOTS = process.env.SHOTS_DIR; // set to keep the screenshots for review

async function asked(page: Page, width: number, folder: string | null) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 760 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "c1", folder });
  const box = page.locator(`${pane} textarea`);
  await expect(box).toBeEnabled();
  await box.fill("Please save this to memory for all chats: keep answers short.");
  await box.press("Enter");
  await expect(page.locator(`${pane} header .status`)).toHaveText(/· Working$/);
  await emit(page, "chat://suggestion", { chat: "c1", turn: 1, suggestionId: "s1", text: NOTE, model: true });
  await settle(page, "chat_send", true, { turn: 1, text: ANSWER, parts: [ANSWER] });
  await expect(page.locator(`${pane} header .status`)).toHaveText(/· Ready$/);
  return page.locator(`${pane} [data-testid=suggest-card]`);
}

for (const width of [1200, 420]) {
  test(`at ${width} the all-chats question is one flat line: Cancel first with its ring, 28 px buttons, the no-folder warning, nothing past the edge`, async ({ page }) => {
    const line = await asked(page, width, null);
    await expect(line).toBeVisible();
    await expect(line).toHaveAttribute("aria-label", "Save to memory for all chats?");
    await expect(line.locator(".tgt")).toHaveText(`“${NOTE}”`);
    // no box: no border, no outline shadow, no card
    const look = await line.evaluate((e) => { const c = getComputedStyle(e); return [c.borderTopWidth, c.boxShadow, e.matches(".ask-card")]; });
    expect(look).toEqual(["0px", "none", false]);
    await expect(line.locator(".warn")).toHaveText(["This chat has no folder, so every new chat will read it."]);
    const cancel = line.getByRole("button", { name: "Cancel: don’t save to memory" });
    const save = line.getByRole("button", { name: "Save to memory for all chats" });
    await expect(cancel).toBeFocused();
    expect(await line.locator("button").evaluateAll((bs) => bs.map((b) => [b.textContent, Math.round(b.getBoundingClientRect().height)]))).toEqual([["CancelEsc", 28], ["Save", 28]]);
    // 8 px between the buttons; at 1200 they sit at the right edge of the line (where Undo will be), at 420 on their own row
    const [c, v] = [(await cancel.boundingBox())!, (await save.boundingBox())!];
    expect(v.x - (c.x + c.width), "gap between Cancel and Save").toBeGreaterThanOrEqual(8);
    if (width > 560) expect(v.x + v.width).toBeGreaterThan(width * 0.75);
    // the focus ring shows after a first key, not before (the other cards' rule)
    await expect(cancel).toHaveAttribute("data-ring", "off");
    await expect(cancel).toHaveCSS("outline-style", "none");
    await page.keyboard.press("Shift");
    await expect(cancel).toHaveAttribute("data-ring", "on");
    await expect(cancel).toHaveCSS("outline-style", "solid");
    await expect(save).toBeVisible();
    const b = (await line.boundingBox())!;
    expect(b.x).toBeGreaterThanOrEqual(0);
    expect(b.x + b.width).toBeLessThanOrEqual(width);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/allchats-line-wait-${width}.png` });
  });

  test(`at ${width} a chat with a folder shows no warning; Esc cancels: the muted not-saved line, nothing saved`, async ({ page }) => {
    const line = await asked(page, width, "/Users/x/Projects/demo-app");
    await expect(line.locator(".warn")).toHaveCount(0);
    await page.keyboard.press("Escape");
    expect(await argsOf(page, "memory_suggestion_dismiss")).toEqual({ chat: "c1", suggestionId: "s1" });
    await settle(page, "memory_suggestion_dismiss", true, undefined);
    await expect(line).toHaveCount(0);
    const off = page.locator(`${pane} [data-testid=mem-line]`);
    await expect(off).toContainText("Not saved to memory");
    await expect(off).toContainText("Cancelled");
    await expect(off.locator("button")).toHaveCount(0);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/allchats-line-cancel-${width}.png` });
  });

  test(`at ${width} Save leaves the saved line with Undo`, async ({ page }) => {
    const line = await asked(page, width, null);
    await line.getByRole("button", { name: "Save to memory for all chats" }).click();
    expect(await argsOf(page, "memory_suggestion_save")).toEqual({ chat: "c1", suggestionId: "s1" });
    await settle(page, "memory_suggestion_save", true, { id: "0000000000000001", text: NOTE, updatedAt: 1 });
    await expect(line).toHaveCount(0);
    const saved = page.locator(`${pane} [data-testid=mem-line]`);
    await expect(saved).toContainText(`Saved to memory for all chats“${NOTE}”`);
    await expect(saved.getByRole("button", { name: "Undo" })).toBeVisible();
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/allchats-line-saved-${width}.png` });
  });
}
