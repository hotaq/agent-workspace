// Saved Claude chats in a real engine: engine icon, Rename/Archive/Unarchive/Delete menu and focus, a saved chat opened
// with its fixed model, and a long one whose sign-in card comes in view; nothing overflows sideways.
// `E2E_SHOTS=<folder>` also saves the screens (for review; not part of the check).
import { expect, test, type Locator } from "@playwright/test";
import { argsOf, fakeTauri, settle } from "./fake-tauri.ts";

const at = Math.floor(Date.now() / 1000);
const turns = Array.from({ length: 8 }, (_, i) => ({ status: "completed", items: [{ kind: "user", text: `Question ${i + 1}` }, { kind: "answer", text: "A saved answer that runs for a line or two.\n\nAnd a second paragraph." }] }));

for (const width of [1200, 420]) {
  test(`${width} px: a saved Claude chat: row, Rename/Archive/Unarchive, history, fixed model, sign-in at send`, async ({ page }) => {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [
      { chat: "x", title: "A Codex chat", createdAt: at - 60, updatedAt: at - 60 },
      { chat: "c", title: "A saved Claude chat with a long title that must be cut off in the list", createdAt: at, updatedAt: at, engine: "claude" },
    ], next: null });
    await settle(page, "chat_folders", true, { chats: [], partial: false });
    await settle(page, "chat_new", true, { chat: "new-1" });
    const shot = (name: string) => (process.env.E2E_SHOTS ? page.screenshot({ path: `${process.env.E2E_SHOTS}/${name}-${width}.png`, animations: "disabled" }) : Promise.resolve(null));
    const inside = async (el: Locator) => {
      const r = (await el.boundingBox())!;
      expect(r.x).toBeGreaterThanOrEqual(0);
      expect(r.x + r.width).toBeLessThanOrEqual(width + 0.5);
      expect(r.y).toBeGreaterThanOrEqual(0);
      expect(r.y + r.height).toBeLessThanOrEqual(700 + 0.5);
    };
    if (width === 420) await page.locator("button.list-toggle:visible").click();
    const item = page.locator('li[data-managed-chat="c"]');
    await expect(item.locator('svg[data-engine="claude"]')).toBeVisible();
    await expect(page.locator('li[data-managed-chat="x"] svg[data-engine="codex"]')).toBeVisible();
    // spec section 4: a 16 px icon, the row stays 32 px; none on New chat or the Archived entry
    for (const id of ["x", "c"]) {
      const row = (await page.locator(`li[data-managed-chat="${id}"] button.row`).boundingBox())!;
      const icon = (await page.locator(`li[data-managed-chat="${id}"] button.row svg.eng`).boundingBox())!;
      expect([row.height, icon.width, icon.height]).toEqual([32, 16, 16]);
    }
    await expect(page.locator("nav button.new-row svg.eng, nav button.archived-row svg")).toHaveCount(0);
    await expect(page.locator("nav section button.row").first()).toContainText("A saved Claude chat"); // newest first
    await shot("0-list");
    await item.locator("button.row").hover();
    await item.locator("button.row-more").click();
    await expect(item.getByRole("menuitem")).toHaveCount(3);
    await inside(item.getByRole("menu"));
    await shot("1-menu");
    await item.getByRole("menuitem", { name: /Rename/ }).click();
    const rename = item.getByRole("textbox");
    await expect(rename).toBeFocused();
    await rename.fill("Renamed Claude chat");
    await rename.press("Enter");
    expect(await argsOf(page, "chat_rename")).toEqual({ chat: "c", name: "Renamed Claude chat" });
    await settle(page, "chat_rename", true, "Renamed Claude chat");
    await expect(item.locator(".title")).toHaveText("Renamed Claude chat");
    await expect(item.locator("button.row")).toBeFocused();

    await item.locator("button.row").hover();
    await item.locator("button.row-more").click();
    await item.getByRole("menuitem", { name: "Archive", exact: true }).click();
    expect(await argsOf(page, "chat_archive")).toEqual({ chat: "c" });
    await settle(page, "chat_archive", true);
    await expect(item).toHaveCount(0);
    await expect(page.locator('li[data-managed-chat="x"] button.row')).toBeFocused();

    await page.locator(".archived-row").click();
    await expect(item.locator('svg[data-engine="claude"]')).toBeVisible();
    await expect(item.locator(".title")).toHaveText("Renamed Claude chat");
    await item.locator("button.row").hover();
    await item.locator("button.row-more").click();
    await expect(item.getByRole("menuitem")).toHaveCount(2);
    await item.getByRole("menuitem", { name: "Unarchive" }).click();
    expect(await argsOf(page, "chat_unarchive")).toEqual({ chat: "c" });
    await settle(page, "chat_unarchive", true);
    await expect(page.locator("nav.chats .back")).toBeFocused();
    await page.locator("nav.chats .back").click();
    await expect(item.locator(".title")).toHaveText("Renamed Claude chat");

    await item.locator("button.row").click();
    await settle(page, "chat_open", true, { chat: "c", engine: "claude", model: "claude-haiku-5-5", loaded: false, turns, lastTurn: 8 });
    const pane = page.locator("section.pane:not([hidden])");
    const box = pane.locator("textarea");
    await expect(box).toHaveAttribute("placeholder", "Ask Claude");
    await expect(pane.locator(".pick-in[data-locked]")).toHaveText("Claude Haiku 5.5");
    await expect(pane.locator(".you")).toHaveCount(8);
    await shot("2-open");
    await box.fill("One more question");
    await box.press("Enter");
    expect(await argsOf(page, "chat_send")).toEqual({ text: "One more question", chat: "c" });
    await settle(page, "chat_send", false, { kind: "claude_not_ready", message: "", turn: 9, chat: "c" });
    const card = pane.locator("[data-sign-in]");
    await expect(card).toBeVisible();
    await expect(box).toHaveValue("One more question");
    await expect.poll(async () => { const r = (await card.boundingBox())!; return r.y + r.height; }).toBeLessThanOrEqual(700);
    await inside(card);
    await inside(pane.locator(".box"));
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    await shot("3-sign-in");
  });
}
