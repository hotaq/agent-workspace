// S18 #183 I5: a full draft shelf. The Notes commands are answered inside the page (a small store), so 21 notes can be
// opened, edited and left in a row; the shelf itself is the app's own, nothing is injected into it.
import { expect, test, type Page } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

const COUNT = 21; // the shelf keeps 20 (SHELF_MAX): the 21st edited note has no place on it
const SHOTS = process.env.NOTES_SHOTS; // a folder: the screenshots of the full-shelf state are written there

async function notesStore(page: Page) {
  await page.addInitScript((count) => {
    const w = window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> } };
    const bot = { agent: "default", label: "Default" };
    const notes = Array.from({ length: count }, (_, i) => ({ id: `n${i}`, folder: "demo-app", title: `Note ${String(i + 1).padStart(2, "0")}`, tags: [] as string[], body: `Body of note ${i + 1}.`, shared: false, rev: 1 }));
    const summary = (n: (typeof notes)[number]) => ({ id: n.id, folder: n.folder, title: n.title, tags: n.tags, size: n.body.length, rev: String(n.rev) });
    const item = (n: (typeof notes)[number]) => ({ ...summary(n), shared: n.shared, flagged: false, seenBy: [] });
    const orig = w.__TAURI_INTERNALS__.invoke;
    w.__TAURI_INTERNALS__.invoke = (cmd, args) => {
      switch (cmd) {
        case "note_list": return Promise.resolve({ notes: notes.map(item), bots: [bot], bytes: 1, limit: 1000, truncated: false, accessUnsafe: false });
        case "access_get": return Promise.resolve({ bots: [bot], rules: [], accessUnsafe: false });
        case "access_preview": return Promise.resolve({ always: [], relevant: [] });
        case "note_backlinks": return Promise.resolve({ linked: [], mentions: [] });
        case "note_get": { const n = notes.find((x) => x.id === args.id)!; return Promise.resolve({ ...item(n), body: n.body }); }
        default: return orig(cmd, args);
      }
    };
  }, COUNT);
}

for (const width of [1200, 420]) {
  test(`${width} px: the 21st note with unsaved changes is not let go of, and Discard changes is the way out (#183 I5)`, async ({ page }) => {
    await fakeTauri(page);
    await notesStore(page);
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "new" });
    if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
    await page.getByRole("button", { name: "Notes", exact: true }).click();
    const notes = page.locator("section.notes-pane");
    const row = (i: number) => notes.locator(".nrow").filter({ hasText: `Note ${String(i + 1).padStart(2, "0")}` });
    const alert = notes.locator(".note-banner.bad[role=alert]");
    await expect(row(0)).toBeAttached();
    const edit = async (i: number) => {
      if (!(await row(i).first().isVisible())) await notes.getByRole("button", { name: "All notes" }).click();
      await row(i).first().click();
      await notes.getByRole("button", { name: "Edit", exact: true }).click();
      await notes.locator("textarea.ed").fill(`changed ${i + 1}`);
    };
    for (let i = 0; i < COUNT - 1; i++) {
      await edit(i);
      await notes.getByRole("button", { name: "Cancel", exact: true }).click(); // put away on the shelf
      await expect(alert).toHaveCount(0);
    }
    await edit(COUNT - 1);
    await notes.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(alert).toHaveText("You have 20 notes with unsaved changes, the most Thoth can keep. Save this one, or discard its changes, to leave.Discard changes");
    await expect(notes.locator("textarea.ed")).toHaveValue(`changed ${COUNT}`); // still in the editor, text kept
    // the notice and its button sit inside the pane: nothing runs off the right edge, and the buttons are reachable
    const box = await alert.boundingBox();
    const pane = await notes.boundingBox();
    expect(box!.x).toBeGreaterThanOrEqual(pane!.x - 0.5);
    expect(box!.x + box!.width).toBeLessThanOrEqual(pane!.x + pane!.width + 0.5);
    const discard = alert.getByRole("button", { name: "Discard changes" });
    const d = await discard.boundingBox();
    expect(d!.height).toBeGreaterThanOrEqual(32);
    expect(d!.x + d!.width).toBeLessThanOrEqual(pane!.x + pane!.width + 0.5);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/I5-${width}-full.png` });
    await discard.click();
    await expect(alert).toHaveCount(0);
    await expect(notes.locator("textarea.ed")).toHaveCount(0);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/I5-${width}-after-discard.png` });
  });
}
