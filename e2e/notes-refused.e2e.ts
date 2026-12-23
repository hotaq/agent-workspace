// A refused note (#330 and after): the red line reads as its own box's, and a [[ note that was refused is said above the
// page, never on a box of the note being edited. The note_* commands are answered inside the page; the words are made up.
import { expect, test, type Page } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.NOTES_SHOTS; // a folder: the screenshots are written there

async function notes(page: Page, kind: string, why: string, width: number) {
  await fakeTauri(page);
  await page.addInitScript(([kind, why]) => {
    const w = window as unknown as { __TAURI_INTERNALS__: { invoke: (cmd: string, args: unknown) => Promise<unknown> } };
    const bot = { agent: "default", label: "Default" };
    const orig = w.__TAURI_INTERNALS__.invoke;
    w.__TAURI_INTERNALS__.invoke = (cmd, args) => {
      switch (cmd) {
        case "note_list": return Promise.resolve({ notes: [], bots: [bot], bytes: 0, limit: 1000, truncated: false, accessUnsafe: false });
        case "access_get": return Promise.resolve({ bots: [bot], rules: [], accessUnsafe: false });
        case "access_preview": return Promise.resolve({ always: [], relevant: [] });
        case "note_create": return Promise.reject({ kind, message: "refused", why });
        default: return orig(cmd, args);
      }
    };
  }, [kind, why]);
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "new" });
  if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
  await page.getByRole("button", { name: "Notes", exact: true }).click();
  const pane = page.locator("section.notes-pane");
  await pane.getByRole("button", { name: "New note" }).first().click();
  return pane;
}

for (const width of [1200, 420]) {
  test(`${width} px: the words under a refused category sit nearer to it than to the title`, async ({ page }) => {
    const pane = await notes(page, "note_invalid", "folder", width);
    await pane.getByLabel("Category").fill("Work//Plan");
    await pane.locator(".ed-title").fill("Deploy steps");
    await pane.getByRole("button", { name: "Save", exact: true }).click();
    await expect(pane.locator(".field-err")).toContainText("no empty level");
    const box = async (s: string) => (await pane.locator(s).boundingBox())!;
    const [folder, said, title] = [await box(".ed-folder"), await box(".field-err"), await box(".ed-title")];
    expect(Math.round(said.y - (folder.y + folder.height))).toBe(8);
    expect(Math.round(title.y - (said.y + said.height))).toBe(12);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/category-refused-${width}.png` });
  });

  test(`${width} px: a refused [[ note is said above the page, inside its edges`, async ({ page }) => {
    const pane = await notes(page, "note_secret_detected", "title", width);
    await pane.locator("textarea.ed").pressSequentially("see [[sample-made-up-name");
    await pane.getByRole("option", { name: /New note/ }).click();
    const alert = pane.locator(".note-banner.bad[role=alert]");
    await expect(alert).toHaveText("The linked note wasn’t created: its Title looks like a key or token.Dismiss");
    await expect(pane.locator("[aria-invalid=true]")).toHaveCount(0);
    const b = (await alert.boundingBox())!;
    expect(b.x).toBeGreaterThanOrEqual(0);
    expect(b.x + b.width).toBeLessThanOrEqual(width);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/linked-refused-${width}.png` });
  });
}
