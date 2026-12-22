// S8 layout A in a real engine (docs/stories/S8-saved-chats.md, criterion "e2e (WebKit) layout checks"): the list at
// 1200 px and the drawer at 420 px. Rows are at least 32 px high (compact sizes: 32 px targets on a Mac with a mouse, Engineering Lead, S9), the chat column stays at most 680 px, and a closed
// drawer never covers the text box.
import { expect, type Locator, type Page, test } from "@playwright/test";
import { argsOf, fakeTauri, openChats, settle } from "./fake-tauri.ts";

const now = Math.floor(Date.now() / 1000);
const ROWS = [
  { chat: "c-1", title: "ช่วยสรุปบทความเรื่องการจัดการเวลาให้หน่อย ยาวพอที่จะถูกตัดด้วยจุดสามจุด", createdAt: now - 60, updatedAt: now - 60 },
  { chat: "c-2", title: "อธิบาย Rust ownership", createdAt: now - 86_400, updatedAt: now - 86_400 },
  { chat: "c-3", title: "แปลอีเมลเป็นภาษาอังกฤษ", createdAt: now - 9 * 86_400, updatedAt: now - 9 * 86_400 },
];

async function open(page: Page, width: number) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: ROWS, next: null });
  await settle(page, "chat_new", true, { chat: "new-1" });
  await expect(page.locator("section.pane:not([hidden]) textarea")).toBeEnabled();
}
const box = (page: Page) => page.locator("section.pane:not([hidden]) .box");

test("420 px: Delete confirm owns Escape and Tab, and Enter on Cancel keeps the chat", async ({ page }) => {
  await open(page, 420);
  await openChats(page);
  const row = page.locator('[data-managed-chat="c-1"] button.row');
  await row.focus();
  await page.keyboard.press("Meta+Backspace");
  const confirm = page.getByRole("alertdialog", { name: /Delete/ });
  const cancel = confirm.getByRole("button", { name: "Cancel" });
  const remove = confirm.getByRole("button", { name: "Delete", exact: true });
  await expect(cancel).toBeFocused();
  await expect(cancel).toHaveAttribute("data-ring", "off");
  await expect(cancel).toHaveCSS("outline-style", "none");
  await page.keyboard.press("Shift");
  await expect(cancel).toHaveAttribute("data-ring", "on");
  await expect(cancel).toHaveCSS("outline-style", "solid");
  await page.keyboard.press("Enter");
  await expect(confirm).toHaveCount(0);
  await expect(row).toBeFocused();
  await page.keyboard.press("Meta+Backspace");
  await page.keyboard.press("Escape");
  await expect(confirm).toHaveCount(0);
  await expect(row).toBeFocused(); // Esc canceled the confirm and left the panel open.
  await page.keyboard.press("Meta+Backspace");
  await page.keyboard.press("Tab");
  await expect(remove).toBeFocused();
  await page.keyboard.press("Enter");
  expect(await argsOf(page, "chat_delete")).toEqual({ chat: "c-1", archived: false });
  await settle(page, "chat_delete", true);
  await expect(row).toHaveCount(0);
  await expect(page.locator('[data-managed-chat="c-2"] button.row')).toBeFocused();
});

for (const width of [420, 1200]) {
  test(`${width} px: restoring a chat row shows its focus ring only after keyboard input`, async ({ page }) => {
    await open(page, width);
    await openChats(page);
    const item = page.locator('[data-managed-chat="c-1"]');
    const row = item.locator("button.row");
    const more = item.getByRole("button", { name: /^More/ });
    const cancel = page.getByRole("alertdialog").getByRole("button", { name: "Cancel" });

    await row.focus();
    await page.keyboard.press("Shift");
    await more.click();
    await page.getByRole("menuitem", { name: /Delete/ }).click();
    await expect(cancel).toBeFocused();
    await cancel.click();
    await expect(row).toBeFocused();
    await expect(row).toHaveCSS("outline-style", "none");
    await page.keyboard.press("Shift");
    await expect(row).toHaveCSS("outline-style", "solid");

    await page.keyboard.press("Meta+Backspace");
    await page.keyboard.press("Escape");
    await expect(row).toBeFocused();
    await expect(row).toHaveCSS("outline-style", "solid");

    await more.click();
    await more.click();
    await expect(more).toBeFocused();
    await expect(more).toHaveCSS("outline-style", "none");
    await page.keyboard.press("Shift+F10");
    await page.keyboard.press("Escape");
    await expect(more).toBeFocused();
    await expect(more).toHaveCSS("outline-style", "solid");

    const heading = page.locator(".chats-of .group").first();
    await more.click();
    await heading.click();
    await expect(more).toBeFocused();
    await expect(more).toHaveCSS("outline-style", "none");
    await page.keyboard.press("Shift"); // the first key after the click on the heading shows the ring (S12 follow-up, #88 QA)
    await expect(more).toHaveCSS("outline-style", "solid");

    await page.keyboard.press("Meta+Backspace");
    await expect(cancel).toBeFocused();
    await heading.click();
    await expect(row).toBeFocused();
    await expect(row).toHaveCSS("outline-style", "none");
    await page.keyboard.press("Shift");
    await expect(row).toHaveCSS("outline-style", "solid");

    await more.click();
    // a press elsewhere (at 420 the search field is in the shut drawer) keeps the focus it took
    const elsewhere = width === 420 ? page.locator("section.pane:not([hidden]) textarea") : page.getByRole("searchbox");
    await elsewhere.click();
    await expect(elsewhere).toBeFocused();
  });
}

