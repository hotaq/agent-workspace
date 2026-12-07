// Typing while Codex starts, in a real engine: the box takes text before the chat exists, one sent message shows as
// yours with its waiting line inside the window (nothing overflows sideways), and goes to Codex once, when ready.
// `E2E_SHOTS=<folder>` also saves the screens (for review; not part of the check).
import { expect, test } from "@playwright/test";
import { argsOf, fakeTauri, settle } from "./fake-tauri.ts";

for (const width of [1200, 420]) {
  test(`${width} px: a message typed and sent while Codex starts waits in view, then goes once the chat is ready`, async ({ page }) => {
    await fakeTauri(page);
    await page.setViewportSize({ width, height: 700 });
    await page.goto("/");
    await settle(page, "chat_list", true, { chats: [], next: null });
    // chat_new is not answered: Codex is starting
    const pane = page.locator("section.pane:not([hidden])");
    const box = pane.locator("textarea");
    await expect(box).toBeEnabled();
    await box.fill("What changed in the last release?");
    const shot = (name: string) => (process.env.E2E_SHOTS ? page.screenshot({ path: `${process.env.E2E_SHOTS}/${name}-${width}.png` }) : Promise.resolve(null));
    await shot("1-typed");
    await box.press("Enter");
    await expect(pane.locator(".you")).toHaveText("You: What changed in the last release?");
    await expect(pane.locator(".wait")).toBeVisible();
    await expect(box).toHaveValue("");
    await expect(pane.locator("button.send")).toBeDisabled();
    await shot("2-waiting");
    // inside the window: no sideways scroll, the message and the box fully on screen
    expect(await page.evaluate(() => document.documentElement.scrollWidth <= window.innerWidth)).toBe(true);
    for (const el of [pane.locator(".you"), pane.locator(".wait"), pane.locator(".box")]) {
      const r = (await el.boundingBox())!;
      expect(r.x).toBeGreaterThanOrEqual(0);
      expect(r.x + r.width).toBeLessThanOrEqual(width + 0.5);
      expect(r.y + r.height).toBeLessThanOrEqual(700 + 0.5);
    }
    // nothing goes to Codex before the chat exists; once it does, the message goes once
    expect(await page.evaluate(() => (window as unknown as { __fake: { pending: { cmd: string }[] } }).__fake.pending.some((p) => p.cmd === "chat_send"))).toBe(false);
    await settle(page, "chat_new", true, { chat: "new-1" });
    expect(await argsOf(page, "chat_send")).toEqual({ text: "What changed in the last release?", chat: "new-1" });
    await expect(pane.locator(".you")).toHaveCount(1);
    await settle(page, "chat_send", true, { turn: 1, text: "A short answer.", parts: ["A short answer."] });
    await expect(pane.locator(".you")).toHaveCount(1);
    await shot("3-answered");
  });
}
