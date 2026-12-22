// S33 PR 7: sidebar folders in a real engine: a real mouse drag, the menus and questions inside the list at 420, 700 and
// 1200 px, a long list that scrolls under a drag, and at 248 px a search row that cuts the bot's name before the chat's title.
import { expect, type Locator, type Page, test } from "@playwright/test";
import { argsOf, fakeTauri, settle } from "./fake-tauri.ts";

const now = Math.floor(Date.now() / 1000);
const WORK = "00000000000000a1";
const STUDY = "00000000000000a2";
const chat = (bot: string, chatId: string, title: string, ago: number) => ({ chat: chatId, title, createdAt: now - ago, updatedAt: now - ago, bot });
const bot = (id: string, name: string, role: string, color: number, latest?: object, unread = 0) => ({ id, name, role, color, chats: latest ? 1 : 0, unread, ...(latest && { latest }) });
const BOTS = [
  { id: "default", name: "Default", role: "General", color: 8, chats: 1, unread: 0 },
  bot("rev", "Code Reviewer", "Code", 2, chat("rev", "r-1", "Review the upload diff", 120), 2),
  bot("the", "Thesis helper", "Research", 6, chat("the", "t-1", "Chapter 2 cites two papers that disagree", 3600)),
  bot("fla", "Flashcards", "Study", 1, chat("fla", "f-1", "12 cards are due today in Biology", 7200)),
  bot("tri", "Trip planner", "Planning", 4),
];
const FOLDERS = [{ id: WORK, name: "Work", bots: ["rev"] }, { id: STUDY, name: "Study", bots: ["the", "fla"] }];
const listing = (over: object = {}) => ({ bots: BOTS, pins: [], folders: FOLDERS, hidden: 0, broken: [], partial: false, ...over });

async function open(page: Page, width: number, first = chat("default", "c-1", "Morning notes", 60), over: object = {}) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [first], next: null });
  await settle(page, "chat_new", true, { chat: "new-1" });
  await settle(page, "bot_list", true, listing(over));
  if (width <= 560) await page.locator("section.pane:not([hidden]) header .list-toggle").click();
}
const nav = (page: Page) => page.locator("nav.chats");
const group = (page: Page, id: string) => nav(page).locator(`[data-folder="${id}"]`);
const inside = async (at: Locator) => {
  const box = (await at.boundingBox())!;
  return { left: box.x, right: box.x + box.width };
};
async function fits(page: Page, el: Locator, what: string) {
  const [e, n] = [await inside(el), await inside(nav(page))];
  expect(e.left, what).toBeGreaterThanOrEqual(n.left - 0.5);
  expect(e.right, what).toBeLessThanOrEqual(n.right + 0.5);
}

for (const width of [420, 700, 1200]) {
  test(`${width} px: folder menu, rename, delete question and the row's Move to folder stay inside the list`, async ({ page }) => {
    await open(page, width);
    await expect(group(page, STUDY).locator("[data-bot]")).toHaveCount(2);
    await group(page, WORK).locator(".bot-fold-btn").click();
    await expect(group(page, WORK).locator("[data-bot]")).toHaveCount(0);
    expect(await argsOf(page, "bot_folder")).toEqual({ edit: { do: "fold", folder: WORK, closed: true } });
    await settle(page, "bot_folder", true, [{ ...FOLDERS[0], closed: true }, FOLDERS[1]]);

    await group(page, STUDY).locator(".bot-fold").hover();
    await group(page, STUDY).locator(".bot-fold .bot-more").click();
    await fits(page, nav(page).locator(".bot-menu"), "folder menu");
    await page.getByRole("menuitem", { name: "Rename" }).click();
    const field = nav(page).getByRole("textbox", { name: "Folder name" });
    await expect(field).toBeFocused();
    await fits(page, field, "name field");
    await page.keyboard.press("Escape");
    await expect(group(page, STUDY).locator(".bot-fold-btn")).toBeFocused();

    await group(page, STUDY).locator(".bot-fold-btn").press("Shift+F10");
    await page.getByRole("menuitem", { name: "Delete folder" }).click();
    const ask = page.getByRole("alertdialog", { name: "Delete the folder Study?" });
    await expect(ask).toContainText("Thesis helper and Flashcards move to Unassigned. No bot or chat is deleted.");
    await expect(ask.getByRole("button", { name: "Cancel" })).toBeFocused();
    await fits(page, ask, "delete question");
    await page.keyboard.press("Escape");

    // each Esc above closed its own control only: at 420 px the drawer is still open (CI, PR 321)
    await nav(page).locator('[data-bot="the"]').press("Shift+F10");
    await page.keyboard.press("Escape");
    await expect(nav(page).locator(".bot-menu")).toHaveCount(0);
    await expect(nav(page).locator('[data-bot="the"]')).toBeFocused();
    await nav(page).locator('[data-bot="the"]').press("Shift+F10");
    await page.getByRole("menuitem", { name: "Move to folder" }).click();
    await fits(page, nav(page).locator(".bot-menu"), "move menu");
    // the tick’s slot is bare: it once took the streaming caret’s white box, which hid the ✓ and +
    await expect(page.getByRole("menuitemradio", { name: "Work" }).locator("span").first()).toHaveCSS("background-color", "rgba(0, 0, 0, 0)");
    await page.getByRole("menuitemradio", { name: "Work" }).click();
    // the closed folder it goes into is opened first, and that is written too
    expect(await argsOf(page, "bot_folder")).toEqual({ edit: { do: "fold", folder: WORK, closed: false } });
    await settle(page, "bot_folder", true, FOLDERS);
    expect(await argsOf(page, "bot_folder")).toEqual({ edit: { do: "move", bot: "the", folder: WORK } });
    await settle(page, "bot_folder", true, [{ id: WORK, name: "Work", bots: ["rev", "the"] }, { id: STUDY, name: "Study", bots: ["fla"] }]);
    // the folder it went into opens, and focus goes with the row
    await expect(group(page, WORK).locator('[data-bot="the"]')).toBeFocused();
  });
}

