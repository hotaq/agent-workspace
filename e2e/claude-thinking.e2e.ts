// S23 in the real built page (WebKit) with a fake Tauri: the Thinking slider of a started Claude chat at 1200 and 420 px
// wide. The pill is a button, the model rows can be picked (S37), the slider works with mouse and keys, and the
// focus goes where it should. Sample names only. SHOTS_DIR keeps a screenshot of each state.
import { expect, test, type Page } from "@playwright/test";
import { argsOf, fakeTauri, settle, openChats } from "./fake-tauri.ts";

const SHOTS = process.env.SHOTS_DIR;
const pane = "section.pane:not([hidden])";
const at = Math.floor(Date.now() / 1000);
const LEVELS = ["low", "medium", "high", "xhigh", "max"].map((effort) => ({ effort, description: null }));
const model = (id: string, name: string, defaultEffort: string) => ({ id, name, description: null, defaultEffort, isDefault: false, efforts: LEVELS });
const CLAUDE = [["claude-fable-5-2", "Claude Fable 5.2"], ["claude-opus-5-6", "Claude Opus 5.6"], ["claude-sonnet-5-6", "Claude Sonnet 5.6"], ["claude-haiku-5-5", "Claude Haiku 5.5"], ["claude-opus-5-5", "Claude Opus 5.5"], ["claude-sonnet-5-5", "Claude Sonnet 5.5"]].map(([id, name]) => model(id, name, "medium"));
const TURNS = [{ status: "completed", items: [{ kind: "user", text: "Plan a reading list (sample)" }, { kind: "answer", text: "Here is a sample list." }] }];

const picker = (page: Page) => page.locator(`${pane} .box .pick-in`);
const menu = (page: Page) => page.locator(`${pane} .pick-menu`);
const slider = (page: Page) => page.locator(`${pane} .pick-menu [role=slider]`);
const box = (page: Page) => page.locator(`${pane} textarea`);
const pending = (page: Page) => page.evaluate(() => (window as unknown as { __fake: { pending: { cmd: string }[] } }).__fake.pending.map((p) => p.cmd));

/** Opens the pill's menu; Claude's state is asked as it opens (ready: its models are listed) */
async function openMenu(page: Page) {
  await picker(page).click();
  await expect(menu(page)).toBeVisible();
  if ((await pending(page)).includes("claude_status")) await settle(page, "claude_status", true, "ready");
}

/** A saved Claude chat on Sonnet 5.5, an older model, opened (it has turns) */
async function setup(page: Page, width: number) {
  await fakeTauri(page);
  await page.addInitScript(() => { (globalThis as unknown as { isTauri: boolean }).isTauri = true; }); // the Mac app: Claude is on offer
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [{ chat: "a", title: "Plan a reading list", createdAt: at, updatedAt: at, engine: "claude" }], next: null });
  await settle(page, "chat_folders", true, { chats: [], partial: false });
  await settle(page, "chat_new", true, { chat: "new-1" });
  await openChats(page);
  await page.locator('li[data-managed-chat="a"] button.row').first().click();
  await settle(page, "chat_open", true, { chat: "a", engine: "claude", model: "claude-sonnet-5-5", loaded: false, turns: TURNS, lastTurn: 1 });
  await expect(box(page)).toBeEnabled();
  await settle(page, "claude_models_list", true, { models: CLAUDE });
  await page.waitForTimeout(200);
  for (const cmd of await pending(page)) if (cmd === "chat_model") await settle(page, "chat_model", true, { pick: null, inUse: { model: "claude-sonnet-5-5", effort: null } });
}
async function shot(page: Page, name: string, width: number) {
  if (!SHOTS) return;
  await page.waitForTimeout(400); // the menu fades in
  await page.screenshot({ path: `${SHOTS}/claude-thinking-${name}-${width}.png` });
}