test("mouse Rename, Archive and Unarchive return focus without a ring", async ({ page }) => {
  await open(page, 1200);
  await openChats(page);
  const item = page.locator('[data-managed-chat="c-1"]');
  const row = item.locator("button.row");
  const more = item.getByRole("button", { name: /^More/ });
  await row.hover();
  await more.click();
  await page.getByRole("menuitem", { name: /Rename/ }).click();
  const name = item.getByRole("textbox");
  await name.fill("Renamed sample");
  await page.locator(".chats-of .group").first().click();
  await settle(page, "chat_rename", true, "Renamed sample");
  await expect(row).toHaveText("Renamed sample");
  await expect(row).not.toBeFocused();

  await row.hover();
  await more.click();
  await page.getByRole("menuitem", { name: "Archive", exact: true }).click();
  await settle(page, "chat_archive", true);
  const next = page.locator('[data-managed-chat="c-2"] button.row');
  await expect(next).toBeFocused();
  await expect(next).toHaveCSS("outline-style", "none");

  await page.locator(".chats-of .archived-row").click();
  await row.hover();
  await more.click();
  await page.getByRole("menuitem", { name: "Unarchive" }).click();
  await settle(page, "chat_unarchive", true);
  const back = page.locator(".chats-of .back");
  await expect(back).toBeFocused();
  await expect(back).toHaveCSS("outline-style", "none");
  await page.keyboard.press("Shift");
  await expect(back).toHaveCSS("outline-style", "solid");
});

for (const { name, title, height } of [
  { name: "short", title: "Saved chat 32", height: 640 },
  { name: "512-byte", title: "W".repeat(512), height: 480 },
]) {
  test(`420 and 1200 px: Last-row Delete confirm fits inside the Chats panel with a ${name} title`, async ({ page }) => {
    const many = Array.from({ length: 32 }, (_, i) => ({
      chat: `last-${i}`, title: i === 31 ? title : `Saved chat ${i + 1}`, createdAt: now - i, updatedAt: now - i,
    }));
    for (const width of [420, 1200]) {
      await fakeTauri(page);
      await page.setViewportSize({ width, height });
      await page.goto("/");
      await settle(page, "chat_list", true, { chats: many, next: null });
      await settle(page, "chat_new", true, { chat: "new-1" });
      await openChats(page);
      const rows = page.locator(".chats-of .rows");
      const row = rows.getByRole("button", { name: `Codex ${title}`, exact: true }); // the row reads its engine first (S15 spec 4)
      await rows.evaluate((el) => { el.scrollTop = el.scrollHeight; });
      await row.focus();
      await page.keyboard.press("Meta+Backspace");
      const dialog = page.getByRole("alertdialog", { name: /Delete/ });
      await expect(dialog).toHaveAccessibleName(`Delete “${title}”?`);
      await expect(dialog.getByRole("button", { name: "Cancel" })).toBeFocused();
      await expect.poll(() => rows.evaluate((el) => {
        const dialog = el.querySelector('[role="alertdialog"]')!.getBoundingClientRect();
        const box = el.getBoundingClientRect();
        return dialog.top >= box.top - 1 && dialog.bottom <= Math.min(box.bottom, innerHeight) + 1;
      })).toBe(true);
      await page.keyboard.press("Escape");
      await expect(row).toBeFocused();
    }
  });
}

/** Focus stays inside the element's box (owner, 2026-12-05): each header icon, focused from the keyboard, draws its line
 *  inside (width + offset ≤ 0, no outer shadow) and sits inside the window (Tester, #56) */
async function ringsFit(page: Page) {
  const icons = page.locator("section.pane:not([hidden]) header .icon");
  const n = await icons.count();
  expect(n).toBeGreaterThan(0);
  for (let i = 0; i < n; i++) {
    await keyFocus(page, icons.nth(i));
    const m = await icons.nth(i).evaluate(insideBox);
    expect(m.visible).toBe(true);
    expect(m.style).toBe("solid");
    expect(m.out).toBeLessThanOrEqual(0);
    expect(m.outerShadow).toBe(false);
    expect(Math.min(...m.room)).toBeGreaterThanOrEqual(0);
  }
  await page.evaluate(() => (document.activeElement as HTMLElement | null)?.blur());
}
/** Keyboard focus as buttons.e2e does it: macOS WebKit does not Tab to buttons and a modifier key does not count, so an
 *  arrow key in the text box first, then focus from code counts as keyboard focus (:focus-visible) */
async function keyFocus(page: Page, el: Locator, from = "section.pane:not([hidden]) textarea") {
  await page.locator(from).focus();
  await page.keyboard.press("ArrowRight");
  await el.evaluate((e) => (e as HTMLElement).focus());
  expect(await el.evaluate((e) => e.matches(":focus-visible"))).toBe(true);
}
/** A colour token as the engine computes it, so the test follows token changes */
const tokenColor = (page: Page, token: string) => page.evaluate((t) => { const d = document.createElement("i"); d.style.color = `var(${t})`; document.body.append(d); const c = getComputedStyle(d).color; d.remove(); return c; }, token);
/** Where an element's focus line ends, measured from its edge (≤ 0 is inside), and its room in the window */
function insideBox(e: Element) {
  const s = getComputedStyle(e), r = e.getBoundingClientRect();
  return { visible: e.matches(":focus-visible"), style: s.outlineStyle, out: parseFloat(s.outlineWidth) + parseFloat(s.outlineOffset),
    outerShadow: s.boxShadow !== "none" && s.boxShadow.split(/,(?![^(]*\))/).some((x) => !x.includes("inset")),
    room: [r.left, r.top, innerWidth - r.right], bg: s.backgroundColor, line: s.outlineColor, color: s.color };
}