for (const width of [420, 700, 1200]) {
  test(`${width} px: the dragged name stays under the pointer, clear of “Move to …”`, async ({ page }) => {
    await open(page, width);
    const from = (await nav(page).locator('[data-bot="rev"]').boundingBox())!;
    const to = (await group(page, STUDY).locator(".bot-fold-btn").boundingBox())!;
    await page.mouse.move(from.x + 40, from.y + 20);
    await page.mouse.down();
    await page.mouse.move(to.x + to.width - 60, to.y + 2, { steps: 8 }); // the header's top edge: the nearest the two get
    const label = (await group(page, STUDY).locator(".bot-fold-btn .to").boundingBox())!;
    const ghost = (await nav(page).locator(".bot-ghost").boundingBox())!;
    expect(ghost.y).toBeGreaterThanOrEqual(label.y + label.height);
    await page.keyboard.press("Escape");
    await page.mouse.up();
  });
}

test("a real mouse drag onto a folder moves the bot; a refused write leaves it and says so", async ({ page }) => {
  await open(page, 1200);
  const from = (await nav(page).locator('[data-bot="rev"]').boundingBox())!;
  const to = (await group(page, STUDY).locator(".bot-fold-btn").boundingBox())!;
  await page.mouse.move(from.x + 40, from.y + 20);
  await page.mouse.down();
  await page.mouse.move(to.x + 60, to.y + 16, { steps: 8 });
  await expect(group(page, STUDY)).toHaveAttribute("data-drop", "true");
  await expect(nav(page).locator(".bot-ghost")).toHaveText("Code Reviewer");
  expect(await page.evaluate(() => getSelection()?.toString())).toBe("");
  await page.mouse.up();
  expect(await argsOf(page, "bot_folder")).toEqual({ edit: { do: "move", bot: "rev", folder: STUDY } });
  await settle(page, "bot_folder", false, { kind: "bot_unsafe", message: "no", path: "layout.json" });
  await expect(group(page, WORK).locator('[data-bot="rev"]')).toHaveCount(1);
  await expect(nav(page).locator(".bot-fail")).toHaveText("Couldn’t move Code Reviewer. It stays where it was.");
  await settle(page, "bot_list", true, listing({ folders: [], broken: ["layout.json"] }));
  await expect(nav(page).locator(".bot-unsafe")).toContainText("Pins and folders are off until layout.json is fixed.");
  await expect(nav(page).locator(".bot-new, [data-folder], .bot-more")).toHaveCount(0);
});

test("420 px: Esc during a drag ends the drag only; the drawer stays and nothing moves", async ({ page }) => {
  await open(page, 420);
  const from = (await nav(page).locator('[data-bot="rev"]').boundingBox())!;
  const to = (await group(page, STUDY).locator(".bot-fold-btn").boundingBox())!;
  await page.mouse.move(from.x + 40, from.y + 20);
  await page.mouse.down();
  await page.mouse.move(to.x + 60, to.y + 16, { steps: 8 });
  await expect(nav(page).locator(".bot-ghost")).toBeVisible();
  await page.keyboard.press("Escape");
  await expect(nav(page).locator(".bot-ghost")).toHaveCount(0);
  await page.mouse.up();
  await expect(group(page, WORK).locator('[data-bot="rev"]')).toHaveCount(1);
  expect(await page.evaluate(() => (window as unknown as { __fake: { pending: { cmd: string }[] } }).__fake.pending.some((p) => p.cmd === "bot_folder"))).toBe(false);
});

