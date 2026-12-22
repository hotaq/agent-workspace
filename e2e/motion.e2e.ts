import { expect, test } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";
import { measureMotion } from "./motion.ts";

for (const reducedMotion of ["no-preference", "reduce"] as const) {
  test.describe(reducedMotion, () => {
    test.use({ reducedMotion });

    test("drawer, reply actions, selected chat and search motion", { tag: "@motion" }, async ({ page }) => {
      const reduced = reducedMotion === "reduce";
      await fakeTauri(page);
      await page.addInitScript(() => {
        Object.defineProperty(navigator, "clipboard", {
          configurable: true,
          value: { writeText: async () => {} },
        });
      });
      await page.setViewportSize({ width: 1200, height: 700 });
      await page.goto("/");
      const now = Math.floor(Date.now() / 1000);
      await settle(page, "chat_list", true, {
        chats: [
          { chat: "sample", title: "An example chat with a title long enough to fade out at the edge", createdAt: now, updatedAt: now },
          { chat: "short", title: "Short", createdAt: now, updatedAt: now - 1 },
        ],
        next: null,
      });
      await settle(page, "chat_new", true, { chat: "new" });
      const box = page.locator("section.pane:not([hidden]) textarea");
      await expect(box).toBeEnabled();

      await test.step("Search field and buttons swap", async () => {
        const search = page.getByRole("searchbox");
        await measureMotion(page, [{ selector: ".chats-bottom .search", token: "--t-fast" }],
          () => page.keyboard.press("Meta+f"), reduced);
        await expect(search).toBeFocused();
        await measureMotion(page, [
          { selector: ".chats-bottom .new-row", token: "--t-fast" },
          { selector: ".chats-bottom .find", token: "--t-fast" },
        ], () => search.press("Escape"), reduced);
        await expect(box).toBeFocused();
      });

      await test.step("Selected row fades and long names still truncate", async () => {
        const rows = page.locator("nav.chats section button.row");
        const selected = 'nav.chats section .row[aria-current="true"]';
        // Click rather than press("Enter"): Playwright's press() focuses the row first, which starts the
        // :focus-visible --sel fade before aria-current="true" is set and drops transitionstart on a slower frame.
        await measureMotion(page, [{ selector: selected, token: "--t-fast", property: "background-color" }],
          () => rows.first().click(), reduced);
        await settle(page, "chat_open", true, {
          chat: "sample", loaded: false,
          turns: [{ status: "completed", items: [{ kind: "user", text: "Hello" }, { kind: "answer", text: "An example answer." }] }],
          lastTurn: 0,
        });
        await expect(page.locator(selected)).toHaveText(/An example chat/);
        await expect(page.locator(selected)).toHaveCSS("background-color", "rgb(46, 46, 48)");
        await expect.poll(() => rows.locator(".title").evaluateAll((titles) =>
          titles.map((title) => getComputedStyle(title).getPropertyValue("--fade").trim()),
        )).toEqual(["24px", "0px"]);
      });

      await test.step("Reply menu and Copied tip", async () => {
        await measureMotion(page, [{ selector: ".menu", token: "--t-menu" }],
          () => page.locator(".reply-more").click(), reduced);
        await expect(page.getByRole("menu")).toBeVisible();
        await measureMotion(page, [{ selector: ".reply-more .tip", token: "--t-fast" }],
          () => page.getByRole("menuitem").first().click(), reduced);
        await expect(page.locator(".reply-more .tip")).toHaveText("Copied");
      });

      await test.step("420 px drawer and scrim fade together", async () => {
        await page.setViewportSize({ width: 420, height: 700 });
        await expect(page.locator("nav.chats")).toHaveCount(0);
        await measureMotion(page, [
          { selector: ".chats.drawer", token: "--t-move" },
          { selector: ".scrim", token: "--t-move" },
        ], () => page.locator("section.pane:not([hidden]) .list-toggle").click(), reduced);
        await expect(page.locator(".chats.drawer")).toBeVisible();
        await expect(page.locator(".scrim")).toBeVisible();
      });
    });
  });
}