/** The search field sits inside the sidebar's top row (S33): ≥ 4 px clear above and below; text fields show focus with
 *  a lighter 1 px line, never the 2 px ring (owner, #63) */
async function fieldInTop(page: Page) {
  const m = await page.locator("nav .chats-top").evaluate((top) => {
    const t = top.getBoundingClientRect(), field = top.querySelector(".bot-search")!, input = top.querySelector("input")!, f = field.getBoundingClientRect();
    const fs = getComputedStyle(field), is = getComputedStyle(input);
    const ring = (s: CSSStyleDeclaration) => (s.outlineStyle === "none" ? 0 : parseFloat(s.outlineWidth) + Math.max(0, parseFloat(s.outlineOffset)));
    return { clear: [f.top - t.top, t.bottom - f.bottom], h: f.height, out: Math.max(ring(fs), ring(is)), line: fs.boxShadow, focused: document.activeElement === input };
  });
  expect(m.focused).toBe(true);
  for (const c of m.clear) expect(c).toBeGreaterThanOrEqual(3.5);
  expect(m.h).toBeGreaterThanOrEqual(32);
  expect(m.out).toBe(0);
  expect(m.line).toContain("inset");
}
async function softFocus(page: Page) {
  const t = page.locator("section.pane:not([hidden]) textarea");
  await t.focus();
  const m = await t.evaluate((el) => [getComputedStyle(el), getComputedStyle(el.closest(".box")!)].map((s) => (s.outlineStyle === "none" ? 0 : parseFloat(s.outlineWidth))));
  expect(m).toEqual([0, 0]);
  // the box's own 1 px line turns lighter (--field-focus = --ink-2)
  await expect.poll(() => t.evaluate((el) => getComputedStyle(el.closest(".box")!).boxShadow)).toContain("rgb(161, 161, 166)");
}

/** How far each part is from the pane's left and right edges */
async function insets(page: Page, ...parts: string[]) {
  const pane = page.locator("section.pane:not([hidden])");
  const p = (await pane.boundingBox())!;
  return Promise.all(parts.map(async (part) => {
    const b = (await pane.locator(part).first().boundingBox())!;
    return { part, left: Math.round(b.x - p.x), right: Math.round(p.x + p.width - b.x - b.width) };
  }));
}
/** The parts take the pane's width, --side in from both edges (owner, 2026-12-22) */
const fillPane = async (page: Page, ...parts: string[]) => expect(await insets(page, ...parts)).toEqual(parts.map((part) => ({ part, left: 16, right: 16 })));