test("a long list scrolls by itself while a bot is dragged to its edge, and stops at the end, on Esc and on drop", async ({ page }) => {
  const many = Array.from({ length: 20 }, (_, i) => bot(`b${i}`, `Bot ${i}`, "General", i % 8, chat(`b${i}`, `c${i}`, "Notes", 100 + i)));
  await open(page, 1200, undefined, { bots: [BOTS[0], ...many], folders: [{ id: WORK, name: "Work", bots: [] }] });
  const list = nav(page);
  const top = () => list.evaluate((n) => n.scrollTop);
  const end = () => list.evaluate((n) => n.scrollHeight - n.clientHeight);
  await list.evaluate((n) => n.scrollTo(0, n.scrollHeight));
  expect(await top()).toBeGreaterThan(200); // the folder's row is out of reach
  const box = (await list.boundingBox())!;
  const grab = async () => {
    const from = (await list.locator('[data-bot="b19"]').boundingBox())!;
    await page.mouse.move(from.x + 40, from.y + 20);
    await page.mouse.down();
  };

  await grab();
  await page.mouse.move(box.x + 60, box.y + 60, { steps: 8 }); // under the list's top row
  await expect.poll(top).toBe(0);
  const work = (await group(page, WORK).locator(".bot-fold-btn").boundingBox())!;
  await page.mouse.move(box.x + 60, work.y + work.height / 2);
  await expect(group(page, WORK)).toHaveAttribute("data-drop", "true");
  await page.mouse.move(box.x + 60, box.y + box.height - 8); // the bottom edge: down again, to the end
  await expect.poll(async () => (await end()) - (await top())).toBeLessThan(1);
  await page.mouse.move(box.x + 60, box.y + 60);
  await expect.poll(top).toBe(0);
  await page.mouse.move(box.x + 60, work.y + work.height / 2);
  await page.mouse.up();
  expect(await argsOf(page, "bot_folder")).toEqual({ edit: { do: "move", bot: "b19", folder: WORK } });
  await settle(page, "bot_folder", false, { kind: "bot_unsafe", message: "no" });

  await list.evaluate((n) => n.scrollTo(0, n.scrollHeight));
  await grab();
  await page.mouse.move(box.x + 60, box.y + 60, { steps: 8 });
  await expect.poll(async () => (await end()) - (await top())).toBeGreaterThan(40);
  await page.keyboard.press("Escape");
  const at = await top();
  await page.waitForTimeout(150);
  expect(await top()).toBe(at);
  expect(at).toBeGreaterThan(0);
  await page.mouse.up();
});

test("248 px: a search row cuts the bot's name before the chat's title", async ({ page }) => {
  await open(page, 700, chat("the", "c-1", "Translate the whole email into English please", 60));
  await page.getByRole("searchbox").fill("email");
  const row = nav(page).locator(".row", { hasText: "Translate" });
  await expect(row.locator(".bot-of")).toBeVisible();
  const title = await row.locator(".title").evaluate((e) => e.getBoundingClientRect().width);
  const owner = await row.locator(".bot-of").evaluate((e) => e.getBoundingClientRect().width);
  expect(title).toBeGreaterThan(owner);
  expect(owner).toBeLessThanOrEqual(112);
});

// TEMPORARY probe (never merged): what moves the list in CI's WebKit after the drag's auto-scroll.
for (const n of [1, 2, 3, 4]) {
  test(`PROBE ${n}: drag to the top edge, many times`, async ({ page }) => {
    test.setTimeout(200_000);
    const many = Array.from({ length: 20 }, (_, i) => bot(`b${i}`, `Bot ${i}`, "General", i % 8, chat(`b${i}`, `c${i}`, "Notes", 100 + i)));
    await open(page, 1200, undefined, { bots: [BOTS[0], ...many], folders: [{ id: WORK, name: "Work", bots: [] }] });
    const list = nav(page);
    await list.evaluate((el) => {
      const w = window as unknown as { __log: string[] };
      w.__log = [];
      const d = Object.getOwnPropertyDescriptor(Element.prototype, "scrollTop")!;
      const top = () => d.get!.call(el) as number;
      const log = (s: string) => w.__log.push(`${Math.round(performance.now())} ${s}`);
      Object.defineProperty(el, "scrollTop", { configurable: true, get: top, set(v: number) { const a = top(); d.set!.call(el, v); log(`write ${a}->${v} reads ${top()} h${el.scrollHeight}/${el.clientHeight}`); } });
      el.addEventListener("scroll", () => log(`scroll event ${top()}`));
      let last = -1;
      const tick = () => { if (top() !== last) log(`frame sees ${(last = top())}`); requestAnimationFrame(tick); };
      tick();
    });
    const box = (await list.boundingBox())!;
    let bad = 0;
    for (let i = 0; i < 15; i++) {
      await list.evaluate((el) => el.scrollTo(0, el.scrollHeight));
      await page.waitForTimeout(100);
      const from = (await list.locator('[data-bot="b19"]').boundingBox())!;
      await page.mouse.move(from.x + 40, from.y + 20);
      await page.mouse.down();
      await list.evaluate(() => { (window as unknown as { __log: string[] }).__log.length = 0; });
      await page.mouse.move(box.x + 60, box.y + 60, { steps: 8 });
      await page.waitForTimeout(1500);
      const at = await list.evaluate((el) => el.scrollTop);
      if (at !== 0 && ++bad <= 3) console.log(`PROBE ${n}.${i} stuck at ${at}\n` + (await page.evaluate(() => (window as unknown as { __log: string[] }).__log.slice(-30).join("\n"))));
      await page.keyboard.press("Escape");
      await page.mouse.up();
      await page.waitForTimeout(50);
    }
    console.log(`PROBE ${n}: stuck ${bad}/15`);
    expect(bad).toBe(0);
  });
}
