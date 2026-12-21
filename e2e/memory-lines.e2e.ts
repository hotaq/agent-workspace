// S28 PR 4 in the real built page (WebKit) with a fake Tauri: two "Saved to memory" lines one under the other, at 1200 and
// 420 px, and (S29) under the reply text above the fold line, a long one whole at 420 px. Their Undo buttons must not sit closer than 8 px (UX/UI round: stacked buttons were ~4 px apart). Sample data only.
import { expect, test } from "@playwright/test";
import { emit, fakeTauri, settle } from "./fake-tauri.ts";

const DIR = "/Users/x/Projects/demo-app";
const pane = "section.pane:not([hidden])";
const saved = (item: string, id: string, text: string) => ({ chat: "c1", turn: 1, item, kind: "memory", phase: "completed", status: "completed", detail: { id, text, scope: "folder", outside: false } });

for (const width of [1200, 420]) {
  test(`at ${width} two saved-memory lines keep their Undo buttons at least 8 px apart`, async ({ page }) => {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 760 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "c1", folder: DIR });
    const box = page.locator(`${pane} textarea`);
    await expect(box).toBeEnabled();
    await box.fill("Remember how we test");
    await box.press("Enter");
    await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Working");
    await emit(page, "chat://activity", saved("m1", "0000000000000001", "Uses pnpm, not npm."));
    await emit(page, "chat://activity", saved("m2", "0000000000000002", "Run pnpm test before a commit."));
    const undo = page.locator(`${pane} [data-testid=mem-line] button`, { hasText: "Undo" });
    await expect(undo).toHaveCount(2);
    const [a, b] = [(await undo.nth(0).boundingBox())!, (await undo.nth(1).boundingBox())!];
    const gap = b.y - (a.y + a.height);
    expect(gap, `the Undo buttons are ${gap} px apart`).toBeGreaterThanOrEqual(8);
    // nothing moves sideways and each line keeps its own row
    expect(a.x + a.width).toBeLessThanOrEqual(width);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  });
}

const LONG = "Run the whole suite with pnpm test before every commit, never npm, never yarn.";
for (const width of [1200, 420]) {
  test(`at ${width} a saved line stands between the reply text and the fold line, and shows the whole memory`, async ({ page }) => {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 760 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "c1", folder: DIR });
    const box = page.locator(`${pane} textarea`);
    await expect(box).toBeEnabled();
    await box.fill("Remember how we test");
    await box.press("Enter");
    await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Working");
    await emit(page, "chat://piece", { chat: "c1", turn: 1, item: "t1", text: "First I save it." });
    await emit(page, "chat://activity", saved("m1", "0000000000000001", LONG));
    await emit(page, "chat://activity", { chat: "c1", turn: 1, item: "c1", kind: "command", phase: "completed", status: "completed", detail: { command: "ls", exitCode: 0, output: "" } });
    await emit(page, "chat://piece", { chat: "c1", turn: 1, item: "t2", text: "Then I carry on." });
    const y = async (sel: string) => (await page.locator(`${pane} ${sel}`).first().boundingBox())!.y;
    const [text, line, fold] = [await y("p:has-text('Then I carry on.')"), await y("[data-testid=mem-line]"), await y("[data-testid=fold]")];
    expect(text).toBeLessThan(line);
    expect(line).toBeLessThan(fold);
    expect((await page.locator(`${pane} [data-testid=fold] > summary`).boundingBox())!.height).toBeGreaterThanOrEqual(28);
    await expect(page.locator(`${pane} [data-testid=fold] [data-testid=mem-line]`)).toHaveCount(0); // never inside the fold
    const say = page.locator(`${pane} [data-testid=mem-line] .tgt.say`);
    expect(await say.evaluate((e) => e.scrollWidth <= e.clientWidth), "the memory is not cut by an ellipsis").toBe(true);
    // the fold opens by its summary: the earlier text and the step, in order
    await page.locator(`${pane} [data-testid=fold] > summary`).click();
    await expect(page.locator(`${pane} [data-testid=fold] .fold-body`)).toContainText("First I save it.");
    await expect(page.locator(`${pane} [data-testid=fold] [data-testid=step]`)).toHaveCount(1);
    expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);
  });
}
