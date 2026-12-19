// S27 PR 2 in the real built page (WebKit) with a fake Tauri: the Settings button opens the page, the list shows names and
// status, the add form and the edit form fit the window at 1200 and 420 px wide, Esc closes the form and then the page, and the
// focus goes back to the button. Sample data only. SHOTS_DIR keeps a screenshot of each state.
import { expect, test, type Page } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.SHOTS_DIR;
const LIST = [
  { name: "demo-notes", status: "running" },
  { name: "demo-calendar", status: "on" },
  { name: "demo-files", status: "failed", why: "start" },
  { name: "demo-weather", status: "off" },
];

async function open(page: Page, width: number) {
  await fakeTauri(page);
  await page.addInitScript(() => { (globalThis as unknown as { isTauri: boolean }).isTauri = true; }); // the Mac app: Settings is on offer
  await page.setViewportSize({ width, height: 800 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_folders", true, { chats: [], partial: false });
  await settle(page, "chat_new", true, { chat: "new-1" });
  if (width === 420) await page.locator("button.list-toggle:visible").click();
  const button = page.getByRole("button", { name: "Settings", exact: true });
  await button.click();
  await settle(page, "mcp_servers_list", true, LIST);
  await expect(page.locator("section.settings")).toBeVisible();
  return button;
}
const shot = async (page: Page, name: string, width: number) => {
  if (SHOTS) await page.screenshot({ path: `${SHOTS}/settings-${name}-${width}.png` });
};
const fits = (page: Page) => page.evaluate(() => {
  const main = document.querySelector("section.settings main")!;
  return main.scrollWidth <= main.clientWidth;
});

for (const width of [1200, 420]) {
  test(`${width}: the list, the add form and the edit form fit; Esc closes the form, then the page`, async ({ page }) => {
    const button = await open(page, width);
    await expect(page.locator(".srv .nm")).toHaveText(["demo-notes", "demo-calendar", "demo-files", "demo-weather"]);
    await expect(page.locator(".srv .st[data-status]")).toHaveText(["Running", "On", "Failed", "Off"]);
    if (width > 560) await expect(button).toHaveAttribute("aria-current", "page"); // narrow: the page covers the list
    expect(await fits(page)).toBe(true);
    await shot(page, "list", width);

    await page.getByRole("button", { name: "Add a server" }).click();
    await expect(page.locator(".srv-form input").first()).toBeFocused();
    await expect(page.getByText("Web address")).toHaveCount(0);
    await page.getByRole("button", { name: "Add a variable" }).click();
    expect(await fits(page)).toBe(true);
    await shot(page, "add", width);
    await page.keyboard.press("Escape");
    await expect(page.locator(".srv-form")).toHaveCount(0);
    await expect(page.getByRole("button", { name: "Add a server" })).toBeFocused();

    await page.getByRole("button", { name: "Edit demo-notes" }).click();
    await settle(page, "mcp_server_edit_info", true, [{ name: "DEMO_API_KEY", set: true }]);
    await expect(page.locator(".set .v")).toHaveText(["set", "set"]);
    expect(await fits(page)).toBe(true);
    await shot(page, "edit", width);
    await page.keyboard.press("Escape");
    await expect(page.getByRole("button", { name: "Edit demo-notes" })).toBeFocused();

    await page.keyboard.press("Escape");
    await expect(page.locator("section.settings")).toHaveCount(0);
    await expect(button).toBeFocused();
  });
}

// UX/UI (#274): with four icons "New chat" showed as "New ch". It is now the pen only, still a named button with its tooltip.
test("1200: with Settings the bottom bar has four 32 px icons and New chat is a pen with its name, never clipped words", async ({ page }) => {
  await fakeTauri(page);
  await page.addInitScript(() => { (globalThis as unknown as { isTauri: boolean }).isTauri = true; });
  await page.setViewportSize({ width: 1200, height: 800 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_folders", true, { chats: [], partial: false });
  await settle(page, "chat_new", true, { chat: "new-1" });
  const bar = page.locator("nav .chats-bottom");
  const fresh = bar.getByRole("button", { name: "New chat" });
  await expect(fresh).toHaveCount(1);
  await expect(fresh).toHaveAttribute("title", /New chat/);
  const box = (await fresh.boundingBox())!;
  expect(box.height).toBeGreaterThanOrEqual(32);
  expect(box.width).toBeGreaterThanOrEqual(32);
  // the words are not drawn: nothing of the title is wider than a pixel, so nothing is cut
  expect(await page.locator("nav .new-row .title").evaluate((e) => e.getBoundingClientRect().width)).toBeLessThanOrEqual(1);
  // UX/UI round 2: the pen is in the middle of its row
  const pen = (await page.locator("nav .new-row .pen").boundingBox())!;
  expect(Math.abs(pen.x + pen.width / 2 - (box.x + box.width / 2))).toBeLessThanOrEqual(1.5);
  const icons = bar.locator("button.icon");
  await expect(icons).toHaveCount(4);
  for (const b of await icons.all()) {
    const r = (await b.boundingBox())!;
    expect([Math.round(r.width), Math.round(r.height)]).toEqual([32, 32]);
  }
  const edge = (await bar.boundingBox())!;
  const last = (await icons.last().boundingBox())!;
  expect(last.x + last.width).toBeLessThanOrEqual(edge.x + edge.width);
  if (SHOTS) await bar.screenshot({ path: `${SHOTS}/settings-bar-1200.png` });
});