test("1200 px: the list beside the chat; rows ≥ 32 px; the text box takes the pane's width; ⌘\\ hides the list", async ({ page }) => {
  await open(page, 1200);
  const nav = page.locator("nav.chats");
  await expect(nav).toBeVisible();
  const navBox = (await nav.boundingBox())!;
  expect(Math.round(navBox.width)).toBe(312); // S33: the bots sidebar
  for (const h of await page.locator("nav .bot-row").evaluateAll((els) => els.map((e) => e.getBoundingClientRect().height))) expect(h).toBeGreaterThanOrEqual(32);
  // no + in the chat (owner, S9 round 4). The top row (S33): search, + New bot, ◫; the bottom bar stays at the bottom
  await expect(page.locator(".new-chat")).toHaveCount(0);
  const bar = (await page.locator("nav .chats-bottom").boundingBox())!;
  expect(Math.abs(bar.y + bar.height - (navBox.y + navBox.height))).toBeLessThanOrEqual(1);
  const plus = (await page.getByRole("button", { name: "New bot" }).boundingBox())!;
  expect([Math.round(plus.width), Math.round(plus.height)]).toEqual([32, 32]);
  const hb = (await page.locator("nav .list-hide").boundingBox())!;
  expect(navBox.x + navBox.width - (hb.x + hb.width)).toBeLessThan(20); // ◫ on the right of the list's top row (owner, S9)
  await page.keyboard.press("Meta+f");
  await expect(page.getByRole("searchbox")).toBeFocused();
  await fieldInTop(page);
  await page.keyboard.press("Escape");
  // the list never sits over the chat
  await softFocus(page);
  const b = (await box(page).boundingBox())!;
  expect(b.x).toBeGreaterThanOrEqual(navBox.x + navBox.width);
  await fillPane(page, ".box");
  // the saved chats are in the header's Chats panel (S33)
  await openChats(page);
  const panel = page.locator(".chats-of");
  const rows = panel.locator("section button.row");
  await expect(rows).toHaveCount(3);
  // a long title is cut on one line and fades out (S9 system B: a mask, no "…")
  const title = rows.nth(0).locator(".title");
  expect(await title.evaluate((e) => e.scrollWidth > e.clientWidth && getComputedStyle(e).webkitMaskImage.startsWith("linear-gradient"))).toBe(true);
  // only a name that does not fit fades (Tester, #63): the fade is 24 px on the long one, 0 on one that fits
  await expect.poll(() => title.evaluate((e) => getComputedStyle(e).getPropertyValue("--fade"))).toBe("24px");
  expect(await rows.nth(1).locator(".title").evaluate((e) => [e.scrollWidth <= e.clientWidth, getComputedStyle(e).getPropertyValue("--fade")])).toEqual([true, "0px"]);
  // rows are one 32 px line, groups 16 px apart; the engine icon 12 px into its row, then 8 px and the name (S15 spec 4)
  const geo = await panel.evaluate((panel) => {
    const r = (e: Element) => e.getBoundingClientRect();
    // .rows: the panel sits inside section.pane, so a bare "section …" would take New chat and Archived too
    const rows = [...panel.querySelectorAll(".rows button.row")], heads = [...panel.querySelectorAll(".rows .group")];
    return { h: rows.map((e) => r(e).height), x: rows.map((e) => r(e.querySelector(".title")!).left - r(e).left), icon: rows.map((e) => r(e.querySelector("svg.eng")!).left - r(e).left),
      gaps: heads.slice(1).map((h) => r(h).top - r(h.closest("section")!.previousElementSibling!.querySelector("li:last-child")!).bottom) };
  });
  expect(geo.h.every((h) => Math.abs(h - 32) <= 0.5)).toBe(true);
  expect(geo.icon.every((x) => Math.abs(x - 12) <= 0.5)).toBe(true);
  expect(geo.x.every((x) => Math.abs(x - 36) <= 0.5)).toBe(true);
  expect(geo.gaps.every((g) => g >= 12 && g <= 16.5)).toBe(true);
  // open a saved chat: the panel shuts; opened again, the open row has the surface background
  await rows.nth(1).click();
  await expect(panel).toHaveCount(0);
  await settle(page, "chat_open", true, { chat: "c-2", loaded: false, turns: [{ status: "completed", items: [{ kind: "user", text: "q" }, { kind: "answer", text: "a" }] }], lastTurn: 0 });
  const name = page.locator("section.pane:not([hidden]) header .bot-chats-btn .nm");
  await expect(name).toHaveText("อธิบาย Rust ownership");
  await openChats(page);
  const current = panel.locator('button.row[aria-current="true"]');
  await expect(current).toHaveCount(1);
  await page.mouse.move(600, 600); // not the hover fill
  await expect.poll(() => current.evaluate((e) => getComputedStyle(e).backgroundColor)).toBe("rgb(58, 58, 60)"); // --soft on the panel's --surface, after its 120 ms fade
  await page.keyboard.press("Escape");
  await expect(panel).toHaveCount(0);
  await fillPane(page, ".box");
  await page.keyboard.press("Meta+Backslash");
  await expect(nav).toHaveCount(0);
  await expect(name).toHaveText("อธิบาย Rust ownership");
  await expect(page.locator("section.pane:not([hidden]) header .new-chat")).toHaveCount(0); // no + in the header either
  await fillPane(page, ".box");
  await ringsFit(page);
});

test("two real bots, 420 to 1200 px: the bot's name, Send, the Chats panel and the pin menu stay in sight (S33)", async ({ page }) => {
  await open(page, 561);
  await settle(page, "bot_list", true, { bots: [{ id: "default", name: "Default", role: "General", color: 8, chats: 3, unread: 0 }, { id: "rev", name: "Code Reviewer", role: "Code", color: 2, chats: 0, unread: 1 }], pins: [], hidden: 0, broken: [], partial: false });
  const pane = page.locator("section.pane:not([hidden])");
  await openChats(page);
  await pane.locator(".chats-of button.row", { hasText: ROWS[0].title }).click(); // the long title
  await settle(page, "chat_open", true, { chat: "c-1", loaded: false, turns: [], lastTurn: 0 });
  const edge = async (el: Locator) => { const b = (await el.boundingBox())!; return { left: b.x, right: b.x + b.width, width: b.width }; };
  for (const width of [561, 700, 760, 761, 900, 1200]) {
    await page.setViewportSize({ width, height: 700 });
    expect((await edge(pane.locator(".bot-who b"))).width, `name at ${width}`).toBeGreaterThanOrEqual(40);
    expect((await edge(pane.getByRole("button", { name: "Send" }))).right, `Send at ${width}`).toBeLessThanOrEqual(width);
    await openChats(page);
    expect((await edge(pane.locator(".chats-of"))).right, `panel at ${width}`).toBeLessThanOrEqual(width);
    await page.keyboard.press("Escape");
    await page.locator('nav [data-bot="rev"]').click({ button: "right" });
    const menu = await edge(page.locator("nav .bot-menu"));
    const nav = await edge(page.locator("nav.chats"));
    expect(menu.left, `menu at ${width}`).toBeGreaterThanOrEqual(nav.left);
    expect(menu.right, `menu at ${width}`).toBeLessThanOrEqual(nav.right);
    await page.keyboard.press("Escape");
  }
  // 420 px: the same rows in the drawer, the unread count and the menu in the window
  await page.setViewportSize({ width: 420, height: 700 });
  await pane.locator("header .list-toggle").click();
  const rev = page.locator('nav.drawer [data-bot="rev"]');
  expect((await edge(rev.locator("b"))).width).toBeGreaterThanOrEqual(40);
  await expect(rev).toContainText("1");
  await rev.click({ button: "right" });
  const menu = await edge(page.locator("nav .bot-menu"));
  expect(menu.left).toBeGreaterThanOrEqual(0);
  expect(menu.right).toBeLessThanOrEqual(420);
});

