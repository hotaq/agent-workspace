// S19 in the real built page (WebKit) with a fake Tauri: the / command menu above the text box at 1200 and 420 px wide.
// `SLASH_SHOTS=<folder>` also saves a screenshot of each state (for review; not part of the check).
import { expect, test, type Page } from "@playwright/test";
import { argsOf, fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.SLASH_SHOTS;
const H = 700;
const pane = "section.pane:not([hidden])";
const box = (page: Page) => page.locator(`${pane} textarea`);
const menu = (page: Page) => page.locator(`${pane} .slash-pick`);
/** How many calls of `cmd` the page has made and not yet had settled (the fake keeps them waiting) */
const calls = (page: Page, cmd: string) => page.evaluate((c) => (window as unknown as { __fake: { pending: { cmd: string }[] } }).__fake.pending.filter((p) => p.cmd === c).length, cmd);
const at = Math.floor(Date.now() / 1000);

async function open(page: Page, width: number) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: H });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [{ chat: "c", title: "A saved Claude chat", createdAt: at, updatedAt: at, engine: "claude" }], next: null });
  await settle(page, "chat_folders", true, { chats: [], partial: false });
  await settle(page, "chat_new", true, { chat: "c1" });
  await expect(box(page)).toBeEnabled();
}
const shot = (page: Page, name: string, width: number) => (SHOTS ? page.screenshot({ path: `${SHOTS}/${width}-${name}.png`, animations: "disabled" }) : Promise.resolve(null));

/** The menu sits inside the window, left-aligned with the box, right above it (nothing overlaps the text) */
async function placed(page: Page, width: number) {
  const m = (await menu(page).boundingBox())!;
  const b = (await page.locator(`${pane} .box`).boundingBox())!;
  expect(m.x).toBeGreaterThanOrEqual(0);
  expect(m.x + m.width).toBeLessThanOrEqual(width + 0.5);
  expect(m.y).toBeGreaterThanOrEqual(0);
  expect(m.y + m.height).toBeLessThanOrEqual(b.y + 1);
  expect(Math.abs(m.x - b.x)).toBeLessThanOrEqual(2);
  expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
}

/** An empty chat's text is never cut or half hidden by the menu: every part of it that the menu covers is hidden (and the space stays) */
async function emptyClear(page: Page, hidden: boolean) {
  const r = await page.locator(`${pane} .col.blank`).evaluate((col) => {
    const m = document.querySelector("section.pane:not([hidden]) .slash-pick")?.getBoundingClientRect();
    return [...col.children].map((c) => {
      const b = c.getBoundingClientRect();
      const hit = !!m && b.left < m.right && b.right > m.left && b.top < m.bottom && b.bottom > m.top;
      return { tag: c.tagName, hit, hidden: getComputedStyle(c).visibility === "hidden", h: b.height };
    });
  });
  expect(r.length).toBeGreaterThan(0);
  for (const c of r) {
    expect(c.hidden, `${c.tag} hidden=${c.hidden}`).toBe(hidden);
    if (hidden) expect(c.h, `${c.tag} keeps its space`).toBeGreaterThan(0);
  }
  return r;
}

