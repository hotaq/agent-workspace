// S18: the Notes page at a wide and a narrow window. In a narrow one a single column shows: the focus is never left on the
// hidden one, and going back lands on the row of the note that was open. A subcategory's table says what a category above
// gives, and a list that could not see its folder (all of it or some) says so. A level that can't be picked looks it, here and
// in bot settings. Sample notes, answered inside the page.
import { expect, test, type Locator, type Page } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.NOTES_SHOTS; // a folder: the screenshots of each state are written there

/** `unread`: a folder could not be seen, so nothing is listed (`some`: the rest still is). `shut`: no note opens */
type Store = { unread?: boolean; some?: boolean; shut?: boolean; agent?: string };
async function notesStore(page: Page, store: Store) {
  await page.addInitScript(({ unread, some, shut, agent = "default" }) => {
    const w = window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: Record<string, unknown>) => Promise<unknown> } };
    const bot = { agent: "default", label: "Default" };
    const notes = unread && !some ? [] : ["Release checklist", "Test commands"].map((title, i) => ({ id: `n${i}`, folder: "demo-app/release", title, tags: [], size: 8, rev: "1", shared: true, flagged: false, seenBy: [] }));
    const rules = [{ agent, kind: "folder", target: "demo-app", level: "relevant" }];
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
  }, store);
}

async function openApp(page: Page, width: number, store: Store = {}) {
  await fakeTauri(page);
  await notesStore(page, store);
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "new" });
  if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
}

async function openNotes(page: Page, width: number, store: Store = {}) {
  await openApp(page, width, store);
  await page.getByRole("button", { name: "Notes", exact: true }).click();
  return page.locator("section.notes-pane");
}
const shot = async (page: Page, name: string) => { if (SHOTS) await page.screenshot({ path: `${SHOTS}/${name}.png` }); };
const look = (l: Locator) => l.evaluate((e) => { const s = getComputedStyle(e); return { fill: s.backgroundColor, opacity: s.opacity }; });

/** The level under what the category above gives: fainter, and the pointer changes nothing. The pressed one keeps its fill */
async function offLooksOff(page: Page, group: Locator) {
  const [always, relevant, never] = ["Always", "When relevant", "Never"].map((name) => group.getByRole("button", { name }));
  await expect(never!).toBeDisabled();
  const [off, on, free] = [await look(never!), await look(relevant!), await look(always!)];
  expect(Number(off.opacity)).toBeLessThan(Number(free.opacity));
  await never!.hover({ force: true });
  expect((await look(never!)).fill).toBe(off.fill);
  await relevant!.hover();
  expect((await look(relevant!)).fill).toBe(on.fill);
  await always!.hover();
  expect((await look(always!)).fill).not.toBe(free.fill);
  await page.mouse.move(0, 0);
}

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
    await offLooksOff(page, notes.locator(".lvl"));
    const pane = (await notes.boundingBox())!;
    const table = (await notes.locator(".tbl").boundingBox())!;
    expect(table.x + table.width).toBeLessThanOrEqual(pane.x + pane.width + 1);
    await shot(page, `levels-${width}`);
  });

  test(`${width} px: an unseen folder is said, with Try again, not shown as no notes`, async ({ page }) => {
    const notes = await openNotes(page, width, { unread: true });
    await expect(notes.locator(".nl [role=alert]")).toContainText("The Notes folder can’t be read right now.");
    await expect(notes.getByRole("button", { name: "Try again" })).toBeVisible();
    await expect(notes.locator(".notes-empty")).toHaveCount(0);
    await shot(page, `unread-${width}`);
  });

  test(`${width} px: a note that can't be opened says it can't be read, and keeps the focus on the way out`, async ({ page }) => {
    const notes = await openNotes(page, width, { shut: true });
    const row = notes.locator(".nrow").filter({ hasText: "Test commands" });
    await row.press("Enter");
    await expect(notes.locator(".note-banner.bad")).toContainText("The Notes folder can’t be read right now.");
    const [again, dismiss] = ["Try again", "Dismiss"].map((name) => notes.getByRole("button", { name }));
    await expect(again!).toBeFocused();
    if (width === 420) { // one column: the two buttons go under the words, side by side
      const words = (await notes.locator(".note-banner.bad p").boundingBox())!;
      const [a, d] = [(await again!.boundingBox())!, (await dismiss!.boundingBox())!];
      expect(a.y).toBeGreaterThanOrEqual(words.y + words.height - 1);
      expect(d.y).toBe(a.y);
    }
    await shot(page, `open-failed-${width}`);
    await again!.press("Enter");
    await expect(again!).toBeFocused();
    await dismiss!.press("Enter");
    await expect(row).toBeFocused();
  });

  test(`${width} px: with only some notes unseen a quiet line says so under the list`, async ({ page }) => {
    const notes = await openNotes(page, width, { unread: true, some: true });
    await expect(notes.locator(".nrow")).toHaveCount(2);
    await expect(notes.locator(".nl [role=status]")).toHaveText("Some notes can’t be read right now.");
    await expect(notes.locator(".nl [role=alert]")).toHaveCount(0);
    await shot(page, `partial-${width}`);
  });

  test(`${width} px: bot settings shows a level that can't be picked the same way`, async ({ page }) => {
    await openApp(page, width, { agent: "rev" }); // Default has no form, so another bot
    await settle(page, "chat_folders", true, { chats: [], partial: false });
    await settle(page, "bot_list", true, { bots: [{ id: "rev", name: "Code Reviewer", role: "Code", color: 2, chats: 0, unread: 0 }], pins: [], hidden: 0, broken: [], partial: false });
    await page.locator('nav [data-bot="rev"]').click({ button: "right" });
    await page.getByRole("menuitem", { name: "Bot settings" }).click();
    const group = page.getByRole("group", { name: "demo-app/release" });
    await group.scrollIntoViewIfNeeded();
    await offLooksOff(page, group);
    await shot(page, `bot-levels-${width}`);
  });
}