for (const width of [420, 700, 1200, 1600]) {
  test(`${width} px: the chat and its text box take the pane's width; reply text keeps 680 px; Working shows, Ready is only said (owner, 2026-12-22)`, async ({ page }) => {
    await open(page, width);
    const pane = page.locator("section.pane:not([hidden])");
    const status = pane.locator("header .status");
    const shown = async () => (await status.boundingBox())!.width > 1; // .sr is 1 px
    await expect(status).toHaveText("Codex · Ready");
    expect(await shown()).toBe(false);
    await fillPane(page, ".col", ".folder-row", ".box");
    if (width > 560) expect((await insets(page, "header .bot-who .bot-av"))[0].left).toBe(16); // the list is open: the column is right under the avatar
    await pane.locator("textarea").fill("Plan a reading list");
    await page.keyboard.press("Enter");
    await expect(status).toHaveText("Codex · Working");
    expect(await shown()).toBe(true);
    await pane.locator("textarea").fill("Then sort it by length");
    await page.keyboard.press("Tab");
    await expect(pane.locator(".queued")).toBeVisible();
    await fillPane(page, ".col", ".codex", ".box");
    const [strip] = await insets(page, ".queued");
    expect(strip.left).toBe(strip.right); // the strip sits on the box's middle
    const long = "Start with the short books and keep the long ones for the holidays. ".repeat(6);
    const code = `\`\`\`txt\n${long}\n\`\`\``;
    const inItem = `1. ${long}\n   ${code.replaceAll("\n", "\n   ")}\n   ${long}`;
    const inTask = `- [x] ${long}\n  ${code.replaceAll("\n", "\n  ")}`;
    const inQuote = `> ${code.replaceAll("\n", "\n> ")}`;
    await settle(page, "chat_send", true, { text: `${long}\n\n| Book | Pages |\n|---|---|\n| One | 90 |\n\n${code}\n\n${inItem}\n\n${inQuote}\n\n${inTask}\n\nThen:\n\n* ${long}`, turn: 1 });
    await fillPane(page, ".codex .code", ".codex .table-wrap");
    expect((await insets(page, ".you"))[0].right).toBe(16); // your message ends where the box ends
    const { width: room } = (await pane.locator(".codex .code").first().boundingBox())!;
    expect((await pane.locator(".codex .md > p").first().boundingBox())!.width).toBeCloseTo(Math.min(680, room), 0);
    // code in a list, a task or a quote reaches the same right edge; the text around it keeps 680 px
    for (const part of [".codex ol .code", ".codex ul .code", ".codex blockquote .code"]) expect((await insets(page, part))[0].right, part).toBe(16);
    const texts = await pane.locator(".codex li > span, .codex ul:last-child > li").evaluateAll((all) => all.map((e) => e.getBoundingClientRect().width));
    expect(texts).toHaveLength(6); // before and after the code; [x] and its text; the last item and its text
    expect(Math.max(...texts)).toBeLessThanOrEqual(680.5);
    const [check, task] = await pane.locator(".codex ul:has(.code) > li > span").evaluateAll((all) => all.map((e) => e.getBoundingClientRect().top));
    expect(Math.abs(check - task)).toBeLessThanOrEqual(1); // the task's [x] sits on its text's first line
  });
}

test("1600 px: the New bot page (like Memory and Settings) stays a 680 px column in the middle", async ({ page }) => {
  await open(page, 1600);
  await page.getByRole("button", { name: "New bot" }).click();
  const [col] = await insets(page, ".col");
  expect(Math.abs(col.left - col.right)).toBeLessThanOrEqual(1);
  expect((await page.locator(".pane.mem .col").first().boundingBox())!.width).toBeCloseTo(680, 0);
});

test("420 px: the drawer covers the whole window; closed it covers nothing", async ({ page }) => {
  await open(page, 420);
  await expect(page.locator("nav.chats")).toHaveCount(0); // closed at first
  // closed: what is at the box's centre is the box
  const hitsBox = () =>
    box(page).evaluate((el) => {
      const r = el.getBoundingClientRect();
      const e = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      return !!e && el.contains(e);
    });
  expect(await hitsBox()).toBe(true);
  await fillPane(page, ".box");
  await expect(page.locator("section.pane:not([hidden]) header .bot-chats-btn .nm")).toBeHidden(); // no name at 420
  await softFocus(page);
  await ringsFit(page);
  await page.locator("section.pane:not([hidden]) header .list-toggle").click();
  const drawer = page.locator("nav.chats.drawer");
  await expect(drawer).toBeVisible();
  expect(Math.round((await drawer.boundingBox())!.width)).toBe(420);
  for (const h of await page.locator("nav .bot-row").evaluateAll((els) => els.map((e) => e.getBoundingClientRect().height))) expect(h).toBeGreaterThanOrEqual(32);
  await page.keyboard.press("Meta+f");
  await fieldInTop(page);
  await page.getByRole("searchbox").fill("x");
  await page.locator("nav .bot-search button").click(); // × empties the field and keeps focus in it
  await expect(page.getByRole("searchbox")).toHaveValue("");
  await expect(page.getByRole("searchbox")).toBeFocused();
  // Esc closes the drawer only
  await page.keyboard.press("Escape");
  await expect(drawer).toHaveCount(0);
  expect(await hitsBox()).toBe(true);
  // ◫ closes it; picking a bot closes it
  await page.locator("section.pane:not([hidden]) header .list-toggle").click();
  await page.locator("nav .list-hide").click();
  await expect(drawer).toHaveCount(0);
  await page.locator("section.pane:not([hidden]) header .list-toggle").click();
  await page.locator("nav .bot-row").click(); // Default's row: its newest chat
  await expect(drawer).toHaveCount(0);
  await settle(page, "chat_open", true, { chat: "c-1", loaded: false, turns: [], lastTurn: 0 });
  expect(await hitsBox()).toBe(true);
});

