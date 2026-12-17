// S21 PR 5/7: a Claude folder chat of a build that runs commands, on the real built page: copy A in the empty chat, and the
// four texts of a command Thoth did not run. `E2E_SHOTS=<folder>` also saves the screens (for review; not part of the check).
import { expect, test } from "@playwright/test";
import { emit, fakeTauri, settle } from "./fake-tauri.ts";

const DIR = "/Users/x/Projects/demo-app";
const at = Math.floor(Date.now() / 1000);
const pane = "section.pane:not([hidden])";
const WHYS = {
  command: "This command wasn’t run. Commands run only in this chat’s folder, with no network.",
  command_time: "This command wasn’t run. This turn has used its 30 minutes for commands. Send a new message to run more.",
  command_disk: "This command wasn’t run. The Mac has less than 2 GB of free disk space.",
  command_failed: "This command wasn’t run. Thoth couldn’t start it safely.",
};

for (const width of [1200, 420]) {
  test(`${width} px: Claude in a folder, commands on: copy A and the four 'wasn’t run' texts`, async ({ page }) => {
    await fakeTauri(page);
    await page.addInitScript(() => { (globalThis as unknown as { isTauri: boolean }).isTauri = true; });
    await page.setViewportSize({ width, height: 760 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [{ chat: "c", title: "Tidy the README", createdAt: at, updatedAt: at, engine: "claude", folder: DIR }], next: null });
    await settle(page, "chat_folders", true, { chats: [], partial: false });
    await settle(page, "chat_new", true, { chat: "new-1" });
    if (width === 420) await page.locator("button.list-toggle:visible").click();
    await page.locator('li[data-managed-chat="c"] button.row').click();
    await settle(page, "chat_open", true, { chat: "c", engine: "claude", model: "claude-haiku-5-5", folder: DIR, loaded: false, turns: [], lastTurn: 0 });
    const shot = (n: string) => (process.env.E2E_SHOTS ? page.screenshot({ path: `${process.env.E2E_SHOTS}/${width}-${n}.png`, animations: "disabled" }) : Promise.resolve(null));
    const main = page.locator(`${pane} .blank`);
    // until the build answers, no folder line (so nothing changes in the first frame)
    await expect(main.locator("h2")).toBeVisible();
    await expect(main).not.toContainText("demo-app");
    await settle(page, "claude_commands", true, true);
    await expect(main).toContainText("Claude reads and edits files and runs commands in demo-app without asking. Commands can change or delete files there and have no network. Claude asks first before it changes files that other tools run, like AGENTS.md, and can’t use files outside the folder.");
    await expect(main).not.toContainText("asks before every write");
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    await shot("copy-a");

    const box = page.locator(`${pane} textarea`);
    await box.fill("Run the checks");
    await box.press("Enter");
    const row = (item: string, why: string) => ({ chat: "c", turn: 1, item, kind: "command", phase: "completed", status: "declined", detail: { command: `echo ${why}`, cwd: DIR, exitCode: null, durationMs: null, output: null, outputCut: false, why } });
    for (const why of Object.keys(WHYS)) await emit(page, "chat://activity", row(`t-${why}`, why));
    const steps = page.locator(`${pane} [data-testid=step]`);
    await expect(steps).toHaveCount(4);
    for (const [i, text] of Object.values(WHYS).entries()) {
      await steps.nth(i).locator("summary").click();
      await expect(steps.nth(i).locator(".step-body p.res")).toHaveText(text);
    }
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    await shot("not-run");
  });
}
