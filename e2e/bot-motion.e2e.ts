// S33 PR 8a: the avatar's motion is CSS only (avatars.md §6). `prefers-reduced-motion` stops all of it and leaves a still
// glow, so "working" still shows. A fake Tauri stands in for Rust; never a real engine.
import { expect, test } from "@playwright/test";
import { emit, fakeTauri, settle } from "./fake-tauri.ts";

for (const reducedMotion of ["no-preference", "reduce"] as const) {
  test(`bot avatar: blink, hop, nod and glow (${reducedMotion})`, async ({ page }) => {
    await page.emulateMedia({ reducedMotion });
    await fakeTauri(page);
    await page.goto("/");
    const at = Math.floor(Date.now() / 1000);
    await settle(page, "chat_list", true, { chats: [], next: null });
    await settle(page, "chat_folders", true, { chats: [], partial: false });
    await settle(page, "chat_new", true, { chat: "new" });
    await settle(page, "bot_list", true, { bots: [
      { id: "default", name: "Default", role: "General", color: 8, chats: 0, unread: 0 },
      { id: "rev", name: "Reviewer", role: "Code", color: 2, chats: 1, unread: 0, latest: { chat: "r", bot: "rev", title: "Review", createdAt: at, updatedAt: at } },
    ], pins: [], hidden: 0, broken: [], partial: false });

    const row = page.locator('nav [data-bot="rev"]');
    const css = (part: string, prop: string, pseudo?: string) =>
      row.locator(part).evaluate((e, [p, q]) => getComputedStyle(e, q).getPropertyValue(p!), [prop, pseudo] as const);
    const moves = async (name: string) => (reducedMotion === "reduce" ? "none" : name);
    expect(await css(".av-eye", "animation-name")).toBe(await moves("av-blink"));
    // in held steps: a smooth blink redraws the idle app every frame
    if (reducedMotion !== "reduce") expect(await css(".av-eye", "animation-timing-function")).toMatch(/^step/);
    expect(await css(".av-hop", "animation-name")).toBe("none");
    await row.hover();
    expect(await css(".av-hop", "animation-name")).toBe(await moves("av-hop"));

    await row.click();
    await settle(page, "chat_open", true, { chat: "r", loaded: false, turns: [], lastTurn: 0 });
    const box = page.locator("section.pane:not([hidden]) textarea");
    await box.fill("go");
    await box.press("Enter");
    await expect(row.locator(".bot-av[data-working]")).toHaveCount(1);
    expect(await css(".av-head", "animation-name")).toBe(await moves("av-nod"));
    expect(await css(".bot-av", "animation-name", "::before")).toBe(await moves("av-glow"));
    if (reducedMotion === "reduce") expect(await css(".bot-av", "opacity", "::before")).toBe("0.6");
    // the glow takes the frame's outline
    expect(await css(".bot-av", "clip-path", "::before")).toBe(await css(".bot-av > svg", "clip-path"));
  });
}

test("a waiting pin says Needs you where its role was, open or not", async ({ page }) => {
  await fakeTauri(page);
  await page.goto("/");
  const at = Math.floor(Date.now() / 1000);
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_folders", true, { chats: [], partial: false });
  await settle(page, "chat_new", true, { chat: "new" });
  await settle(page, "bot_list", true, { bots: [
    { id: "default", name: "Default", role: "General", color: 8, chats: 0, unread: 0 },
    { id: "rev", name: "Reviewer", role: "Code", color: 2, chats: 1, unread: 0, latest: { chat: "r", bot: "rev", title: "Review", createdAt: at, updatedAt: at } },
  ], pins: ["rev"], hidden: 0, broken: [], partial: false });
  const pin = page.locator('nav .bot-tile[data-bot="rev"]');
  const tag = pin.locator(".bot-tag");
  await pin.click();
  await settle(page, "chat_open", true, { chat: "r", loaded: false, turns: [], lastTurn: 0 });
  const box = page.locator("section.pane:not([hidden]) textarea");
  await box.fill("go");
  await box.press("Enter");
  await expect(tag).toHaveText("Code");
  await emit(page, "chat://approval", { chat: "r", turn: 1, nonce: "n1", expiresInMs: 300_000, kind: "mcp", server: "s", tool: "t", arguments: "{}" });
  const blink = () => pin.locator(".av-eye").evaluate((e) => getComputedStyle(e).animationName);
  const lit = () => tag.evaluate((e) => {
    const s = getComputedStyle(e), root = getComputedStyle(document.body);
    return s.backgroundColor !== "rgba(0, 0, 0, 0)" && s.color === root.backgroundColor;
  });
  for (const open of [true, false]) {
    if (!open) await page.locator('nav [data-bot="default"]').click();
    await expect(tag).toBeVisible();
    await expect(tag).toHaveText("Needs you");
    expect(await blink(), "waiting is still").toBe("none");
    await expect(pin).toHaveCount(1);
    expect(await pin.getAttribute("aria-current")).toBe(open ? "true" : null);
    expect(await lit(), open ? "open" : "not open").toBe(true);
  }
  await emit(page, "chat://approval-closed", { chat: "r", nonce: "n1", reason: "ended" });
  await expect(tag).toHaveText("Code");
  expect(await blink()).toBe("av-blink");
  await emit(page, "chat://approval", { chat: "r", turn: 1, nonce: "n2", expiresInMs: 300_000, kind: "mcp", server: "s", tool: "t", arguments: "{}" });
  await expect(tag).toHaveText("Needs you");
  // the narrowest tiles (the 248 px list): the whole word, not "Needs y…"
  await page.setViewportSize({ width: 600, height: 700 });
  expect(await tag.evaluate((e) => e.scrollWidth - e.clientWidth)).toBeLessThanOrEqual(0);
});