for (const width of [1200, 420]) {
  test(`${width}: a started Claude chat: the pill reads the model and level, the menu has model rows to pick and a live slider`, async ({ page }) => {
    await setup(page, width);
    const b = picker(page);
    await expect(b).toHaveAttribute("aria-haspopup", "menu");
    await expect(b).toHaveAttribute("aria-label", "Model: Claude Sonnet 5.5, thinking: Medium. Change model");
    await expect(b.locator(".pe")).toHaveText("Medium");
    await expect(b.locator(".pm")).toBeVisible({ visible: width > 560 }); // 420: the level only
    await shot(page, "closed", width);

    await openMenu(page);
    const rows = menu(page).locator("[role=menuitemradio]");
    await expect(rows).toHaveCount(5); // the four offered ones, and the older one this chat is on (S37)
    for (let i = 0; i < 5; i++) await expect(rows.nth(i)).toBeEnabled();
    await expect(rows.nth(4)).toHaveText("Claude Sonnet 5.5Older model. Once you switch, you can’t go back.");
    await expect(rows.nth(4)).toHaveAttribute("aria-checked", "true");
    await expect(rows.nth(4)).toBeFocused();
    await expect(menu(page).locator(".eng-note")).toHaveText("To use Codex, start a new chat.");
    await expect(slider(page)).toHaveAttribute("aria-valuetext", "Medium");
    await expect(menu(page).locator(".gate-tk")).toHaveCount(5);
    const m = (await menu(page).boundingBox())!;
    const s = (await slider(page).boundingBox())!;
    expect([m.x >= 0, m.x + m.width <= width + 0.5, m.y >= 0, s.x >= m.x, s.x + s.width <= m.x + m.width + 0.5]).toEqual([true, true, true, true, true]);
    await shot(page, "open", width);
  });

  test(`${width}: arrow keys pick (the request is for this chat and model), Escape closes, Enter hands the focus to the box`, async ({ page }) => {
    await setup(page, width);
    await openMenu(page);
    await page.keyboard.press("Tab");
    await expect(slider(page)).toBeFocused();
    await page.keyboard.press("ArrowRight");
    expect(await argsOf(page, "chat_model_set")).toEqual({ chat: "a", model: "claude-sonnet-5-5", effort: "high" });
    await expect(slider(page)).toHaveAttribute("aria-valuetext", "High");
    await expect(picker(page)).toHaveAttribute("aria-label", "Model: Claude Sonnet 5.5, thinking: High. Change model");
    await settle(page, "chat_model_set", true, { model: "claude-sonnet-5-5", effort: "high" });
    await page.keyboard.press("End");
    await expect(slider(page)).toHaveAttribute("aria-valuetext", "Max");
    await settle(page, "chat_model_set", true, { model: "claude-sonnet-5-5", effort: "max" });
    await shot(page, "max", width);
    await page.keyboard.press("Escape");
    await expect(menu(page)).toHaveCount(0);
    await expect(picker(page)).toBeFocused();
    await picker(page).press("ArrowUp"); // opens again
    await expect(menu(page)).toBeVisible();
    if ((await pending(page)).includes("claude_status")) await settle(page, "claude_status", true, "ready");
    await page.keyboard.press("Tab");
    await expect(slider(page)).toBeFocused();
    await page.keyboard.press("Enter");
    await expect(menu(page)).toHaveCount(0);
    await expect(box(page)).toBeFocused();
  });

  test(`${width}: picking another model keeps the menu open, moves the focus to Thinking and keeps the older row to go back to`, async ({ page }) => {
    await setup(page, width);
    await openMenu(page);
    await menu(page).getByRole("menuitemradio", { name: "Claude Fable 5.2" }).click();
    expect(await argsOf(page, "chat_model_set")).toEqual({ chat: "a", model: "claude-fable-5-2", effort: "medium" });
    await settle(page, "chat_model_set", true, { model: "claude-fable-5-2", effort: "medium" });
    await expect(slider(page)).toBeFocused();
    await expect(picker(page)).toHaveAttribute("aria-label", "Model: Claude Fable 5.2, thinking: Medium. Change model");
    await expect(menu(page).locator("[role=menuitemradio]")).toHaveCount(5);
    const m = (await menu(page).boundingBox())!;
    expect([m.x >= 0, m.x + m.width <= width + 0.5, m.y >= 0]).toEqual([true, true, true]);
    await shot(page, "picked", width);
  });

  test(`${width}: a press on the slider jumps to a stop and picks it when let go; no model request is ever sent`, async ({ page }) => {
    await setup(page, width);
    await openMenu(page);
    const s = (await slider(page).boundingBox())!;
    await page.mouse.click(s.x + 11, s.y + s.height / 2); // the first stop
    expect(await argsOf(page, "chat_model_set")).toEqual({ chat: "a", model: "claude-sonnet-5-5", effort: "low" });
    await expect(slider(page)).toHaveAttribute("aria-valuetext", "Low");
    expect((await pending(page)).filter((c) => c === "chat_new_claude")).toEqual([]);
  });
}
