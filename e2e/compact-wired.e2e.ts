// S19 in the real built page (WebKit) with a fake Tauri: `/compact` asks Rust (`chat_compact`) and every answer has its
// line under the box, at 1200 and 420 px wide. Sample text only. SHOTS_DIR keeps a screenshot of each state.
import { expect, test, type Page } from "@playwright/test";
import { emit, fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.SHOTS_DIR;
const pane = "section.pane:not([hidden])";
const box = (page: Page) => page.locator(`${pane} textarea`);
const hint = (page: Page) => page.locator(`${pane} .hint`);
const shot = (page: Page, name: string, width: number) => (SHOTS ? page.screenshot({ path: `${SHOTS}/S19-compact-${name}-${width}.png`, animations: "disabled" }) : Promise.resolve());
const calls = (page: Page, cmd: string) => page.evaluate((c) => (window as unknown as { __fake: { pending: { cmd: string }[] } }).__fake.pending.filter((p) => p.cmd === c).length, cmd);

async function open(page: Page, width: number) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "c1" });
  await expect(box(page)).toBeEnabled();
}
async function run(page: Page) {
  await box(page).fill("/compact");
  await box(page).press("Enter");
  await expect.poll(() => calls(page, "chat_compact")).toBe(1);
}

const failed = "Couldn’t compact the context. Your messages are unchanged. Type /compact to try again.";
const CASES = [
  { kind: "busy", text: "Wait until Codex finishes this reply, then press Enter again. Nothing was sent.", role: "status", keeps: true },
  { kind: "not_open", text: "This chat isn’t open yet. Nothing was sent.", role: "status", keeps: true },
  { kind: "rpc", text: failed, role: "alert", keeps: false },
  { kind: "turn_failed", text: failed, role: "alert", keeps: false },
  { kind: "compaction_not_started", text: failed, role: "alert", keeps: false },
  { kind: "stopped", text: "Compacting was stopped. Your messages are unchanged.", role: "alert", keeps: false },
];

for (const width of [1200, 420]) {
  for (const c of CASES) {
    test(`${width} px: ${c.kind}: the line, ${c.keeps ? "the text stays" : "the box is empty"}, nothing is sent`, async ({ page }) => {
      await open(page, width);
      await run(page);
      await settle(page, "chat_compact", false, { kind: c.kind, message: "sample", chat: "c1" });
      await expect(hint(page)).toHaveText(c.text);
      await expect(hint(page)).toHaveAttribute("role", c.role);
      await expect(box(page)).toHaveValue(c.keeps ? "/compact" : "");
      expect(await calls(page, "chat_send")).toBe(0);
      expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
      await shot(page, c.kind, width);
    });
  }

  test(`${width} px: while it runs: the box is empty, the menu is closed, "Compacting the context…" shows; the divider takes its place; a message is blocked`, async ({ page }) => {
    await open(page, width);
    await box(page).fill("Summarise the demo table");
    await box(page).press("Enter");
    await settle(page, "chat_check_account", true, null);
    await emit(page, "chat://piece", { chat: "c1", turn: 1, item: "m1", text: "Here is the summary." });
    await settle(page, "chat_send", true, { turn: 1, text: "Here is the summary.", parts: ["Here is the summary."] });
    await expect(box(page)).toBeEnabled();
    await box(page).fill("/compact");
    await expect(page.locator(`${pane} .slash-pick`)).toBeVisible();
    await box(page).press("Enter");
    await expect.poll(() => calls(page, "chat_compact")).toBe(1);
    await expect(box(page)).toHaveValue("");
    await expect(page.locator(`${pane} .slash-pick`)).toHaveCount(0);
    const line = page.locator(`${pane} .compacted`);
    await expect(line).toHaveText("Compacting the context…");
    await expect(line).toHaveAttribute("role", "status");
    expect(await line.evaluate((e) => e.getBoundingClientRect().width <= e.parentElement!.getBoundingClientRect().width)).toBe(true);
    await shot(page, "compacting", width);
    await box(page).fill("hello");
    await box(page).press("Enter");
    expect(await calls(page, "chat_send")).toBe(0);
    await expect(box(page)).toHaveValue("hello");
    await expect(hint(page)).toContainText("Wait until Codex finishes this reply");
    await emit(page, "chat://compacted", { chat: "c1", turn: 1 }); // Codex says it compacted: the divider takes the pending line's place
    await expect(line).toHaveCount(1);
    await expect(line).toHaveText("Context compacted");
    await settle(page, "chat_compact", true, null);
    await expect(line).toHaveText("Context compacted");
  });

  test(`${width} px: done: the divider comes from the event, the box is empty, no line under the box`, async ({ page }) => {
    await open(page, width);
    await box(page).fill("Summarise the demo table");
    await box(page).press("Enter");
    await settle(page, "chat_check_account", true, null);
    await emit(page, "chat://piece", { chat: "c1", turn: 1, item: "m1", text: "Here is the summary." });
    await settle(page, "chat_send", true, { turn: 1, text: "Here is the summary.", parts: ["Here is the summary."] });
    await expect(box(page)).toBeEnabled();
    await run(page);
    await emit(page, "chat://compacted", { chat: "c1", turn: 1 });
    await settle(page, "chat_compact", true, null);
    await expect(page.locator(`${pane} .compacted`)).toHaveCount(1);
    await expect(box(page)).toHaveValue("");
    await expect(hint(page)).not.toHaveAttribute("role", /.+/);
    await shot(page, "done", width);
  });
}
