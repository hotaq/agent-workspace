// S16 in the real built page (WebKit) with a fake Tauri: the provider marks in the model menu (owner's pick C v2,
// docs/design/S16-engine-switch/DECISION.md) at 1200 and 420 px wide, by real clicks, hovers and keys. Sample names only.
// SHOTS_DIR keeps a screenshot of each state.
import { expect, test, type Page } from "@playwright/test";
import { argsOf, fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.SHOTS_DIR;
const pane = "section.pane:not([hidden])";
const at = Math.floor(Date.now() / 1000);
const efforts = (...e: string[]) => e.map((effort) => ({ effort, description: null }));
const MODELS = [
  { id: "sample-codex", name: "sample-codex-large", description: "Sample: tuned for code", defaultEffort: "medium", isDefault: true, efforts: efforts("low", "medium", "high") },
  { id: "sample-codex-mini", name: "sample-codex-mini", description: "Sample: faster, lighter", defaultEffort: "low", isDefault: false, efforts: efforts("low", "medium") },
];
const CHATS = [
  { chat: "a", title: "Plan a reading list", createdAt: at, updatedAt: at, engine: "claude" },
  { chat: "b", title: "Seed the demo table", createdAt: at - 60, updatedAt: at - 60 },
];
const TURNS = [{ status: "completed", items: [{ kind: "user", text: "Seed the demo table with ten sample rows" }, { kind: "answer", text: "Here are ten sample rows (sample reply)." }] }];
const OWN = { pick: { model: "sample-codex", effort: "high" }, inUse: null };

const picker = (page: Page) => page.locator(`${pane} .box .pick-in`);
const menu = (page: Page) => page.locator(`${pane} .pick-menu`);
const mark = (page: Page, id: string) => page.locator(`${pane} .eng-col [role=tab][data-provider=${id}]`);
const pending = (page: Page) => page.evaluate(() => (window as unknown as { __fake: { pending: { cmd: string }[] } }).__fake.pending.map((p) => p.cmd));
type Box = { left: number; right: number; top: number; bottom: number };
const boxOf = (page: Page, sel: string): Promise<Box> => page.locator(sel).first().evaluate((e) => {
  const r = e.getBoundingClientRect();
  return { left: r.left, right: r.right, top: r.top, bottom: r.bottom };
});
const inside = (a: Box, b: Box) => a.left >= b.left - 0.5 && a.right <= b.right + 0.5 && a.top >= b.top - 0.5 && a.bottom <= b.bottom + 0.5;
const overlaps = (a: Box, b: Box) => a.left < b.right && b.left < a.right && a.top < b.bottom && b.top < a.bottom;

/** A new chat with the Claude engine on offer (the Mac app), or a started Codex chat */
async function setup(page: Page, width: number, height = 700, started = false) {
  await fakeTauri(page);
  await page.addInitScript(() => { (globalThis as unknown as { isTauri: boolean }).isTauri = true; }); // the Mac app: Claude is on offer
  await page.setViewportSize({ width, height });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: CHATS, next: null });
  await settle(page, "chat_folders", true, { chats: [], partial: false });
  await settle(page, "chat_new", true, { chat: "new-1" });
  await settle(page, "models_list", true, { models: MODELS });
  await settle(page, "chat_model", true, OWN);
  await settle(page, "chat_model", true, OWN);
  if (started) {
    if (width === 420) await page.locator("button.list-toggle:visible").click();
    await page.locator('li[data-managed-chat="b"] button.row').first().click();
    await settle(page, "chat_open", true, { chat: "b", model: "sample-codex", loaded: false, turns: TURNS, lastTurn: 1 });
    await expect(page.locator(`${pane} textarea`)).toBeEnabled();
    await page.waitForTimeout(300);
    for (const cmd of await pending(page)) if (cmd === "chat_model") await settle(page, "chat_model", true, { ...OWN, inUse: OWN.pick });
  }
}
async function openMenu(page: Page, status = "ready") {
  await picker(page).click();
  await expect(menu(page)).toBeVisible();
  if ((await pending(page)).includes("claude_status")) await settle(page, "claude_status", true, status);
}
async function shot(page: Page, name: string, width: number) {
  if (!SHOTS) return;
  await page.waitForTimeout(400); // the menu fades in
  await page.screenshot({ path: `${SHOTS}/${width}-${name}.png` });
}
/** The menu is in the window and Thinking (when it shows) is inside the menu, under the list */
async function fits(page: Page, width: number, height: number) {
  const m = await boxOf(page, `${pane} .pick-menu`);
  expect(inside(m, { left: 0, right: width, top: 0, bottom: height })).toBe(true);
  if (await menu(page).locator("[role=slider]").count()) {
    const s = await boxOf(page, `${pane} .pick-menu [role=slider]`);
    const l = await boxOf(page, `${pane} .pick-menu .pick-list`);
    expect(inside(s, m)).toBe(true);
    expect(s.top).toBeGreaterThanOrEqual(l.bottom - 0.5);
  }
}