test("1200 px: a row's mark is drawn (8 × 8) at the end of its one line: the new chat working (Tester, #61)", async ({ page }) => {
  await open(page, 1200);
  await page.locator("section.pane:not([hidden]) textarea").fill("question");
  await page.locator("section.pane:not([hidden]) textarea").press("Enter");
  await openChats(page);
  const newChat = page.locator(".chats-of > button.row").first();
  const mark = newChat.locator(".end .row-mark.working");
  await expect(mark).toHaveCount(1);
  const m = (await mark.boundingBox())!;
  expect([Math.round(m.width), Math.round(m.height)]).toEqual([8, 8]);
  const fresh = (await newChat.boundingBox())!;
  expect(fresh.height).toBeLessThanOrEqual(40); // still one line with its mark
  expect(m.x + m.width).toBeLessThanOrEqual(fresh.x + fresh.width);
  await settle(page, "chat_send", true, { text: "answer", turn: 1 });
});

test("1200 and 420 px: a row focused from the keyboard, going down then up a long list, stays between New chat and Archived (Dev 2, #63)", async ({ page }) => {
  const many = Array.from({ length: 40 }, (_, i) => ({ chat: `m-${i}`, title: `ตัวอย่างแชต ${i + 1}`, createdAt: now - 60 * (i + 1), updatedAt: now - 60 * (i + 1) }));
  for (const width of [1200, 420]) {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: many, next: null });
    await settle(page, "chat_new", true, { chat: "new-1" });
    await openChats(page);
    const nav = page.locator(".chats-of .rows");
    const pinnedTop = await nav.evaluate((n) => {
      const first = n.parentElement!.querySelector(":scope > button.row")!;
      const offset = () => first.getBoundingClientRect().top - n.parentElement!.getBoundingClientRect().top;
      const before = offset();
      n.scrollTop = n.scrollHeight;
      const result = { scroll: n.scrollTop, before, after: offset() };
      n.scrollTop = 0;
      return result;
    });
    expect(pinnedTop.scroll).toBeGreaterThan(0);
    expect(pinnedTop.after).toBe(pinnedTop.before); // New chat stays put
    await nav.locator("button.row").first().focus();
    // a focused row: its whole 32 px inside the band from the top row's bottom to the bottom bar's top.
    // WebKit scrolls a keyboard-focused row into view in its next rendering update, not inside the key press: on a busy
    // machine the press can return while the row still sits under the bar (scrollTop not moved yet). So when the row is
    // out of the band at the first read, wait for the nav's own `scroll` event (the scroll the browser owes), then read
    // again. A row that is in the band at once is read at once. The 2 s only turns "never scrolled" into a failure.
    const band = () => nav.evaluate(async (n) => {
      const read = () => {
        const a = document.activeElement as HTMLElement;
        if (!a.matches("button.row") || !n.contains(a)) return null;
        const r = a.getBoundingClientRect();
        return { top: r.top - n.getBoundingClientRect().top, bottom: n.getBoundingClientRect().bottom - r.bottom, title: a.textContent, late: false };
      };
      const first = read();
      if (!first || (first.top >= -0.5 && first.bottom >= -0.5)) return first;
      await Promise.race([new Promise((done) => n.addEventListener("scroll", done, { once: true })), new Promise((done) => setTimeout(done, 2000))]);
      const second = read();
      return second && { ...second, late: true };
    });
    let late = 0;
    const seen = new Set<string>();
    // Each saved chat now has both a row and a keyboard-reachable options button.
    const steps = await nav.locator("section button").count() - 2;
    for (const key of ["Alt+Tab", "Alt+Shift+Tab"]) {
      for (let i = 0; i < steps; i++) {
        await page.keyboard.press(key);
        const b = await band();
        if (!b) continue;
        if (b.late) late++;
        seen.add(`${key}${b.title}`);
        expect(b.top, `${width} ${key} ${b.title}`).toBeGreaterThanOrEqual(-0.5);
        expect(b.bottom, `${width} ${key} ${b.title}`).toBeGreaterThanOrEqual(-0.5);
      }
    }
    expect(seen.size).toBeGreaterThan(60); // most rows checked in both directions
    if (late) test.info().annotations.push({ type: "focus scroll landed after the key press", description: `${width} px: ${late} times` });
  }
});

