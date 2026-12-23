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

for (const width of [420, 1200]) {
  test(`${width} px: a 500-character memory fits, is changed in its row and focus comes back to it`, async ({ page }) => {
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

  for (const action of ["click Close", "Escape on Close", "Escape in Search"]) {
    test(`${width} px: ${action} closes Search and restores focus`, async ({ page }) => {
      await start(page, width);
      await openMemory(page, width, {});
      await page.keyboard.press("Meta+f");
      const search = page.getByRole("searchbox", { name: "Search bots and chats" });
      await expect(search).toBeFocused();

      const close = page.getByRole("button", { name: "Close Memory" });
      if (action === "Escape in Search") {
        await search.press("Escape");
      } else {
        // At 420 px the drawer makes Memory inert. Hide the drawer while Search is still open.
        if (width === 420) await page.keyboard.press("Meta+Backslash");
        if (action === "click Close") await close.click();
        else await close.press("Escape");
      }

      await expect(search).not.toBeFocused();
      await expect(memory(page)).toBeFocused();
      await expect(page.locator(".pane.mem")).toHaveCount(action === "Escape in Search" ? 1 : 0);
      await expect(memory(page)).toHaveAttribute("data-ring", action === "click Close" ? "off" : "on");
      if (action === "click Close") {
        await expect(memory(page)).toHaveCSS("outline-style", "none");
        await page.keyboard.press("ArrowRight");
      }
      await expect(memory(page)).toHaveCSS("outline-width", "1px");
      await expect(memory(page)).toHaveCSS("outline-offset", "-1px");
    });
  }
}

test("Tab goes Add then every row; a held Enter or a second click on a row presses nothing in Check", async ({ page }) => {
  await start(page, 1200);
  await openMemory(page, 1200, { own: { all: [note("a", "Reply in Thai.")] }, model: { all: [waiting("w", long)] } });
  await expect(page.getByRole("button", { name: "Close Memory" })).toBeFocused();
  const rows = page.locator(".mem-row");
  for (const next of [page.getByRole("button", { name: "Add a memory" }), rows.nth(0), rows.nth(1)]) {
    await page.keyboard.press("Alt+Tab"); // WebKit, as Safari: Option+Tab walks every control
    await expect(next).toBeFocused();
  }
  await page.keyboard.down("Enter");
  const cancel = page.getByRole("button", { name: "Cancel" });
  await expect(cancel).toBeFocused();
  await page.keyboard.down("Enter"); // the key is still down: this one repeats
  await page.keyboard.up("Enter");
  await expect(page.locator(".mem-panel .words")).toHaveText(long); // all 500, still open
  await expect(page.locator(".mem-panel").locator("textarea, input, [contenteditable]")).toHaveCount(0);
  expect(await page.locator(".mem-panel .words").evaluate((el) => el.scrollWidth <= el.clientWidth && el.scrollHeight <= el.clientHeight)).toBe(true);
  await page.keyboard.press("Escape");
  await expect(rows.nth(1)).toBeFocused();
  await rows.nth(1).dblclick();
  await expect(page.locator(".mem-panel")).toHaveCount(1);
});

test("a folder chat's Memory lists its folder and shows what a new chat reads", async ({ page }) => {
  await start(page, 1200, path);
  await page.locator("button.folder").click();
  await page.getByRole("menuitem", { name: "Memory for demo-app…" }).click();
  await answer(page, { own: { [`folder:${path}`]: [note("f", "Run unit tests before sending changes.")] }, folders: [path] });
  await expect(page.getByRole("heading", { name: "Any bot in the demo-app folder uses this" })).toBeVisible();
  await page.getByText("Show what a new chat reads").click();
  expect(await argsOf(page, "memory_preview")).toEqual({ folder: path, chat: "new" }); // S33 I34: from a chat, so the chat too
  await settle(page, "memory_preview", true, {
    notes: "Notes as formatted in Rust",
    codexFile: { name: "AGENTS.override.md", state: "sent", text: "Sample instruction. <b>Plain text.</b>", cut: true },
    codexDir: "~/.codex",
    claudeFile: { name: "CLAUDE.md", state: "missing", text: null, cut: false },
  });
  await expect(page.getByText("Notes as formatted in Rust")).toBeVisible();
  await expect(page.getByText("Your Codex file ~/.codex/AGENTS.override.md · read-only here")).toBeVisible();
  await expect(page.getByText("Sample instruction. <b>Plain text.</b>", { exact: false })).toBeVisible();
  await expect(page.getByText("… (cut at 32 KiB)")).toBeVisible();
});

const DATA: Data = {
  own: { all: [note("a", "Reply in Thai.", { pinned: true }), note("b", long)], "bot:rev": [note("r", "Be strict.")] },
  model: { all: [waiting("w", "Run pnpm seed before the end to end tests.")] },
};

for (const width of [420, 600, 1200]) {
  test(`${width} px: no sideways scroll in the list or any panel${width === 420 ? "; rows are 44 px" : ""}`, async ({ page }) => {
    await start(page, width);
    await openMemory(page, width, DATA);
    expect(await fits(page)).toBe(true);
    if (width === 420) for (const h of await page.locator(".mem-row").evaluateAll((all) => all.map((e) => e.getBoundingClientRect().height))) expect(h).toBeGreaterThanOrEqual(44);
    for (const [name, open] of [
      ["change", () => page.locator(".mem-row").filter({ hasText: "Reply in Thai." }).click()],
      ["check", () => page.locator(".mem-row").filter({ hasText: "pnpm seed" }).click()],
      ["add", () => page.getByRole("button", { name: "Add a memory" }).click()],
    ] as const) {
      await open();
      await expect(page.locator(".mem-panel")).toBeVisible();
      expect(await fits(page)).toBe(true);
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/${name}-${width}.png` });
      await page.keyboard.press("Escape");
      await expect(page.locator(".mem-panel")).toHaveCount(0);
    }
  });
}

for (const width of [420, 1200, 1600]) {
  test(`${width} px: Memory, Settings, New bot and bot settings start 16 px from the pane's left edge, 680 px at most`, async ({ page }) => {
    await start(page, width);
    const check = async (name: string, ...parts: string[]) => {
      const pane = (await page.locator(".pane.mem").boundingBox())!;
      for (const part of parts) {
        const lefts = await page.locator(`.pane.mem ${part}`).evaluateAll((all) => all.map((e) => {
          const r = document.createRange(); // where the words start, not the box (a row's fill is wider)
          r.selectNodeContents(e);
          return r.getBoundingClientRect().left;
        }));
        expect(lefts.length, `${name} ${part}`).toBeGreaterThan(0);
        for (const left of lefts) expect(Math.round(left - pane.x), `${name} ${part}`).toBe(16);
      }
      const col = (await page.locator(".pane.mem .col").first().boundingBox())!;
      expect(col.width, name).toBeLessThanOrEqual(680);
      expect(await fits(page), name).toBe(true);
      if (SHOTS && width > 420) await page.screenshot({ path: `${SHOTS}/${name}-${width}.png` });
    };

    await openMemory(page, width, DATA);
    await check("memory", ".mem-head h2", "p.mem-lead", ".mem-row .txt");
    await page.getByRole("button", { name: "Close Memory" }).click();

    await drawer(page, width);
    await page.getByRole("button", { name: "Settings", exact: true }).click();
    await settle(page, "mcp_servers_list", true, [{ name: "demo-notes", status: "on" }]);
    await check("settings", "h2", ".srv .nm");
    await page.keyboard.press("Escape");
    await expect(page.locator(".pane.mem")).toHaveCount(0);

    await drawer(page, width);
    await page.getByRole("button", { name: "New bot" }).click();
    await check("newbot", "h2");
    await page.keyboard.press("Escape");
    await expect(page.locator(".pane.mem")).toHaveCount(0);

    await drawer(page, width);
    await page.locator(".bot-row[data-bot=rev]").hover();
    await page.getByRole("button", { name: "More for Review" }).click();
    await page.getByRole("menuitem", { name: "Bot settings" }).click();
    await check("botsettings", "h2");
  });
}

for (const width of [420, 1200]) {
  test(`${width} px: a double click on Add or a row leaves focus in the panel`, async ({ page }) => {
    await start(page, width);
    await openMemory(page, width, { own: { all: [note("a1", "Use metric units.")] } });
    const inPanel = () => page.evaluate(() => !!document.activeElement?.closest("[data-panel]"));
    for (const opener of [page.getByRole("button", { name: "Add a memory" }), page.locator(".mem-row")]) {
      await opener.dblclick();
      await expect(page.locator(".mem-panel")).toBeVisible();
      expect(await inPanel()).toBe(true);
      await page.keyboard.press("Escape");
      await expect(page.locator(".mem-panel")).toHaveCount(0);
    }
  });
}

// a refused leave from the chat list: the reason is on the page behind it
test("420 px: words not saved keep Memory, and the chat list closes so \"Save or cancel\" is seen", async ({ page }) => {
  await start(page, 420);
  await openMemory(page, 420, { own: { all: [note("a", "Reply in Thai.")] } });
  await page.locator(".mem-row").click();
  const field = page.getByRole("textbox", { name: "Memory" });
  await field.fill("Reply in English.");
  await drawer(page, 420);
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await page.waitForTimeout(400); // the drawer's way out, for the picture
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/memory-refused-420.png` });
  await expect(page.locator("nav.chats")).toHaveCount(0);
  await expect(page.getByText("Save or cancel this one first.")).toBeVisible();
  await expect(field).toBeFocused();
  await expect(field).toHaveValue("Reply in English.");
});

test("420 px: a refused name keeps the bot's settings, and the chat list closes onto that field", async ({ page }) => {
  await start(page, 420);
  await drawer(page, 420);
  await page.locator(".bot-row[data-bot=rev]").hover();
  await page.getByRole("button", { name: "More for Review" }).click();
  await page.getByRole("menuitem", { name: "Bot settings" }).click();
  const name = page.locator("[data-field=name] input");
  await name.fill("Default");
  await page.keyboard.press("Meta+Backslash");
  await page.getByRole("button", { name: "Settings", exact: true }).click();
  await settle(page, "bot_save", false, { kind: "bot_name_taken" });
  await expect(page.locator("nav.chats")).toHaveCount(0);
  await expect(name).toBeFocused();
});
