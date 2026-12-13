// S18 #183 I4: Edit finds a draft left for an older version of the note. The Notes commands are answered inside the page (a small
// store the test can change, as if the note changed somewhere else); the shelf and the banner are the app's own.
import { expect, test, type Page } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.NOTES_SHOTS; // a folder: the screenshots of each state are written there

type Store = { notes: { id: string; folder: string; title: string; tags: string[]; body: string; shared: boolean; rev: number }[]; copied: string | null; clipFail: boolean };

async function notesStore(page: Page) {
  await page.addInitScript(() => {
    const w = window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> }; __store: Store };
    const bot = { agent: "default", label: "Default" };
    const store: Store = {
      notes: [
        { id: "r", folder: "demo-app", title: "Release checklist", tags: [], body: "Before a release:\n\n- Run the tests with the steps in [[Test commands]].\n- Bump the sample version.", shared: false, rev: 1 },
        { id: "t", folder: "demo-app", title: "Test commands", tags: [], body: "npm test", shared: false, rev: 1 },
      ],
      copied: null,
      clipFail: false,
    };
    w.__store = store;
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async (t: string) => { if (store.clipFail) throw new Error("denied"); store.copied = t; } } });
    type Note = Store["notes"][number];
    const summary = (n: Note) => ({ id: n.id, folder: n.folder, title: n.title, tags: n.tags, size: n.body.length, rev: String(n.rev) });
    const item = (n: Note) => ({ ...summary(n), shared: n.shared, flagged: false, seenBy: [] });
    const orig = w.__TAURI_INTERNALS__.invoke;
    w.__TAURI_INTERNALS__.invoke = (cmd, args) => {
      switch (cmd) {
        case "note_list": return Promise.resolve({ notes: store.notes.map(item), bots: [bot], bytes: 1, limit: 1000, truncated: false, accessUnsafe: false });
        case "access_get": return Promise.resolve({ bots: [bot], rules: [], accessUnsafe: false });
        case "access_preview": return Promise.resolve({ always: [], relevant: [] });
        case "note_backlinks": return Promise.resolve({ linked: [], mentions: [] });
        case "note_get": { const n = store.notes.find((x) => x.id === args.id)!; return Promise.resolve({ ...item(n), body: n.body }); }
        default: return orig(cmd, args);
      }
    };
  });
}

for (const width of [1200, 420]) {
  test(`${width} px: a draft for an older version of the note is kept, shown over the editor, copied or discarded (#183 I4)`, async ({ page }) => {
    await fakeTauri(page);
    await notesStore(page);
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_new", true, { chat: "new" });
    if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
    await page.getByRole("button", { name: "Notes", exact: true }).click();
    const notes = page.locator("section.notes-pane");
    const row = (title: string) => notes.locator(".nrow").filter({ hasText: title }).first();
    const show = async (title: string) => {
      if (!(await row(title).isVisible())) await notes.getByRole("button", { name: "All notes" }).click();
      await row(title).click();
    };
    const banner = notes.locator(".note-banner.stale[role=status]");
    await expect(row("Release checklist")).toBeAttached();

    // a draft is left on the shelf, then the note changes somewhere else
    await show("Release checklist");
    await notes.getByRole("button", { name: "Edit", exact: true }).click();
    await notes.locator("textarea.ed").fill("Before a release:\n\n- My own step, written but not saved.");
    await notes.getByRole("button", { name: "Cancel", exact: true }).click();
    await page.evaluate(() => {
      const n = (window as unknown as { __store: Store }).__store.notes[0]!;
      n.rev = 2;
      n.body += "\n- Write the sample changelog.";
    });
    await show("Test commands");
    await show("Release checklist"); // read again: the page now has rev 2
    await notes.getByRole("button", { name: "Edit", exact: true }).click();

    // found: the banner is over the title, the editor holds the new version
    await expect(banner).toBeVisible();
    await expect(banner).toContainText("Your unsaved draft is older than this note.");
    await expect(notes.locator("textarea.ed")).toHaveValue(/Write the sample changelog/);
    const within = async (loc: ReturnType<Page["locator"]>) => {
      const b = (await loc.boundingBox())!;
      const pane = (await notes.boundingBox())!;
      expect(b.x).toBeGreaterThanOrEqual(pane.x - 0.5);
      expect(b.x + b.width).toBeLessThanOrEqual(pane.x + pane.width + 0.5);
    };
    await within(banner);
    for (const name of ["Copy draft", "Discard draft"]) {
      const btn = banner.getByRole("button", { name });
      await within(btn);
      expect((await btn.boundingBox())!.height).toBeGreaterThanOrEqual(32);
    }
    const title = (await notes.locator(".ed-title").boundingBox())!;
    const box = (await banner.boundingBox())!;
    expect(title.y).toBeGreaterThanOrEqual(box.y + box.height + 8 - 0.5); // a gap between the banner and the title
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/I4-${width}-found.png` });

    // a copy that fails: the line says so, both buttons stay
    await page.evaluate(() => { (window as unknown as { __store: Store }).__store.clipFail = true; });
    await banner.getByRole("button", { name: "Copy draft" }).click();
    await expect(banner).toContainText("Couldn’t copy the draft.");
    await expect(banner.getByRole("button")).toHaveCount(2);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/I4-${width}-failed.png` });

    // a copy that works: Copy goes, Discard stays, the clipboard holds title + blank line + text
    await page.evaluate(() => { (window as unknown as { __store: Store }).__store.clipFail = false; });
    await banner.getByRole("button", { name: "Copy draft" }).click();
    await expect(banner).toContainText("Draft copied.");
    await expect(banner.getByRole("button")).toHaveCount(1);
    expect(await page.evaluate(() => (window as unknown as { __store: Store }).__store.copied)).toBe("Release checklist\n\nBefore a release:\n\n- My own step, written but not saved.");
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/I4-${width}-copied.png` });

    // Cancel hides the banner, the next Edit shows it again; Discard removes the draft for good
    await notes.getByRole("button", { name: "Cancel", exact: true }).click();
    await expect(banner).toHaveCount(0);
    await notes.getByRole("button", { name: "Edit", exact: true }).click();
    await expect(banner).toContainText("Your unsaved draft is older than this note.");
    await banner.getByRole("button", { name: "Discard draft" }).click();
    await expect(banner).toHaveCount(0);
    await notes.getByRole("button", { name: "Cancel", exact: true }).click();
    await notes.getByRole("button", { name: "Edit", exact: true }).click();
    await expect(banner).toHaveCount(0);
    await expect(notes.locator("textarea.ed")).toHaveValue(/Write the sample changelog/);
  });
}
