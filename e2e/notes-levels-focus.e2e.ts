// S18: the Notes page at a wide and a narrow window. In a narrow one a single column shows: the focus is never left on the
// hidden one, and going back lands on the row of the note that was open. A subcategory's table says what a category above
// gives, and a list that could not see its folder says so. Sample notes, answered inside the page.
import { expect, test, type Page } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.NOTES_SHOTS; // a folder: the screenshots of each state are written there

async function notesStore(page: Page, unread = false, shut = false) {
  await page.addInitScript(({ unread, shut }) => {
    const w = window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> } };
    const bot = { agent: "default", label: "Default" };
    const notes = unread ? [] : ["Release checklist", "Test commands"].map((title, i) => ({ id: `n${i}`, folder: "demo-app/release", title, tags: [], size: 8, rev: "1", shared: true, flagged: false, seenBy: [] }));
    const rules = [{ agent: "default", kind: "folder", target: "demo-app", level: "relevant" }];
    const orig = w.__TAURI_INTERNALS__.invoke;
    w.__TAURI_INTERNALS__.invoke = (cmd, args) => {
      switch (cmd) {
        case "note_list": return Promise.resolve({ notes, bots: [bot], bytes: 16, limit: 1000, truncated: false, unread, accessUnsafe: false });
        case "access_get": return Promise.resolve({ bots: [bot], rules, accessUnsafe: false });
        case "access_preview": return Promise.resolve({ always: [], relevant: [] });
        case "note_backlinks": return Promise.resolve({ linked: [], mentions: [] });
        case "note_get": return shut ? Promise.reject({ kind: "note_unsafe", message: "x" }) : Promise.resolve({ ...notes.find((n) => n.id === args.id)!, body: "npm test" });
        default: return orig(cmd, args);
      }
    };
  }, { unread, shut });
}

async function openNotes(page: Page, width: number, unread = false, shut = false) {
  await fakeTauri(page);
  await notesStore(page, unread, shut);
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "new" });
  if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
  await page.getByRole("button", { name: "Notes", exact: true }).click();
  return page.locator("section.notes-pane");
}
const shot = async (page: Page, name: string) => { if (SHOTS) await page.screenshot({ path: `${SHOTS}/${name}.png` }); };

for (const width of [1200, 420]) {
  test(`${width} px: a note opened from the keyboard keeps the focus on screen`, async ({ page }) => {
    const notes = await openNotes(page, width);
    const row = notes.locator(".nrow").filter({ hasText: "Test commands" });
    await row.press("Enter");
    await expect(notes.locator(".nv h2")).toBeFocused();
    await expect(notes.locator(".nv h2")).toBeVisible();
    const back = notes.getByRole("button", { name: "All notes" });
    if (width === 1200) return expect(back).toBeHidden(); // two columns: the list is still there, nothing to go back to
    await back.press("Enter");
    await expect(row).toBeFocused();
  });

  test(`${width} px: a subcategory's table says what the category above gives, inside the pane`, async ({ page }) => {
    const notes = await openNotes(page, width);
    await notes.getByRole("button", { name: "Who sees demo-app/release" }).click();
    const why = notes.locator(".tbl small");
    await expect(why).toHaveText("When relevant, from demo-app. To lower it, change demo-app.");
    await expect(notes.getByRole("button", { name: "Never" })).toBeDisabled();
    const pane = (await notes.boundingBox())!;
    const table = (await notes.locator(".tbl").boundingBox())!;
    expect(table.x + table.width).toBeLessThanOrEqual(pane.x + pane.width + 1);
    await shot(page, `levels-${width}`);
  });

  test(`${width} px: an unseen folder is said, with Try again, not shown as no notes`, async ({ page }) => {
    const notes = await openNotes(page, width, true);
    await expect(notes.locator(".nl [role=alert]")).toContainText("The Notes folder can’t be read right now.");
    await expect(notes.getByRole("button", { name: "Try again" })).toBeVisible();
    await expect(notes.locator(".notes-empty")).toHaveCount(0);
    await shot(page, `unread-${width}`);
  });

  test(`${width} px: a note that can't be opened says it can't be read, with Try again`, async ({ page }) => {
    const notes = await openNotes(page, width, false, true);
    await notes.locator(".nrow").filter({ hasText: "Test commands" }).click();
    await expect(notes.locator(".note-banner.bad")).toContainText("The Notes folder can’t be read right now.");
    const again = notes.getByRole("button", { name: "Try again" });
    await expect(again).toBeVisible();
    if (width === 420) { // one column: the two buttons go under the words, not beside them
      const words = (await notes.locator(".note-banner.bad p").boundingBox())!;
      expect((await again.boundingBox())!.y).toBeGreaterThanOrEqual(words.y + words.height - 1);
    }
    await shot(page, `open-failed-${width}`);
  });
}
