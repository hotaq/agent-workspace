// Follow-up to the fold (S30), in the real built page (WebKit) with a fake Tauri, sample data only: the note icon sits level with the
// first line of its text, the small buttons are a 32 px mouse target, and a Memory row needs no hover.
import { expect, test } from "@playwright/test";
import { emit, fakeTauri, settle } from "./fake-tauri.ts";

const DIR = "/Users/x/Projects/demo-app";
const pane = "section.pane:not([hidden])";
const saved = (item: string, id: string, text: string) => ({ chat: "c1", turn: 1, item, kind: "memory", phase: "completed", status: "completed", detail: { id, text, scope: "folder", outside: false } });

for (const width of [1200, 420]) {
  test(`at ${width} the note icon of a saved line is level with its first text line, and Undo is a 32 px mouse target`, async ({ page }) => {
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
    await emit(page, "chat://activity", saved("m1", "0000000000000001", "Run the whole suite with pnpm test before every commit, never npm, never yarn."));
    const line = page.locator(`${pane} [data-testid=mem-line]`);
    await expect(line).toHaveCount(1);
    const m = await line.evaluate((el) => {
      const icon = el.querySelector("svg")!.getBoundingClientRect();
      const say = el.querySelector(".tgt.say")!;
      const r = document.createRange();
      r.setStart(say.firstChild!, 0);
      r.setEnd(say.firstChild!, 1);
      const first = r.getBoundingClientRect(); // the first character: the first text line
      return { icon: icon.top + icon.height / 2, text: first.top + first.height / 2 };
    });
    expect(Math.abs(m.icon - m.text), `icon centre ${m.icon}, first line centre ${m.text}`).toBeLessThanOrEqual(1);
    const undo = page.locator(`${pane} [data-testid=mem-line] button`, { hasText: "Undo" });
    const b = (await undo.boundingBox())!;
    const hit = (dy: number) => undo.evaluate((el, [x, y]) => document.elementFromPoint(x!, y!) === el, [b.x + b.width / 2, b.y + b.height / 2 + dy]);
    expect(b.height).toBe(28);
    expect(await hit(-15)).toBe(true);
    expect(await hit(15)).toBe(true);
    expect(await hit(17)).toBe(false);
  });
}

test("a memory row needs no hover, and its panel's buttons are 32 px mouse targets", async ({ page }) => {
  for (const [width, high] of [[420, 44], [1200, 40]] as const) {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 600 });
    await page.goto("/");
    await settle(page, "bot_list", true, { bots: [], pins: [], hidden: 0, broken: [], partial: false });
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "new" });
    if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
    await page.getByRole("button", { name: "Memory", exact: true }).click();
    await settle(page, "memory_folders", true, { folders: [], unreadable: 0, hidden: 0, failed: [] });
    await settle(page, "memory_list", true, { notes: [{ id: "n1", text: "Uses pnpm", updatedAt: 1 }], bytes: 9, limit: 8192 });
    await settle(page, "memory_model_list", true, { notes: [], bytes: 0, limit: 8192 });
    const row = page.locator(".mem-row");
    await expect(row).toHaveCSS("opacity", "1");
    expect((await row.boundingBox())!.height).toBeGreaterThanOrEqual(high);
    await row.click();
    for (const name of ["Delete", "Cancel", "Save"]) {
      expect((await page.getByRole("button", { name, exact: true }).boundingBox())!.height, name).toBeGreaterThanOrEqual(32);
    }
    // Delete is never the prominent button: no fill of its own.
    await expect(page.getByRole("button", { name: "Delete", exact: true })).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
    // a clicked switch keeps focus, so Esc closes the panel
    const read = page.getByRole("switch");
    await read.click();
    await expect(read).toBeFocused();
    await read.click(); // back as it was: a changed draft stays
    await page.keyboard.press("Escape");
    await expect(page.locator("[data-panel]")).toHaveCount(0);
    await page.getByRole("button", { name: "Add a memory" }).click();
    expect((await page.getByRole("combobox").boundingBox())!.height).toBeGreaterThanOrEqual(high === 44 ? 44 : 32);
  }
});
