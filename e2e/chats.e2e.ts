// S8 layout A in a real engine (docs/stories/S8-saved-chats.md, criterion "e2e (WebKit) layout checks"): the list at
// 1200 px and the drawer at 420 px. Rows are at least 32 px high (compact sizes: 32 px targets on a Mac with a mouse, Engineering Lead, S9), the chat column stays at most 680 px, and a closed
// drawer never covers the text box.
import { expect, type Page, test } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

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

/** The header's icon buttons keep room for the whole focus ring (width + offset = 2 × --ring) inside the window (Tester, #56) */
async function ringsFit(page: Page) {
  const fits = await page.locator("section.pane:not([hidden]) header .icon").evaluateAll((els) => {
    const ring = 2 * parseFloat(getComputedStyle(document.documentElement).getPropertyValue("--ring"));
    return els.map((e) => {
      const r = e.getBoundingClientRect();
      return r.left >= ring && r.top >= ring && r.right <= innerWidth - ring;
    });
  });
  expect(fits.length).toBeGreaterThan(0);
  expect(fits.every(Boolean)).toBe(true);
}

async function columnAtMost680(page: Page) {
  const w = await box(page).evaluate((el) => el.getBoundingClientRect().width);
  expect(w).toBeLessThanOrEqual(680.5);
  expect(w).toBeGreaterThan(200);
}

test("1200 px: the list beside the chat; rows ≥ 32 px; the column stays ≤ 680 px; ⌘\\ hides the list", async ({ page }) => {
  await open(page, 1200);
  const nav = page.locator("nav.chats");
  await expect(nav).toBeVisible();
  const navBox = (await nav.boundingBox())!;
  expect(Math.round(navBox.width)).toBe(248);
  const rows = page.locator("nav button.row");
  await expect(rows).toHaveCount(4); // the new chat + 3
  for (const h of await rows.evaluateAll((els) => els.map((e) => e.getBoundingClientRect().height))) expect(h).toBeGreaterThanOrEqual(32);
  expect((await page.locator("nav .new-chat").boundingBox())!.height).toBeGreaterThanOrEqual(32);
  // new chat: a round button at the top right of the list, 32 px wide too, with its whole focus ring inside the list (owner, #56)
  const nb = (await page.locator("nav .new-chat").boundingBox())!;
  expect(nb.width).toBeGreaterThanOrEqual(32);
  expect(nb.x + nb.width + 4).toBeLessThanOrEqual(navBox.x + navBox.width);
  expect(nb.y - 4).toBeGreaterThanOrEqual(navBox.y);
  await expect(page.locator("nav .new-chat")).toHaveAttribute("aria-label", "แชตใหม่");
  // the hide button sits at the left of the top row, + at the right (owner, #56)
  const hb = (await page.locator("nav .list-hide").boundingBox())!;
  expect(hb.x - navBox.x).toBeLessThan(20);
  expect(nb.x - (hb.x + hb.width)).toBeGreaterThanOrEqual(12);
  // at least 12 px of air between the + circle (32 px in its target) and the first row below it (owner, #56)
  const firstRow = (await rows.first().boundingBox())!;
  expect(firstRow.y - (nb.y + nb.height / 2 + 13)).toBeGreaterThanOrEqual(12);
  // the list never sits over the chat
  const b = (await box(page).boundingBox())!;
  expect(b.x).toBeGreaterThanOrEqual(navBox.x + navBox.width);
  await columnAtMost680(page);
  // a long title is cut on one line
  const title = rows.nth(1).locator(".title");
  expect(await title.evaluate((e) => e.scrollWidth > e.clientWidth && getComputedStyle(e).textOverflow === "ellipsis")).toBe(true);
  // open a saved chat: the open row has the surface background
  await rows.nth(2).click();
  await settle(page, "chat_open", true, { chat: "c-2", loaded: false, turns: [{ status: "completed", items: [{ kind: "user", text: "q" }, { kind: "answer", text: "a" }] }], lastTurn: 0 });
  const current = page.locator('nav button.row[aria-current="true"]');
  await expect(current).toHaveCount(1);
  expect(await current.evaluate((e) => getComputedStyle(e).backgroundColor)).not.toBe("rgba(0, 0, 0, 0)");
  await columnAtMost680(page);
  await page.keyboard.press("Meta+Backslash");
  await expect(nav).toHaveCount(0);
  await expect(page.locator("section.pane:not([hidden]) header .chat-name")).toHaveText("อธิบาย Rust ownership");
  // hidden list: at least 12 px between the targets of ◫ and + in the header (owner, #56)
  const [tb, pb] = [(await page.locator("section.pane:not([hidden]) header .list-toggle").boundingBox())!, (await page.locator("section.pane:not([hidden]) header .new-chat").boundingBox())!];
  expect(pb.x - (tb.x + tb.width)).toBeGreaterThanOrEqual(12);
  await columnAtMost680(page);
  await ringsFit(page);
});

test("420 px: the drawer opens over the chat with a scrim, 100% − 56 px; closed it covers nothing", async ({ page }) => {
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
  await columnAtMost680(page);
  await expect(page.locator("section.pane:not([hidden]) header .chat-name")).toHaveCount(0); // no name at 420
  await ringsFit(page);
  await page.locator("section.pane:not([hidden]) header .list-toggle").click();
  const drawer = page.locator("nav.chats.drawer");
  await expect(drawer).toBeVisible();
  expect(Math.round((await drawer.boundingBox())!.width)).toBe(420 - 56);
  await expect(page.locator(".scrim")).toBeVisible();
  for (const h of await page.locator("nav button.row").evaluateAll((els) => els.map((e) => e.getBoundingClientRect().height))) expect(h).toBeGreaterThanOrEqual(32);
  // Esc closes the drawer only
  await page.keyboard.press("Escape");
  await expect(drawer).toHaveCount(0);
  expect(await hitsBox()).toBe(true);
  // a tap on the scrim closes it; picking a chat closes it
  await page.locator("section.pane:not([hidden]) header .list-toggle").click();
  await page.locator(".scrim").click({ position: { x: 400, y: 300 } });
  await expect(drawer).toHaveCount(0);
  await page.locator("section.pane:not([hidden]) header .list-toggle").click();
  await page.locator("nav button.row").nth(1).click();
  await expect(drawer).toHaveCount(0);
  await settle(page, "chat_open", true, { chat: "c-1", loaded: false, turns: [], lastTurn: 0 });
  expect(await hitsBox()).toBe(true);
});
