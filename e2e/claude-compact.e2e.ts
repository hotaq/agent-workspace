// S25 in the real built page (WebKit) with a fake Tauri (a mock: no Claude runs): `/compact` in a Claude chat, at 1200 and 420 px wide.
// The row is open, the pending line, the divider with the ring, each way it can end, and the rows and lines that wait or refuse.
// Sample text only. SHOTS_DIR keeps a screenshot of each state (file names start with "S25-mock").
import { expect, test, type Page } from "@playwright/test";
import { emit, fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.SHOTS_DIR;
const pane = "section.pane:not([hidden])";
const box = (page: Page) => page.locator(`${pane} textarea`);
const hint = (page: Page) => page.locator(`${pane} .hint`);
const menu = (page: Page) => page.locator(`${pane} .slash-pick`);
const shot = (page: Page, name: string, width: number) => (SHOTS ? page.screenshot({ path: `${SHOTS}/S25-mock-${name}-${width}.png`, animations: "disabled" }) : Promise.resolve());
const calls = (page: Page, cmd: string) => page.evaluate((c) => (window as unknown as { __fake: { pending: { cmd: string }[] } }).__fake.pending.filter((p) => p.cmd === c).length, cmd);
const at = Math.floor(Date.now() / 1000);
const FOLDER = "/work/demo-app";

/** A saved Claude chat with one exchange (turn 1), opened from the list; `folder`: a folder chat; `hold`: leave the open waiting (the chat is still starting) */
async function open(page: Page, width: number, { folder, hold = false }: { folder?: string; hold?: boolean } = {}) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [{ chat: "c", title: "A saved Claude chat", createdAt: at, updatedAt: at, engine: "claude", ...(folder ? { folder } : {}) }], next: null });
  await settle(page, "chat_folders", true, { chats: [], partial: false });
  await settle(page, "chat_new", true, { chat: "c1" });
  if (width === 420) await page.locator("button.list-toggle:visible").click();
  await page.locator('li[data-managed-chat="c"] button.row').click();
  if (hold) return;
  const turns = [{ status: "completed", items: [{ kind: "user", text: "Summarise the demo table" }, { kind: "answer", text: "Here is the summary." }] }];
  await settle(page, "chat_open", true, { chat: "c", engine: "claude", model: "claude-haiku-5-5", ...(folder ? { folder } : {}), loaded: false, turns, lastTurn: 1 });
  await expect(box(page)).toHaveAttribute("placeholder", "Ask Claude");
  await expect(box(page)).toBeEnabled();
}
async function run(page: Page) {
  await box(page).fill("/compact");
  await box(page).press("Enter");
  await expect.poll(() => calls(page, "chat_compact")).toBe(1);
}
const fits = (page: Page) => page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth);
/** The menu sits inside the window, left-aligned with the box, right above it */
async function placed(page: Page, width: number) {
  const m = (await menu(page).boundingBox())!;
  const b = (await page.locator(`${pane} .box`).boundingBox())!;
  expect(m.x).toBeGreaterThanOrEqual(0);
  expect(m.x + m.width).toBeLessThanOrEqual(width + 0.5);
  expect(m.y + m.height).toBeLessThanOrEqual(b.y + 1);
  expect(await fits(page)).toBe(true);
}

const failed = "Couldn’t compact the context. Your messages are unchanged. Type /compact to try again.";
const ENDS = [
  { kind: "timeout", text: failed, role: "alert", keeps: false },
  { kind: "turn_failed", text: failed, role: "alert", keeps: false },
  { kind: "compact_empty", text: "Nothing to compact yet. Send a message first.", role: "status", keeps: false },
  { kind: "stopped", text: "Compacting was stopped. Your messages are unchanged.", role: "alert", keeps: false },
  { kind: "busy", text: "Wait until this reply finishes, then press Enter again. Nothing was sent.", role: "status", keeps: true },
];

