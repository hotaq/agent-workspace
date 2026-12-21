// Follow-up to the fold (S30), in the real built page (WebKit) with a fake Tauri, sample data only: the note icon sits level with the
// first line of its text, the small buttons are a 32 px mouse target, and the Memory page's ✎ and × show with no hover at 420 px.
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

test("at 420 the Memory page shows ⋯ with no hover; at 1200 it waits for a hover", async ({ page }) => {
  for (const [width, shown] of [[420, true], [1200, false]] as const) {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 600 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "new" });
    if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
    await page.getByRole("button", { name: "Memory", exact: true }).click();
    await settle(page, "memory_list", true, { notes: [{ id: "n1", text: "Uses pnpm", updatedAt: 1 }], bytes: 9, limit: 8192 });
    const edit = page.getByRole("button", { name: "More for this memory" });
    await expect(edit).toHaveCount(1);
    await expect(edit).toHaveCSS("opacity", shown ? "1" : "0");
    const b = (await edit.boundingBox())!;
    expect(b.width).toBe(28);
    const at = (dx: number, dy: number) => edit.evaluate((el, [x, y]) => document.elementFromPoint(x!, y!) === el, [b.x + b.width / 2 + dx, b.y + b.height / 2 + dy]);
    if (shown) {
      expect(await at(0, 15)).toBe(true); // 32 px target
      expect(await at(15, 0)).toBe(true);
    }
  }
});
