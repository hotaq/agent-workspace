// The Memory page as one list (docs/design/memory-simple), in the real built page (WebKit) with a fake Tauri.
// Sample text only. SHOTS_DIR keeps a screenshot of the pages at 1200 and 1600 px.
import { expect, type Page, test } from "@playwright/test";
import { argsOf, fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.SHOTS_DIR;
const path = "/Users/x/Projects/demo-app";
type Note = { id: string; text: string; updatedAt: number; engine?: string; chatId?: string; createdAt?: number; outside?: boolean; pinned?: boolean };
type Data = { own?: Record<string, Note[]>; model?: Record<string, Note[]>; folders?: string[] };
const note = (id: string, text: string, over: Partial<Note> = {}): Note => ({ id, text, updatedAt: Date.now(), ...over });
const waiting = (id: string, text: string, over: Partial<Note> = {}) => note(id, text, { engine: "codex", chatId: "c", createdAt: Date.now(), outside: true, ...over });
const BOT = { id: "rev", name: "Review", role: "General", color: 1, chats: 0, unread: 0 };
const DEFAULT = { id: "default", name: "Default", role: "General", color: 8, chats: 0, unread: 0 };
const long = "W".repeat(500);

async function start(page: Page, width: number, folder?: string) {
  await fakeTauri(page);
  await page.addInitScript(() => { (globalThis as unknown as { isTauri: boolean }).isTauri = true; }); // the Mac app: Settings is on offer
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "bot_list", true, { bots: [DEFAULT, BOT], pins: [], hidden: 0, broken: [], partial: false });
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "new", folder });
  await expect(page.locator("section.pane:not([hidden]) textarea")).toBeEnabled();
}
const memory = (page: Page) => page.getByRole("button", { name: "Memory", exact: true });
const drawer = async (page: Page, width: number) => {
  if (width <= 560 && (await page.locator("nav.chats").count()) === 0) await page.locator("button.list-toggle:visible").click();
};
/** Answers every list the page asks for, until it has all of them */
async function answer(page: Page, data: Data = {}) {
  await expect(page.locator(".pane.mem")).toBeVisible();
  await expect(async () => {
    await page.evaluate((d) => {
      const fake = (window as unknown as { __fake: { pending: { cmd: string; args: { folder?: string; bot?: string } | undefined; resolve: (v: unknown) => void }[] } }).__fake;
      for (const p of [...fake.pending]) {
        if (!/^memory_(list|model_list|folders)$/.test(p.cmd)) continue;
        const key = p.args?.bot ? `bot:${p.args.bot}` : p.args?.folder ? `folder:${p.args.folder}` : "all";
        const notes = (p.cmd === "memory_list" ? d.own : d.model)?.[key] ?? [];
        fake.pending.splice(fake.pending.indexOf(p), 1);
        p.resolve(p.cmd === "memory_folders" ? { folders: d.folders ?? [], unreadable: 0, hidden: 0, failed: [] } : { notes, bytes: 0, limit: 8192 });
      }
    }, data);
    await expect(page.locator(".pane.mem p.mem-lead[role=status]")).toHaveCount(0, { timeout: 100 });
  }).toPass({ timeout: 5_000 });
}
async function openMemory(page: Page, width: number, data: Data) {
  await drawer(page, width);
  await memory(page).click();
  await answer(page, data);
}
const fits = (page: Page) => page.locator(".pane.mem main").evaluate((main) => main.scrollWidth <= main.clientWidth);

// Temporary probe: while __hold is set, React's scheduler message is late, so passive effects run long after the commit
function hold() {
  const Real = window.MessageChannel;
  window.MessageChannel = class extends Real {
    constructor() {
      super();
      const post = this.port2.postMessage.bind(this.port2);
      this.port2.postMessage = (message: unknown) => {
        const ms = (window as unknown as { __hold?: number }).__hold;
        if (ms) setTimeout(() => post(message), ms);
        else post(message);
      };
    }
  };
}
for (const slow of [false, true]) for (let i = 0; i < 30; i++) for (const width of [420, 1200]) {
  test(`probe ${slow ? "held" : "plain"} #${i} ${width} px`, async ({ page }) => {
    if (slow) await page.addInitScript(hold);
    await start(page, width);
    await openMemory(page, width, { own: { all: [note("sample", long)] } });
    await expect(page.getByRole("textbox", { name: "Message" })).toHaveCount(0);
    expect(await fits(page)).toBe(true);
    await page.locator(".mem-row").click();
    const field = page.getByRole("textbox", { name: "Memory" });
    await expect(field).toBeFocused();
    await expect(field).toHaveValue(long);
    await expect(page.getByText("500 / 500")).toBeVisible();
    const save = page.getByRole("button", { name: "Save", exact: true });
    expect((await save.boundingBox())!.height).toBeGreaterThanOrEqual(32);
    await field.fill(long + "W");
    await expect(save).toBeDisabled();
    await field.fill("Keep\nshort notes");
    await field.press("Enter");
    expect(await argsOf(page, "memory_edit")).toEqual({ folder: null, id: "sample", text: "Keep short notes" });
    if (slow) await page.evaluate(() => { (window as unknown as { __hold: number }).__hold = 1500; });
    await settle(page, "memory_edit", true, note("sample", "Keep short notes"));
    const row = page.locator(".mem-row");
    await expect(row).toBeFocused();
    await expect(row).toHaveCSS("outline-width", "1px");
    await page.keyboard.press("Escape");
    await expect(memory(page)).toBeFocused();
    await expect(page.locator(".pane.mem")).toHaveCount(0);
    if (width === 420) {
      await page.keyboard.press("Escape");
      await expect(page.locator("button.list-toggle:visible")).toBeFocused();
    }
  });

}