for (const width of [1200, 420]) {
  test(`${width} px: Claude: the row is open; Enter asks Rust once, the pending line shows, a message is blocked`, async ({ page }) => {
    await open(page, width);
    await box(page).fill("/");
    await expect(menu(page)).toBeVisible();
    const row = menu(page).getByRole("option", { name: /compact/ });
    await expect(row).not.toHaveAttribute("aria-disabled", "true");
    await expect(row).toHaveAttribute("aria-selected", "true");
    await expect(menu(page)).toContainText("Enter runs");
    await placed(page, width);
    await shot(page, "menu", width);
    await box(page).press("Enter");
    await expect.poll(() => calls(page, "chat_compact")).toBe(1);
    await expect(box(page)).toHaveValue("");
    await expect(menu(page)).toHaveCount(0);
    const line = page.locator(`${pane} .compacted`);
    await expect(line).toHaveText("Compacting the context…");
    await expect(line).toHaveAttribute("role", "status");
    expect(await line.evaluate((e) => e.getBoundingClientRect().width <= e.parentElement!.getBoundingClientRect().width)).toBe(true);
    await shot(page, "pending", width);
    await box(page).fill("hello");
    await box(page).press("Enter");
    expect(await calls(page, "chat_send")).toBe(0);
    await expect(box(page)).toHaveValue("hello");
    await expect(hint(page)).toHaveText("Wait until this reply finishes, then press Enter again. Nothing was sent.");
    expect(await fits(page)).toBe(true);
    await shot(page, "pending-blocked", width);
  });

  test(`${width} px: Claude: done: the divider has no numbers, the ring goes and comes back from chat://context, the box is empty`, async ({ page }) => {
    await open(page, width);
    await emit(page, "chat://context", { chat: "c", turn: 1, used: 215_000, window: 258_000 });
    await expect(page.locator(`${pane} .ctx`)).toHaveAttribute("aria-label", "Context 83% used · 215k of 258k tokens");
    await shot(page, "ring-before", width);
    await run(page);
    const line = page.locator(`${pane} .compacted`);
    await expect(line).toHaveText("Compacting the context…");
    const spin = page.locator(`${pane} .compacted .spin-s`);
    await expect(spin).toHaveCount(1);
    await expect(spin).toHaveAttribute("aria-hidden", "true");
    const pendingBox = (await line.boundingBox())!;
    const pendingTop = pendingBox.y;
    await emit(page, "chat://compacted", { chat: "c", turn: 1 });
    await expect(line).toHaveCount(1);
    await expect(line).toHaveText("Context compacted");
    // nothing jumps: the divider takes the pending line's place, below the reply and its actions ("…")
    expect(Math.abs((await line.boundingBox())!.y - pendingTop)).toBeLessThan(1);
    expect(Math.abs((await line.boundingBox())!.height - pendingBox.height)).toBeLessThan(1); // the spinner does not make the line taller
    await expect(spin).toHaveCount(0); // gone once the divider is there
    expect((await page.locator(`${pane} .reply .acts`).last().boundingBox())!.y).toBeLessThan(pendingTop);
    await expect(line).toHaveText("Context compacted");
    expect(await line.textContent()).not.toMatch(/\d/);
    await expect(page.locator(`${pane} .ctx`)).toHaveCount(0); // not the old 83 %, and no guess
    await emit(page, "chat://context", { chat: "c", turn: 1, used: 21_000, window: 258_000 });
    await settle(page, "chat_compact", true, null);
    await expect(line).toHaveCount(1);
    await expect(page.locator(`${pane} .ctx`)).toHaveAttribute("aria-label", "Context 8% used · 21k of 258k tokens");
    await expect(box(page)).toHaveValue("");
    await expect(hint(page)).not.toHaveAttribute("role", /.+/);
    const m = await line.evaluate((e) => ({ w: e.getBoundingClientRect().width, parent: e.parentElement!.getBoundingClientRect().width, h: e.getBoundingClientRect().height }));
    expect(m.w).toBeLessThanOrEqual(m.parent);
    expect(m.h).toBeLessThan(40); // one line
    expect(await fits(page)).toBe(true);
    await shot(page, "divider-ring", width);
  });

  for (const c of ENDS) {
    test(`${width} px: Claude: ${c.kind}: the line, ${c.keeps ? "the text stays" : "the box is empty"}, nothing is sent`, async ({ page }) => {
      await open(page, width);
      await run(page);
      await settle(page, "chat_compact", false, { kind: c.kind, message: "sample", chat: "c" });
      await expect(hint(page)).toHaveText(c.text);
      if (c.role) await expect(hint(page)).toHaveAttribute("role", c.role);
      await expect(box(page)).toHaveValue(c.keeps ? "/compact" : "");
      await expect(page.locator(`${pane} .compacted`)).toHaveCount(0); // the pending line is gone, and no divider
      expect(await calls(page, "chat_send")).toBe(0);
      expect(await fits(page)).toBe(true);
      await shot(page, c.kind, width);
    });
  }

  test(`${width} px: Claude: /compact with text, and any other /word: nothing is asked or sent, the text stays`, async ({ page }) => {
    await open(page, width);
    await box(page).fill("/compact keep the tests");
    await box(page).press("Enter");
    await expect(hint(page)).toHaveText("Type /compact on its own. Instructions after it aren’t supported yet. Nothing was sent.");
    await expect(box(page)).toHaveValue("/compact keep the tests");
    expect(await fits(page)).toBe(true);
    await shot(page, "args", width);
    await box(page).fill(" /compact");
    await box(page).press("Enter");
    await expect(hint(page)).toContainText("Type /compact on its own.");
    await box(page).fill("/model opus");
    await box(page).press("Enter");
    await expect(hint(page)).toHaveText("Only /compact works in Claude chats. Nothing was sent.");
    await expect(box(page)).toHaveValue("/model opus");
    expect(await fits(page)).toBe(true);
    await shot(page, "other-word", width);
    expect(await calls(page, "chat_compact")).toBe(0);
    expect(await calls(page, "chat_send")).toBe(0);
  });

  test(`${width} px: Claude: a reply is running: the row waits with the neutral reason; Enter and Tab keep /compact in the box`, async ({ page }) => {
    await open(page, width);
    await box(page).fill("Seed the demo table with sample rows");
    await box(page).press("Enter");
    await expect(page.locator(`${pane} .btn.stop`)).toBeVisible();
    await box(page).fill("/");
    await expect(menu(page)).toBeVisible();
    const row = menu(page).getByRole("option", { name: /compact/ });
    await expect(row).toHaveAttribute("aria-disabled", "true");
    await expect(row).toContainText("Wait until this reply finishes");
    await placed(page, width);
    const wraps = await row.locator("small").evaluate((e) => ({ over: e.scrollWidth > e.clientWidth + 1, lines: Math.round(e.getBoundingClientRect().height / parseFloat(getComputedStyle(e).lineHeight)) }));
    expect(wraps.over).toBe(false); // the words wrap inside the row, none is cut
    await shot(page, "busy-row", width);
    await box(page).fill("/compact");
    await box(page).press("Enter");
    await box(page).press("Tab");
    await expect(box(page)).toHaveValue("/compact");
    await expect(page.locator(`${pane} .queued`)).toHaveCount(0);
    expect(await calls(page, "chat_compact")).toBe(0);
  });

  test(`${width} px: Claude: the chat is still starting: the row waits with its own reason`, async ({ page }) => {
    await open(page, width, { hold: true });
    await box(page).fill("/");
    await expect(menu(page)).toBeVisible();
    const row = menu(page).getByRole("option", { name: /compact/ });
    await expect(row).toHaveAttribute("aria-disabled", "true");
    await expect(row).toContainText("Wait until this chat is ready");
    await placed(page, width);
    await shot(page, "starting-row", width);
    await box(page).fill("/compact");
    await box(page).press("Enter");
    expect(await calls(page, "chat_compact")).toBe(0);
    await expect(box(page)).toHaveValue("/compact");
  });

  test(`${width} px: Claude folder chat: the row says folder chats are not there yet; Enter says so and sends nothing`, async ({ page }) => {
    await open(page, width, { folder: FOLDER });
    await box(page).fill("/");
    const row = menu(page).getByRole("option", { name: /compact/ });
    await expect(row).toHaveAttribute("aria-disabled", "true");
    await expect(row).toContainText("Not available in folder chats yet");
    await placed(page, width);
    await shot(page, "folder-row", width);
    await box(page).fill("/compact");
    await box(page).press("Enter");
    await expect(hint(page)).toHaveText("/compact isn’t available in folder chats yet. Nothing was sent.");
    expect(await calls(page, "chat_compact")).toBe(0);
    await shot(page, "folder-notice", width);
  });

  test(`${width} px: Claude: reduced motion: the pending spinner is a still mark, not a gap, and the line does not shift`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion: "reduce" });
    await open(page, width);
    await run(page);
    const line = page.locator(`${pane} .compacted`);
    const spin = page.locator(`${pane} .compacted .spin-s`);
    await expect(spin).toHaveCount(1);
    expect(await spin.evaluate((e) => getComputedStyle(e).animationName)).toBe("none"); // it does not turn
    const m = (await spin.boundingBox())!;
    expect(m.width).toBeGreaterThan(8); // still drawn
    expect(await spin.evaluate((e) => getComputedStyle(e).borderTopWidth)).not.toBe("0px");
    const before = (await line.boundingBox())!;
    await shot(page, "pending-reduced-motion", width);
    await emit(page, "chat://compacted", { chat: "c", turn: 1 });
    await expect(line).toHaveText("Context compacted");
    const after = (await line.boundingBox())!;
    expect(Math.abs(after.y - before.y)).toBeLessThan(1);
    expect(Math.abs(after.height - before.height)).toBeLessThan(1);
  });
}
