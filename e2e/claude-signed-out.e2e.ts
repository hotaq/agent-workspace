// A Claude chat whose sign-in was revoked: the send comes back as `claude_signed_out`, the message is back in the box,
// the sign-in card shows with one short line, nothing overflows sideways at 1200 and 420 px wide.
// `SIGNED_OUT_SHOTS=<folder>` also saves the screens (for review; not part of the check).
import { expect, test, type Locator } from "@playwright/test";
import { argsOf, fakeTauri, settle, openChats } from "./fake-tauri.ts";

const at = Math.floor(Date.now() / 1000);
const turns = [{ status: "completed", items: [{ kind: "user", text: "Question 1" }, { kind: "answer", text: "A saved answer." }] }];
const LINE = "You’re signed out of Claude. Your message is back in the box. Sign in, then send it again.";

for (const width of [1200, 420]) {
  test(`${width} px: a revoked Claude sign-in: message back in the box, sign-in card, one short line`, async ({ page }) => {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [{ chat: "c", title: "A saved Claude chat", createdAt: at, updatedAt: at, engine: "claude" }], next: null });
    await settle(page, "chat_folders", true, { chats: [], partial: false });
    await settle(page, "chat_new", true, { chat: "new-1" });
    const shot = (name: string) => (process.env.SIGNED_OUT_SHOTS ? page.screenshot({ path: `${process.env.SIGNED_OUT_SHOTS}/${width}-${name}.png`, animations: "disabled" }) : Promise.resolve(null));
    const inside = async (el: Locator) => {
      const r = (await el.boundingBox())!;
      expect(r.x).toBeGreaterThanOrEqual(0);
      expect(r.x + r.width).toBeLessThanOrEqual(width + 0.5);
      expect(r.y).toBeGreaterThanOrEqual(0);
      expect(r.y + r.height).toBeLessThanOrEqual(700 + 0.5);
    };
    await openChats(page);
    await page.locator('li[data-managed-chat="c"] button.row').click();
    await settle(page, "chat_open", true, { chat: "c", engine: "claude", model: "claude-haiku-5-5", loaded: false, turns, lastTurn: 1 });
    const pane = page.locator("section.pane:not([hidden])");
    const box = pane.locator("textarea");
    await expect(box).toHaveAttribute("placeholder", "Ask Claude");
    await box.fill("My question about the sample report");
    await box.press("Enter");
    expect(await argsOf(page, "chat_send")).toEqual({ text: "My question about the sample report", chat: "c" });
    await settle(page, "chat_send", false, { kind: "claude_signed_out", message: "Claude is signed out. Sign in again", turn: 2, chat: "c" });
    const card = pane.locator("[data-sign-in]");
    await expect(card).toBeVisible();
    await expect(box).toHaveValue("My question about the sample report");
    const line = pane.locator("footer .hint");
    await expect(line).toHaveText(LINE);
    await expect(line).toHaveAttribute("role", "alert");
    await expect.poll(async () => { const r = (await card.boundingBox())!; return r.y + r.height; }).toBeLessThanOrEqual(700);
    await inside(card);
    await inside(line);
    await inside(pane.locator(".box"));
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    await expect(pane.locator("header .status")).toHaveText("Claude · Not signed in");
    expect((await pane.locator("header .status").boundingBox())!.width).toBeGreaterThan(1); // in sight: only Ready is hidden
    await shot("signed-out");
    await card.getByRole("button", { name: "Sign in with browser" }).click();
    await settle(page, "claude_download", true, "signed_out");
    await settle(page, "claude_sign_in", true, "ready");
    await expect(card).toHaveCount(0);
    await expect(pane.locator("header .status")).toHaveText("Claude · Ready");
    await expect(box).toHaveValue("My question about the sample report");
    await shot("signed-back-in");
  });
}