for (const width of [1200, 420]) {
  test(`${width} px: Codex: closed, open, filtered, no match, Esc, a path, focus stays in the box on click`, async ({ page }) => {
    await open(page, width);
    await box(page).focus();
    await expect(menu(page)).toHaveCount(0);
    await shot(page, "A-closed", width);

    await box(page).pressSequentially("/");
    await expect(menu(page)).toBeVisible();
    await expect(menu(page).getByRole("option")).toHaveCount(1);
    await expect(menu(page).getByRole("option", { name: /compact/ })).toHaveAttribute("aria-selected", "true");
    await expect(box(page)).toHaveAttribute("aria-activedescendant", /compact/);
    await placed(page, width);
    await emptyClear(page, true);
    await shot(page, "A-open", width);

    await box(page).pressSequentially("com");
    await expect(menu(page).getByRole("option")).toHaveCount(1);
    await placed(page, width);
    await shot(page, "A-filtered", width);

    await box(page).pressSequentially("x");
    await expect(menu(page)).toHaveCount(0); // no match closes it; the text stays
    await expect(box(page)).toHaveValue("/comx");
    await shot(page, "A-no-match", width);

    await box(page).fill("/usr/bin/env");
    await expect(menu(page)).toHaveCount(0);
    await box(page).press("Enter");
    expect(await argsOf(page, "chat_send")).toEqual({ text: "/usr/bin/env", chat: "c1" }); // a path is a normal message
    await settle(page, "chat_send", true, { turn: 1, chat: "c1" });
  });

  test(`${width} px: Codex: Esc closes only the menu; a click on the row keeps focus and asks Codex to compact (nothing sent as a message)`, async ({ page }) => {
    await open(page, width);
    await box(page).fill("/co");
    await expect(menu(page)).toBeVisible();
    await box(page).press("Escape");
    await expect(menu(page)).toHaveCount(0);
    await emptyClear(page, false); // the menu is gone: the text is back where it was
    await expect(box(page)).toHaveValue("/co");
    await expect(box(page)).toBeFocused();
    await box(page).fill("");
    await box(page).fill("/");
    await expect(menu(page)).toBeVisible();
    // a real pointer: mousedown must not take the focus from the box
    const row = menu(page).getByRole("option", { name: /compact/ });
    const r = (await row.boundingBox())!;
    await page.mouse.move(r.x + r.width / 2, r.y + r.height / 2);
    await page.mouse.down();
    await expect(box(page)).toBeFocused();
    await page.mouse.up();
    // the click asks Rust once; here Codex is still answering (busy): a notice, the text stays, and no message went out
    await expect.poll(() => calls(page, "chat_compact")).toBe(1);
    await settle(page, "chat_compact", false, { kind: "busy", message: "sample", chat: "c1" });
    await expect(page.locator(`${pane} .hint`)).toContainText("Wait until this reply finishes");
    await expect(box(page)).toHaveValue("/");
    expect(await calls(page, "chat_send")).toBe(0);
    await expect(box(page)).toBeFocused();
    await shot(page, "A-focus-ring", width);
  });

  test(`${width} px: Codex busy: the row is dimmed with its reason and Enter sends nothing`, async ({ page }) => {
    await open(page, width);
    await box(page).fill("Seed the demo table with sample rows");
    await box(page).press("Enter");
    await expect(page.locator(`${pane} .btn.stop`)).toBeVisible();
    await box(page).fill("/");
    await expect(menu(page)).toBeVisible();
    const row = menu(page).getByRole("option", { name: /compact/ });
    await expect(row).toHaveAttribute("aria-disabled", "true");
    await expect(row).toContainText("Wait until this reply finishes");
    await expect(menu(page)).toContainText("Esc closes");
    await placed(page, width);
    await shot(page, "A-busy", width);
    await box(page).fill("/compact");
    await box(page).press("Enter");
    await expect(box(page)).toHaveValue("/compact");
  });

  test(`${width} px: Claude folder chat: the row is dimmed with its reason; Enter sends nothing and shows the notice (R7)`, async ({ page }) => {
    await open(page, width);
    if (width === 420) await page.locator("button.list-toggle:visible").click();
    await page.locator('li[data-managed-chat="c"] button.row').click();
    await settle(page, "chat_open", true, { chat: "c", engine: "claude", model: "claude-haiku-5-5", folder: "/work/demo-app", loaded: false, turns: [], lastTurn: 0 });
    await expect(box(page)).toHaveAttribute("placeholder", "Ask Claude");
    await box(page).fill("/");
    await expect(menu(page)).toBeVisible();
    const row = menu(page).getByRole("option", { name: /compact/ });
    await expect(row).toHaveAttribute("aria-disabled", "true");
    await expect(row).toContainText("Not available in folder chats yet");
    await emptyClear(page, true);
    // a dimmed row looks dimmed all the way: the typed part has no underline and the row's colour
    const mark = await row.locator("mark").evaluate((m) => ({ deco: getComputedStyle(m).textDecorationLine, color: getComputedStyle(m).color, row: getComputedStyle(m.closest(".mi")!).color }));
    expect(mark.deco).toBe("none");
    expect(mark.color).toBe(mark.row);
    await placed(page, width);
    await shot(page, "A-claude-disabled", width);
    await box(page).fill("/compact");
    await box(page).press("Enter");
    await expect(page.locator(`${pane} .hint`)).toContainText("/compact isn’t available in folder chats yet. Nothing was sent.");
    await expect(box(page)).toHaveValue("/compact");
    expect(await calls(page, "chat_send")).toBe(0);
    expect(await calls(page, "chat_compact")).toBe(0); // a Claude folder chat never asks Rust to compact (R7)
    await shot(page, "A-claude-notice", width);
    // any other /command (#216: the CLI would run it): the same line and look, a shorter text, nothing sent, the text stays
    await box(page).fill("/model opus");
    await expect(page.locator(`${pane} .hint`)).not.toContainText("Nothing was sent");
    await box(page).press("Enter");
    await expect(page.locator(`${pane} .hint`)).toHaveText("Only /compact works in Claude chats. Nothing was sent.");
    await expect(box(page)).toHaveValue("/model opus");
    expect(await calls(page, "chat_send")).toBe(0);
    await shot(page, "B-claude-slash-notice", width);
    await box(page).fill("\n/clear");
    await box(page).press("Enter");
    await expect(page.locator(`${pane} .hint`)).toContainText("Only /compact works in Claude chats.");
    expect(await calls(page, "chat_send")).toBe(0);
    await box(page).fill("/usr/bin/x");
    await expect(page.locator(`${pane} .hint`)).not.toContainText("Nothing was sent");
  });
}