for (const width of [1200, 420]) {
  test(`${width}: unknown note history explains why Claude cannot join`, async ({ page }) => {
    await setup(page, width, 700, true);
    await settle(page, "chat_engine_options", true, { claude: false, why: "note_history_unknown", busy: false });
    await openMenu(page);
    await expect(menu(page).locator(".eng-note")).toHaveText("Claude can’t join this chat: it has no record of which notes it was sent (it may be from before an update). Start a new chat to use Claude.");
    await fits(page, width, 700);
    await shot(page, "unknown-note-history", width);
  });

  test(`${width}: the menu has a mark per provider; the chat's own one is selected and its button shows that mark`, async ({ page }) => {
    await setup(page, width);
    await expect(picker(page).locator("svg.eng[data-engine=codex]")).toHaveCount(1);
    await openMenu(page);
    await expect(page.locator(`${pane} .eng-col[role=tablist]`)).toHaveAttribute("aria-orientation", "vertical");
    await expect(mark(page, "codex")).toHaveAttribute("aria-selected", "true");
    await expect(mark(page, "claude")).toHaveAttribute("aria-selected", "false");
    await expect(mark(page, "codex")).toHaveAttribute("aria-label", "Codex");
    // 32 px marks, logos in currentColor (16 px)
    const g = await mark(page, "codex").evaluate((b) => ({ w: b.getBoundingClientRect().width, h: b.getBoundingClientRect().height, svg: b.querySelector("svg")!.getBoundingClientRect().width, fill: b.querySelector("path")!.getAttribute("fill") }));
    expect(g).toEqual({ w: 32, h: 32, svg: 16, fill: "currentColor" });
    await expect(menu(page).getByText("sample-codex-large")).toBeVisible();
    await expect(page.locator(`${pane} .eng-col`)).not.toHaveAttribute("data-more", ""); // two marks fit: no fade
    await expect(menu(page).locator(".eng-note")).toHaveCount(0);
    await fits(page, width, 700);
    await page.mouse.move(0, 699);
    await shot(page, "codex", width);
  });

  test(`${width}: a click on the Claude mark shows its models; a click on one starts a Claude chat`, async ({ page }) => {
    await setup(page, width);
    await openMenu(page);
    await mark(page, "claude").click();
    await expect(mark(page, "claude")).toHaveAttribute("aria-selected", "true");
    await expect(menu(page).locator(".menu-label")).toHaveText("Claude");
    await expect(menu(page).locator("[role=slider]")).toHaveCount(0); // Thinking is Codex's
    await fits(page, width, 700);
    await page.mouse.move(0, 699);
    await shot(page, "claude-list", width);
    await menu(page).getByText("Claude Opus 5.5").click();
    expect(await argsOf(page, "chat_new")).toEqual({ engine: "claude", model: "claude-opus-5-5" });
    await settle(page, "chat_new", true, { chat: "new-claude" });
    await expect(page.locator(`${pane} textarea`)).toHaveAttribute("placeholder", "Ask Claude");
    // an empty Claude chat can still go back: its button opens the menu, with the Claude mark and its model name
    const own = page.locator(`${pane} .box .pick-in[aria-haspopup=menu]`);
    await expect(own.locator("svg.eng[data-engine=claude]")).toHaveCount(1);
    await expect(own.locator(".pm")).toHaveText("Claude Opus 5.5");
    await expect(own.locator(".pm")).toBeVisible(); // the name shows at 420 too (no effort to shorten to)
    await expect(page.locator(`${pane} .box .pick-in[data-locked]`)).toHaveCount(0);
    await shot(page, "claude-chosen", width);
    // another Claude model in the same pane: the menu marks the one in use, a click on another one asks Rust to replace the empty chat
    await openMenu(page);
    await expect(menu(page).getByRole("menuitemradio", { name: "Claude Opus 5.5" })).toHaveAttribute("aria-checked", "true");
    await expect(menu(page).getByRole("menuitemradio", { name: "Claude Sonnet 5.5" })).toHaveAttribute("aria-checked", "false");
    await fits(page, width, 700);
    await page.mouse.move(0, 699);
    await shot(page, "claude-model-menu", width);
    await menu(page).getByText("Claude Sonnet 5.5").click();
    expect(await argsOf(page, "chat_new")).toEqual({ engine: "claude", model: "claude-sonnet-5-5", replace: "new-claude" });
    await settle(page, "chat_new", true, { chat: "new-claude-2" });
    await expect(menu(page)).toHaveCount(0);
    await expect(own.locator(".pm")).toHaveText("Claude Sonnet 5.5");
    await expect(page.locator(`${pane} textarea`)).toHaveAttribute("placeholder", "Ask Claude");
    await openMenu(page);
    await expect(menu(page).getByRole("menuitemradio", { name: "Claude Sonnet 5.5" })).toHaveAttribute("aria-checked", "true");
    await expect(menu(page).getByRole("menuitemradio", { name: "Claude Opus 5.5" })).toHaveAttribute("aria-checked", "false");
    await page.mouse.move(0, 699);
    await shot(page, "claude-model-changed", width);
    await page.keyboard.press("Escape");
    await expect(menu(page)).toHaveCount(0);
    // the Codex mark is open in the empty Claude chat: one click moves the chat back (the menu closes, a new Codex chat)
    await openMenu(page);
    await expect(mark(page, "claude")).toHaveAttribute("aria-selected", "true");
    await expect(mark(page, "codex")).not.toHaveAttribute("aria-disabled", "true");
    await expect(menu(page).locator(".eng-note")).toHaveCount(0);
    await mark(page, "codex").click();
    expect(await argsOf(page, "chat_new")).toEqual({ replace: "new-claude-2" });
    await settle(page, "chat_new", true, { chat: "back-codex" });
    await expect(menu(page)).toHaveCount(0);
    await expect(page.locator(`${pane} textarea`)).not.toHaveAttribute("placeholder", "Ask Claude");
    await expect(picker(page).locator("svg.eng[data-engine=codex]")).toHaveCount(1);
  });

  test(`${width}: pointing at a mark shows its name to the right, over neither mark`, async ({ page }) => {
    await setup(page, width);
    await openMenu(page);
    await mark(page, "claude").hover();
    const tip = page.locator(`${pane} .pick-menu > .tip[role=tooltip]`);
    await expect(tip).toHaveText("Claude");
    const t = await boxOf(page, `${pane} .pick-menu > .tip`);
    const c = await boxOf(page, `${pane} [role=tab][data-provider=claude]`);
    const x = await boxOf(page, `${pane} [role=tab][data-provider=codex]`);
    expect(t.left).toBeGreaterThanOrEqual(c.right); // to the right
    expect(Math.abs((t.top + t.bottom) / 2 - (c.top + c.bottom) / 2)).toBeLessThan(1); // centred on the mark
    expect(overlaps(t, c) || overlaps(t, x)).toBe(false);
    expect(inside(t, { left: 0, right: width, top: 0, bottom: 700 })).toBe(true);
    await shot(page, "hover", width);
    await page.mouse.move(0, 699);
    await expect(tip).toHaveCount(0);
  });

  test(`${width}: keys: Shift+Tab from a model to the marks, arrows move between them, Right back into the list`, async ({ page }) => {
    await setup(page, width);
    await picker(page).focus(); // WebKit's Tab skips buttons unless the Mac's setting says otherwise
    await page.keyboard.press("ArrowUp");
    await expect(menu(page)).toBeVisible();
    if ((await pending(page)).includes("claude_status")) await settle(page, "claude_status", true, "ready");
    await expect(menu(page).locator("[aria-checked=true]")).toBeFocused();
    await page.keyboard.press("Shift+Tab");
    await expect(mark(page, "codex")).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(mark(page, "claude")).toBeFocused();
    await expect(mark(page, "claude")).toHaveAttribute("aria-selected", "true");
    await expect(page.locator(`${pane} .pick-menu > .tip`)).toHaveText("Claude"); // a focused mark says its name too
    const ring = await mark(page, "claude").evaluate((b) => getComputedStyle(b).outlineStyle);
    expect(ring).toBe("solid");
    await shot(page, "focus", width);
    await page.keyboard.press("ArrowRight");
    await expect(menu(page).getByRole("menuitemradio", { name: "Claude Opus 5.5" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(menu(page)).toHaveCount(0);
    await expect(picker(page)).toBeFocused();
    // opening again after viewing Claude: back on the chat's own provider, focus inside, keys still work (Dev 2's review)
    await page.keyboard.press("ArrowUp");
    if ((await pending(page)).includes("claude_status")) await settle(page, "claude_status", true, "ready");
    await expect(mark(page, "codex")).toHaveAttribute("aria-selected", "true");
    await expect(menu(page).locator("[aria-checked=true]")).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(menu(page)).toHaveCount(0);
  });

  test(`${width}: Claude not set up: a dot on its mark; its list has the one row that sets it up`, async ({ page }) => {
    await setup(page, width);
    await openMenu(page, "signed_out");
    await expect(mark(page, "claude").locator(".dot")).toHaveCount(1);
    await expect(mark(page, "codex").locator(".dot")).toHaveCount(0);
    await expect(mark(page, "claude")).toHaveAttribute("aria-label", "Claude · not set up yet");
    await mark(page, "claude").click();
    await expect(menu(page).locator('[data-claude="out"]')).toBeVisible();
    await fits(page, width, 700);
    await page.mouse.move(0, 699);
    await shot(page, "notready", width);
  });

  test(`${width}: a started chat: the Claude mark is off, a click does nothing, and one line says why`, async ({ page }) => {
    await setup(page, width, 700, true);
    await openMenu(page);
    await expect(mark(page, "claude")).toHaveAttribute("aria-disabled", "true");
    await mark(page, "claude").click({ force: true }); // a real click on it: aria-disabled, so Playwright would wait
    await expect(mark(page, "codex")).toHaveAttribute("aria-selected", "true");
    await expect(menu(page).locator(".eng-note")).toHaveText("To use Claude, start a new chat.");
    const n = await boxOf(page, `${pane} .pick-menu .eng-note`);
    const l = await boxOf(page, `${pane} .pick-menu .pick-list`);
    expect(inside(n, l)).toBe(true); // under the models, in the list
    await fits(page, width, 700);
    await page.mouse.move(0, 699);
    await shot(page, "started", width);
  });

  test(`${width}: a window too short for the marks: only the column scrolls, its bottom fades while more is below, Thinking stays`, async ({ page }) => {
    const height = 200;
    await setup(page, width, height);
    await openMenu(page);
    const col = page.locator(`${pane} .eng-col`);
    const g = await col.evaluate((c) => ({ scrolls: c.scrollHeight > c.clientHeight }));
    expect(g.scrolls).toBe(true);
    await expect(col).toHaveAttribute("data-more", "");
    await fits(page, width, height);
    const l = await boxOf(page, `${pane} .pick-menu .pick-list`);
    expect(l.bottom - l.top).toBeGreaterThanOrEqual(24); // #139: the list is squeezed, never to nothing (it was 43 px at 200)
    await page.mouse.move(0, height - 1);
    await shot(page, "short", width);
    await col.hover();
    await page.mouse.wheel(0, 200);
    await expect(col).not.toHaveAttribute("data-more", ""); // at the bottom: nothing more, no fade
    const mask = await col.evaluate((c) => getComputedStyle(c).getPropertyValue("mask-image") || getComputedStyle(c).getPropertyValue("-webkit-mask-image"));
    expect(mask).toBe("none");
  });
}