// S9 overlay title bar (the Desktop Safari engine says Macintosh, and the fake sets __TAURI_INTERNALS__, so the page
// runs as the macOS app does): the traffic lights sit over the top-left 78 × 40 px; nothing clickable is there, the
// top row at the window's left edge moves the window, and ◫ lines up with the chat's header
const LIGHTS = { w: 78, h: 40 };
async function lightsFree(page: Page) {
  const hits = await page.evaluate(({ w, h }) => {
    const out: string[] = [];
    for (let x = 2; x < w; x += 4) for (let y = 2; y < h; y += 4) {
      const e = document.elementFromPoint(x, y);
      if (e?.closest("button, input, a, textarea, [role=button]")) out.push(`${x},${y} ${e.outerHTML.slice(0, 60)}`);
    }
    return out;
  }, LIGHTS);
  expect(hits).toEqual([]);
}
/** Search starts 8 px after the green button and still has room before ◫ (Engineering Lead, #321) */
async function searchClear(page: Page) {
  const search = (await page.locator("nav .bot-search").boundingBox())!;
  const hide = (await page.locator("nav .list-hide").boundingBox())!;
  expect(search.x).toBe(LIGHTS.w + 8);
  // "Search" is 42 px in the Mac's font (CI's Linux font is wider, and Linux never draws this title bar)
  expect(await page.locator("nav .bot-search input").evaluate((i) => i.clientWidth)).toBeGreaterThanOrEqual(43);
  expect(search.x + search.width).toBeLessThanOrEqual(hide.x);
}
/** What a press at (x, y) does, as Tauri's drag.js decides: true when it moves the window */
const drags = (page: Page, x: number, y: number) =>
  page.evaluate(([x, y]) => {
    for (let e = document.elementFromPoint(x, y); e; e = e.parentElement) {
      const attr = e.getAttribute("data-tauri-drag-region");
      if (attr === null && e.matches("a, button, input, select, textarea, label, summary, [tabindex]:not([tabindex='-1']), [role=button]")) return false;
      if (attr === "false") return false;
      if (attr === "deep") return true;
    }
    return false;
  }, [x, y] as const);

test("overlay title bar at 1200 px: room for the traffic lights, ◫ at the list's right on the 40 px top row, the top row moves the window (list shown and hidden)", async ({ page }) => {
  await open(page, 1200);
  expect(await page.evaluate(() => document.documentElement.dataset.titlebar)).toBe("overlay");
  await lightsFree(page);
  const nav = (await page.locator("nav.chats").boundingBox())!;
  const top = (await page.locator("nav .chats-top").boundingBox())!;
  const hide = (await page.locator("nav .list-hide").boundingBox())!;
  const header = (await page.locator("section.pane:not([hidden]) header").boundingBox())!;
  expect([top.y, top.height, header.y, header.height]).toEqual([0, 40, 0, 40]); // one 40 px row across
  expect(Math.abs(hide.y + hide.height / 2 - 20)).toBeLessThanOrEqual(0.5); // ◫ centred on it, as the lights are
  expect(hide.x + hide.width).toBeLessThanOrEqual(nav.x + nav.width);
  expect(await drags(page, 120, 2)).toBe(true); // the list's top row, above the search field (S33)
  expect(await drags(page, 120, 20)).toBe(false); // the field takes its own press
  expect(await drags(page, hide.x + hide.width / 2, hide.y + hide.height / 2)).toBe(false); // ◫ is a button
  expect(await drags(page, 700, header.y + 4)).toBe(true); // the chat's header
  expect(await drags(page, 700, header.y + header.height + 40)).toBe(false); // the chat itself
  expect(await drags(page, 120, 120)).toBe(false); // the list's rows
  await searchClear(page);
  await page.setViewportSize({ width: 700, height: 700 }); // the narrowest list, 248 px
  await lightsFree(page);
  await searchClear(page);
  await page.setViewportSize({ width: 1200, height: 700 });
  await page.keyboard.press("Meta+Backslash");
  await expect(page.locator("nav.chats")).toHaveCount(0);
  await lightsFree(page);
  const toggle = (await page.locator("section.pane:not([hidden]) header .list-toggle").boundingBox())!;
  expect(toggle.x).toBeGreaterThanOrEqual(LIGHTS.w); // its target starts after the lights
  expect(Math.abs(toggle.y + toggle.height / 2 - 20)).toBeLessThanOrEqual(0.5);
  expect(await drags(page, 900, 10)).toBe(true); // right of the bot and its Chats button
  await ringsFit(page);
});

test("overlay title bar at 420 px: the lights stay clear with the drawer closed and open; both top rows move the window; the chat behind the drawer is inert", async ({ page }) => {
  await open(page, 420);
  await lightsFree(page);
  expect(await drags(page, 300, 10)).toBe(true);
  await page.locator("section.pane:not([hidden]) header .list-toggle").click();
  await expect(page.locator("nav.chats.drawer")).toBeVisible();
  await lightsFree(page);
  await searchClear(page);
  expect(await drags(page, 120, 2)).toBe(true);
  const drawer = (await page.locator("nav.chats.drawer").boundingBox())!;
  const hide = (await page.locator("nav .list-hide").boundingBox())!;
  expect(drawer.x + drawer.width - (hide.x + hide.width)).toBeLessThan(20);
  // inert behind the drawer (Engineering Lead, S9): the box cannot take focus, and the screen reader tree skips the chat
  const behind = await page.evaluate(() => {
    const pane = document.querySelector<HTMLElement>("section.pane:not([hidden])")!, box = pane.querySelector("textarea")!;
    box.focus();
    return { inert: pane.inert, focused: document.activeElement === box };
  });
  expect(behind).toEqual({ inert: true, focused: false });
  await page.keyboard.press("Escape");
  await expect(page.locator("nav.chats")).toHaveCount(0);
  await expect(page.locator("section.pane:not([hidden]) header .list-toggle")).toBeFocused(); // inert is gone first
  expect(await page.locator("section.pane:not([hidden])").evaluate((p) => (p as HTMLElement).inert)).toBe(false);
});

