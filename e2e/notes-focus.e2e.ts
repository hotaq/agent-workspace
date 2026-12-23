// S18: keyboard focus in the Notes page. In a narrow window one column shows at a time: the focus is never left on the
// hidden one, and going back lands on the row of the note that was open. Sample notes, answered inside the page.
import { expect, test, type Page } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

async function notesStore(page: Page) {
  await page.addInitScript(() => {
    const w = window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> } };
    const bot = { agent: "default", label: "Default" };
    const notes = ["Release checklist", "Test commands"].map((title, i) => ({ id: `n${i}`, folder: "demo-app", title, tags: [], size: 8, rev: "1", shared: true, flagged: false, seenBy: [] }));
    const orig = w.__TAURI_INTERNALS__.invoke;
    w.__TAURI_INTERNALS__.invoke = (cmd, args) => {
      switch (cmd) {
        case "note_list": return Promise.resolve({ notes, bots: [bot], bytes: 16, limit: 1000, truncated: false, unread: false, accessUnsafe: false });
        case "access_get": return Promise.resolve({ bots: [bot], rules: [], accessUnsafe: false });
        case "note_backlinks": return Promise.resolve({ linked: [], mentions: [] });
        case "note_get": return Promise.resolve({ ...notes.find((n) => n.id === args.id)!, body: "npm test" });
        default: return orig(cmd, args);
      }
    };
  });
}

for (const width of [1200, 420]) {
  test(`${width} px: a note opened from the keyboard keeps the focus on screen`, async ({ page }) => {
    await fakeTauri(page);
    await notesStore(page);
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "new" });
    if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
    await page.getByRole("button", { name: "Notes", exact: true }).click();
    const notes = page.locator("section.notes-pane");
    const row = notes.locator(".nrow").filter({ hasText: "Test commands" });
    await row.press("Enter");
    await expect(notes.locator(".nv h2")).toBeFocused();
    await expect(notes.locator(".nv h2")).toBeVisible();
    const back = notes.getByRole("button", { name: "All notes" });
    if (width === 1200) return expect(back).toBeHidden(); // two columns: the list is still there, nothing to go back to
    await back.press("Enter");
    await expect(row).toBeFocused();
  });
}
