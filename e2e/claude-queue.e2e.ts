// S24 in the real built page (WebKit) with a fake Tauri: while a Claude answer runs, Tab queues the next message (the strip
// Codex has), Enter adds nothing, and the hint says so. Rust says what each engine can do (`chat_capabilities`).
// 1200 and 420 px wide, sample text only. SHOTS_DIR keeps a screenshot of each state.
import { expect, test, type Page } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.SHOTS_DIR;
const pane = "section.pane:not([hidden])";
const at = Math.floor(Date.now() / 1000);
const TURNS = [{ status: "completed", items: [{ kind: "user", text: "Plan a reading list (sample)" }, { kind: "answer", text: "Here is a sample list." }] }];
const LEVELS = ["low", "medium", "high", "xhigh", "max"].map((effort) => ({ effort, description: null }));
const model = (id: string, name: string) => ({ id, name, description: null, defaultEffort: "medium", isDefault: false, efforts: LEVELS });
const CLAUDE = [model("claude-opus-5-5", "Claude Opus 5.5"), model("claude-sonnet-5-5", "Claude Sonnet 5.5"), model("claude-haiku-5-5", "Claude Haiku 5.5")];
const box = (page: Page) => page.locator(`${pane} textarea`);
const hint = (page: Page) => page.locator(`${pane} .hint`);
const pending = (page: Page) => page.evaluate(() => (window as unknown as { __fake: { pending: { cmd: string }[] } }).__fake.pending.map((p) => p.cmd));

/** A saved Claude chat, opened; Rust says Claude can queue. Then a question is sent and its answer runs (never settled) */
async function working(page: Page, width: number) {
  await fakeTauri(page);
  await page.addInitScript(() => { (globalThis as unknown as { isTauri: boolean }).isTauri = true; }); // the Mac app: Claude is on offer
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [{ chat: "a", title: "Plan a reading list", createdAt: at, updatedAt: at, engine: "claude" }], next: null });
  await settle(page, "chat_folders", true, { chats: [], partial: false });
  await settle(page, "chat_new", true, { chat: "new-1" });
  if (width === 420) await page.locator("button.list-toggle:visible").click();
  await page.locator('li[data-managed-chat="a"] button.row').first().click();
  await settle(page, "chat_open", true, { chat: "a", engine: "claude", model: "claude-sonnet-5-5", loaded: false, turns: TURNS, lastTurn: 1 });
  await expect(box(page)).toBeEnabled();
  await settle(page, "claude_models_list", true, { models: CLAUDE }); // the pill reads the model and its level
  await page.waitForTimeout(200);
  for (const cmd of await pending(page)) if (cmd === "chat_model") await settle(page, "chat_model", true, { pick: null, inUse: { model: "claude-sonnet-5-5", effort: null } });
  while ((await pending(page)).includes("chat_capabilities")) await settle(page, "chat_capabilities", true, { codex: "midturn", claude: "queue" });
  await box(page).fill("Now a sample question");
  await box(page).press("Enter");
  await expect(page.locator(`${pane} .stop`)).toBeVisible();
}
async function shot(page: Page, name: string, width: number) {
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/claude-queue-${name}-${width}.png` });
}

for (const width of [1200, 420]) {
  test(`${width}: Tab queues for Claude into the strip; Enter adds nothing; the hint names Tab only`, async ({ page }) => {
    await working(page, width);
    await expect(page.locator(`${pane} .box .pick-in .pe`)).toHaveText("Medium"); // the pill: model and level (the level only at 420)
    await expect(hint(page)).toHaveClass(/\bsr\b/); // an empty box: the hint is for screen readers
    await expect(hint(page)).toHaveText("Esc to stop · Tab to queue");
    await box(page).fill("Then a sample follow-up");
    await expect(hint(page)).not.toHaveClass(/\bsr\b/);
    await expect(hint(page)).toHaveText("Tab queues it for later");
    await expect(hint(page)).toBeVisible();
    await expect(page.locator(`${pane} .steer-btn`)).toHaveCount(0);
    await shot(page, "hint", width);

    await box(page).press("Enter"); // adds nothing: no steer call, the text stays
    expect(await pending(page)).not.toContain("chat_steer");
    await expect(box(page)).toHaveValue("Then a sample follow-up");

    await box(page).press("Tab");
    await expect(box(page)).toHaveValue("");
    await expect(box(page)).toBeFocused();
    const strip = page.locator(`${pane} .queued`);
    await expect(strip).toBeVisible();
    await expect(strip.locator(".q-edit")).toContainText("Then a sample follow-up");
    await expect(strip.locator("button")).toHaveCount(2); // edit and remove; no "send now" (Claude cannot add to a running answer)
    const b = (await strip.boundingBox())!;
    expect(b.x >= 0 && b.x + b.width <= width + 0.5).toBe(true);
    await shot(page, "queued", width);

    await page.keyboard.press("Escape"); // Stop: the queued text goes back to the box
    await settle(page, "chat_stop", true, null);
    await settle(page, "chat_send", false, { kind: "stopped", message: "x" });
    await expect(strip).toHaveCount(0);
    await expect(box(page)).toHaveValue("Then a sample follow-up");
    await shot(page, "back", width);
  });
}