test("420 px: picking the chat that is still opening (⌘F + Enter) or closing the drawer never leaves focus on the page (Tester, #60)", async ({ page }) => {
  await open(page, 420);
  const pane = page.locator("section.pane:not([hidden])");
  await openChats(page);
  await page.locator(".chats-of section button.row").first().click(); // chat_open waits: the box takes text, and sends it once the chat opens
  await page.keyboard.press("Meta+f");
  await expect(page.locator("nav input[type=search]")).toBeFocused();
  await page.keyboard.press("Enter");
  await expect(page.locator("nav.chats")).toHaveCount(0);
  await expect(pane.locator("textarea")).toBeFocused(); // the box is on (typing while the chat opens): focus is there, not on the page
  await page.locator("section.pane:not([hidden]) header .list-toggle").click();
  await page.locator("nav .list-hide").click();
  await expect(page.locator("nav.chats")).toHaveCount(0);
  await expect(page.locator("section.pane:not([hidden]) header .list-toggle")).toBeFocused();
});

test("focus is the row highlight plus a 1 px line inside, never outside the box, also on the selected row (owner, 2026-12-05)", async ({ page }) => {
  await open(page, 1200);
  await openChats(page);
  const inPanel = ".chats-of > button.row >> nth=0";
  const row = page.locator('[data-managed-chat="c-2"] button.row');
  await row.click();
  await settle(page, "chat_open", true, { chat: "c-2", loaded: false, turns: [], lastTurn: 0 });
  await openChats(page);
  await expect(row).toHaveAttribute("aria-current", "true");
  await page.mouse.move(600, 600); // not the hover fill
  // selected + focused: the --soft fill stays and the 1 px light-grey --focus line shows inside it
  await keyFocus(page, row, inPanel);
  let m = await row.evaluate(insideBox);
  expect([m.visible, m.style, m.out, m.outerShadow]).toEqual([true, "solid", 0, false]);
  const [focus, ink2, sel, soft, err] = await Promise.all(["--focus", "--ink-2", "--sel", "--soft", "--err"].map((t) => tokenColor(page, t)));
  expect(m.line).toBe(focus);
  expect(focus).toBe(ink2); // light grey, not the white --ink (owner, #90)
  const bg = (l: Locator) => l.evaluate((e) => getComputedStyle(e).backgroundColor);
  await expect.poll(() => bg(row)).toBe(soft);
  // a row that is not selected gets the same --soft fill when focused
  const other = page.locator('[data-managed-chat="c-1"] button.row');
  await keyFocus(page, other, inPanel);
  await expect.poll(() => bg(other)).toBe(soft);
  // the ⋯ menu from the keyboard: an item gets the fill and the line inside; the red Delete item keeps its red text and line
  const more = page.locator('[data-managed-chat="c-1"]').getByRole("button", { name: /^More/ });
  await keyFocus(page, more, inPanel);
  await page.keyboard.press("Shift+F10");
  const first = page.getByRole("menuitem").first();
  await expect(first).toBeFocused();
  m = await first.evaluate(insideBox);
  expect([m.visible, m.out <= 0, m.outerShadow]).toEqual([true, true, false]);
  await expect.poll(() => bg(first)).toBe(sel);
  const delItem = page.getByRole("menuitem", { name: /Delete/ });
  for (let i = 0; i < 8 && !(await delItem.evaluate((e) => e === document.activeElement)); i++) await page.keyboard.press("ArrowDown");
  await expect(delItem).toBeFocused();
  m = await delItem.evaluate(insideBox);
  expect([m.visible, m.color, m.line, m.out <= 0]).toEqual([true, err, err, true]);
  await page.keyboard.press("Escape");
  // the Delete confirm: Cancel shows the fill once a key flips data-ring on; Delete (Tab) keeps its red text and line
  await keyFocus(page, other, inPanel);
  await page.keyboard.press("Meta+Backspace");
  const confirm = page.getByRole("alertdialog", { name: /Delete/ });
  const cancel = confirm.getByRole("button", { name: "Cancel" });
  await expect(cancel).toHaveAttribute("data-ring", "off");
  await page.keyboard.press("Shift");
  await expect(cancel).toHaveAttribute("data-ring", "on");
  m = await cancel.evaluate(insideBox);
  expect([m.style, m.out <= 0, m.outerShadow]).toEqual(["solid", true, false]);
  await expect.poll(() => bg(cancel)).toBe(soft);
  await page.keyboard.press("Tab");
  const remove = confirm.getByRole("button", { name: "Delete", exact: true });
  await expect(remove).toBeFocused();
  m = await remove.evaluate(insideBox);
  expect([m.visible, m.color, m.line, m.out <= 0]).toEqual([true, err, err, true]);
  await expect.poll(() => bg(remove)).toBe(await tokenColor(page, "--soft"));
  await page.keyboard.press("Escape");
  // every button in the panel, then the list and the header, keeps its line inside its own box
  const lines = async (all: Locator, from?: string) => {
    const n = await all.count();
    expect(n).toBeGreaterThan(5);
    for (let i = 0; i < n; i++) {
      if (!(await all.nth(i).isVisible()) || (await all.nth(i).isDisabled())) continue;
      await keyFocus(page, all.nth(i), from);
      m = await all.nth(i).evaluate(insideBox);
      expect([m.style, m.out <= 0, m.outerShadow], await all.nth(i).evaluate((e) => e.outerHTML.slice(0, 80))).toEqual(["solid", true, false]);
    }
  };
  await lines(page.locator(".chats-of button"), inPanel);
  await page.keyboard.press("Escape");
  await expect(page.locator(".chats-of")).toHaveCount(0);
  await lines(page.locator("nav.chats button, section.pane:not([hidden]) header button, section.pane:not([hidden]) footer button"));
});
