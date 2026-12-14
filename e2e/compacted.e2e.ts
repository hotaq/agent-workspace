// S19 in the real built page (WebKit) with a fake Tauri: the "Context compacted" divider and the ring that goes with
// it, at 1200 and 420 px wide. Sample text only. SHOTS_DIR keeps a screenshot of each state.
import { expect, test, type Page } from "@playwright/test";
import { emit, fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.SHOTS_DIR;
const pane = "section.pane:not([hidden])";
const box = (page: Page) => page.locator(`${pane} textarea`);
const shot = (page: Page, name: string, width: number) => (SHOTS ? page.screenshot({ path: `${SHOTS}/S19-compacted-${name}-${width}.png` }) : Promise.resolve());

for (const width of [1200, 420]) {
  test(`the compaction divider at ${width}: between the messages, one line, no ring until the new count`, async ({ page }) => {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "c1" });
    await expect(box(page)).toBeEnabled();
    await box(page).fill("Summarise the demo table");
    await box(page).press("Enter");
    await settle(page, "chat_check_account", true, null);
    await emit(page, "chat://context", { chat: "c1", turn: 1, used: 215_000, window: 258_000 });
    await expect(page.locator(`${pane} .ctx`)).toHaveCount(1);
    await emit(page, "chat://piece", { chat: "c1", turn: 1, item: "m1", text: "Here is the first part of the summary." });
    await emit(page, "chat://compacted", { chat: "c1", turn: 1 });
    await emit(page, "chat://piece", { chat: "c1", turn: 1, item: "m2", text: "And the rest, after the context was compacted." });
    const line = page.locator(`${pane} .compacted`);
    await expect(line).toHaveText("Context compacted");
    await expect(page.locator(`${pane} .ctx`)).toHaveCount(0); // not the old 83 %, and no guess
    await shot(page, "no-ring", width);
    const m = await line.evaluate((e) => {
      const r = e.getBoundingClientRect();
      const rule = getComputedStyle(e, "::before");
      return { h: r.height, w: r.width, parent: e.parentElement!.getBoundingClientRect().width, rule: rule.height, ruleBg: rule.backgroundColor, color: getComputedStyle(e).color };
    });
    expect(m.rule).toBe("1px");
    expect(m.w).toBeLessThanOrEqual(m.parent); // fits the column at 420 too
    expect(m.h).toBeLessThan(40); // one line
    const gap = await line.evaluate((e) => {
      const r = e.getBoundingClientRect();
      return { above: r.top - e.previousElementSibling!.getBoundingClientRect().bottom, below: e.nextElementSibling!.getBoundingClientRect().top - r.bottom };
    });
    expect(Math.abs(gap.above - gap.below)).toBeLessThanOrEqual(1); // UX/UI: the same space on both sides
    await emit(page, "chat://context", { chat: "c1", turn: 1, used: 21_000, window: 258_000 });
    await expect(page.locator(`${pane} .ctx`)).toHaveAttribute("aria-label", "Context 8% used · 21k of 258k tokens");
    await shot(page, "ring-back", width);
  });
}
