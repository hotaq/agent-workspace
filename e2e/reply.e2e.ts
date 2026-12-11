// S9 reply actions in a real engine: the one ⋯ under a reply (owner: ⋯ only) and the copy icon on a code block. Sizes,
// when they show, the menu by keyboard and mouse, the copy feedback on ⋯, and that a code copy keeps the box's focus.
import { expect, type Page, test } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

const ANSWER = "**Hello** world\n\n```js\nlet a = 1\n```";

async function open(page: Page, width: number) {
  await fakeTauri(page);
  await page.addInitScript(() => {
    const copied: string[] = [];
    Object.assign(window, { __copied: copied });
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async (t: string) => void copied.push(t) } });
  });
  await page.setViewportSize({ width, height: 700 });
  turn = 0;
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "c1" });
  await expect(page.locator("textarea")).toBeEnabled();
}
let turn = 0;
async function reply(page: Page, question: string, answer: string) {
  await page.locator("textarea").fill(question);
  await page.locator("textarea").press("Enter");
  await settle(page, "chat_send", true, { text: answer, turn: ++turn });
  // this turn's own ⋯, not the one of the turn before: `.last()` alone was already true before the new reply was drawn,
  // and a count taken then saw one ⋯ instead of two (the flaky `reply.e2e.ts:33`, CI run 48647587006)
  await expect(page.locator(".reply .acts")).toHaveCount(turn);
  await expect(page.locator(".reply .acts").last()).toBeVisible();
}
const opacity = (page: Page, sel: string) => page.locator(sel).evaluate((e) => getComputedStyle(e).opacity);
const copied = (page: Page) => page.evaluate(() => (window as unknown as { __copied: string[] }).__copied);

for (const width of [1200, 420]) {
  test(`${width} px: 28 px ⋯ only, shown on the latest reply and on hover; the menu by keyboard and mouse; ✓ Copied on ⋯`, async ({ page }) => {
    await open(page, width);
    await reply(page, "one", ANSWER);
    await reply(page, "two", "second");
    const [first, last] = [page.locator(".reply").nth(0), page.locator(".reply").nth(1)];
    expect(await page.locator(".acts button").count()).toBe(2); // one ⋯ per reply, no copy icon
    for (const b of [...(await page.locator(".acts .ib").all()), page.locator(".code-copy")]) {
      const r = (await b.boundingBox())!;
      expect([Math.round(r.width), Math.round(r.height)]).toEqual([28, 28]);
    }
    await expect.poll(() => opacity(page, ".reply.latest .acts")).toBe("1");
    await expect.poll(() => opacity(page, ".reply:not(.latest) .acts")).toBe("0");
    await first.locator(".codex").hover();
    await expect.poll(() => opacity(page, ".reply:not(.latest) .acts")).toBe("1");

    // Copy text: the text as shown; ✓ and the tip on ⋯, focus back on ⋯
    const items = page.locator(".menu [role=menuitem]");
    await first.locator(".reply-more").click();
    await items.nth(0).click();
    expect(await copied(page)).toEqual(["Hello world\n\nlet a = 1"]);
    await expect(first.locator(".reply-more .tip")).toHaveText("Copied");
    // the tip sits beside ⋯, inside the window, and never over a question (Tester, #63: at 420 it covered the next one)
    const place = await first.locator(".reply-more").evaluate((b) => {
      const t = b.querySelector(".tip")!.getBoundingClientRect(), r = b.getBoundingClientRect();
      const over = [...document.querySelectorAll("p.you")].some((y) => { const q = y.getBoundingClientRect(); return t.left < q.right && t.right > q.left && t.top < q.bottom && t.bottom > q.top; });
      return { beside: t.left >= r.right && t.top >= r.top - 0.5 && t.bottom <= r.bottom + 0.5, inside: t.right <= innerWidth, over };
    });
    expect(place).toEqual({ beside: true, inside: true, over: false });
    await expect(first.locator(".reply-more")).toBeFocused();

    // ⋯ by mouse: focus on the first item; ↓ wraps; Esc closes it to ⋯
    await first.locator(".reply-more").click();
    await expect(items.nth(0)).toBeFocused();
    await page.keyboard.press("ArrowDown");
    await expect(items.nth(1)).toBeFocused();
    await page.keyboard.press("Tab");
    await expect(items.nth(0)).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(page.locator(".menu")).toHaveCount(0);
    await expect(first.locator(".reply-more")).toBeFocused();

    // a click on empty space closes it and focus comes back to ⋯ (Tester, #61: it fell to the page); Copy as Markdown
    // copies the answer as written
    await first.locator(".reply-more").click();
    await page.locator("main").click({ position: { x: 5, y: 5 } });
    await expect(page.locator(".menu")).toHaveCount(0);
    await expect(first.locator(".reply-more")).toBeFocused();
    // a click into the text box closes it and leaves focus in the box
    await first.locator(".reply-more").click();
    await page.locator("textarea").click();
    await expect(page.locator(".menu")).toHaveCount(0);
    await expect(page.locator("textarea")).toBeFocused();
    await last.locator(".reply-more").click();
    const menu = (await page.locator(".menu").boundingBox())!;
    const main = (await page.locator("main").boundingBox())!;
    expect(menu.y + menu.height).toBeLessThanOrEqual(main.y + main.height); // the last reply's menu opens upward, inside the chat
    expect(menu.y).toBeGreaterThanOrEqual(main.y);
    await items.nth(1).click();
    expect((await copied(page)).at(-1)).toBe("second");
    await expect(last.locator(".reply-more")).toBeFocused();

    // the code block's icon copies the code; a mouse press on it leaves focus in the box
    await page.locator("textarea").focus();
    await page.locator(".code-copy").click();
    await expect(page.locator("textarea")).toBeFocused();
    expect((await copied(page)).at(-1)).toBe("let a = 1");
    await expect(page.locator(".code-copy")).toHaveAttribute("aria-label", "Copy code");
  });
}

// S9 system B rhythm (Dev 2, #63): 40 px from a reply with ⋯ to the next question (4 + 28 + 8), 24 px after a reply
// without icons (a failed turn), never the 8 px a reply without icons got from the icons' own spacing
test("1200 px: 40 px after a reply with ⋯, 24 px after a failed turn", async ({ page }) => {
  await open(page, 1200);
  await reply(page, "one", "first");
  await page.locator("textarea").fill("two");
  await page.locator("textarea").press("Enter");
  await settle(page, "chat_send", false, "turn_failed");
  await expect(page.locator(".err")).toBeVisible();
  await page.locator("textarea").fill("three");
  await page.locator("textarea").press("Enter");
  await expect(page.locator("p.you")).toHaveCount(3);
  const gaps = await page.locator(".reply").evaluateAll((rs) =>
    rs.slice(0, 2).map((r) => {
      let next = r.nextElementSibling;
      while (next && !next.matches("p.you")) next = next.nextElementSibling;
      return Math.round(next!.getBoundingClientRect().top - r.querySelector(".codex")!.getBoundingClientRect().bottom);
    }),
  );
  expect(gaps).toEqual([40, 24]);
});
