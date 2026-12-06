// S13 in the real built page (WebKit) with a fake Tauri: the context ring in the text box at 1200 and 420 px wide
// (docs/design/context-ring/spec.md). Sample numbers only. SHOTS_DIR keeps screenshots of each state.
import { expect, test, type Page } from "@playwright/test";
import { emit, fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.SHOTS_DIR;
const pane = "section.pane:not([hidden])";
const box = (page: Page) => page.locator(`${pane} textarea`);
const ring = (page: Page) => page.locator(`${pane} .ctx`);
const used = (page: Page, n: number, window: number | null = 258_000) => emit(page, "chat://context", { chat: "c1", turn: 1, used: n, window });

async function open(page: Page, width: number) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "c1" });
  await expect(box(page)).toBeEnabled();
}
async function working(page: Page) {
  await box(page).fill("Seed the demo table with sample rows");
  await box(page).press("Enter");
  await expect(page.locator(`${pane} .btn.stop`)).toBeVisible();
}
const shot = (page: Page, name: string, width: number) => (SHOTS ? page.locator(`${pane} footer`).screenshot({ path: `${SHOTS}/ctx-${name}-${width}.png` }) : Promise.resolve());

/** The ring's slot, its ring, the buttons after it, and what moves: all measured in the engine */
async function measure(page: Page) {
  return page.locator(`${pane} .box`).evaluate((b) => {
    const r = (e: Element) => e.getBoundingClientRect();
    const ctx = b.querySelector(".ctx") as HTMLElement;
    const before = getComputedStyle(ctx, "::before");
    const buttons = [...b.querySelectorAll("button")].map((e) => ({ name: e.className, ...JSON.parse(JSON.stringify(r(e))) }));
    const slot = r(ctx);
    const everyAnimation = [ctx, ...b.querySelectorAll("*")].flatMap((e) => [e, ...["::before", "::after"].map((p) => p as unknown as Element)].map((x, i) => getComputedStyle(e, i === 0 ? null : (x as unknown as string)).animationName));
    return {
      slot: { w: slot.width, h: slot.height, left: slot.left, right: slot.right, top: slot.top },
      ringW: before.width, ringH: before.height, ringBg: before.backgroundImage.slice(0, 40), mask: before.maskImage || before.webkitMaskImage || "",
      discBg: getComputedStyle(ctx).backgroundColor, // no disc behind it
      tabindex: ctx.getAttribute("tabindex"), role: ctx.getAttribute("role"),
      anim: [...new Set(everyAnimation)], transition: getComputedStyle(ctx).transitionDuration,
      buttons, boxW: r(b).width, text: r(b.querySelector("textarea")!).width, spin: b.querySelectorAll(".spin").length,
      fill: getComputedStyle(ctx).getPropertyValue("--ctx-fill").trim(),
      accent: getComputedStyle(document.documentElement).getPropertyValue("--accent").trim(),
      err: getComputedStyle(document.documentElement).getPropertyValue("--err").trim(),
    };
  });
}

for (const width of [1200, 420]) {
  test(`the context ring at ${width}: no data, no ring; with data a 28 px slot and a 24 px ring in the spinner's place; no motion`, async ({ page }) => {
    await open(page, width);
    // no data: no ring and no empty slot: the box is as it was without the spinner
    await expect(ring(page)).toHaveCount(0);
    await expect(page.locator(`${pane} .box .btn.send`)).toBeVisible();
    await shot(page, "none", width);
    const textBefore = (await box(page).boundingBox())!.width;
    await working(page);
    await expect(ring(page)).toHaveCount(0);
    await expect(page.locator(`${pane} .box .spin`)).toHaveCount(0); // and no spinner beside Stop
    await shot(page, "working-none", width);

    // the numbers come: the ring appears in place, working too (Stop)
    await used(page, 108_000);
    await expect(ring(page)).toHaveCount(1);
    await expect(ring(page)).toHaveAttribute("aria-label", "Context 42% used · 108k of 258k tokens");
    await expect(ring(page)).toHaveAttribute("title", "Context 42% used · 108k of 258k tokens");
    const m = await measure(page);
    expect(m.slot.w).toBe(28);
    expect(m.slot.h).toBe(28);
    expect([m.ringW, m.ringH]).toEqual(["24px", "24px"]);
    // the box is 36 px high (4 + 28 + 4) and the one line of text is centred in it
    const geo = await page.locator(`${pane} .box`).evaluate((b) => {
      const t = b.querySelector("textarea")!.getBoundingClientRect();
      const o = b.getBoundingClientRect();
      return { h: o.height, top: t.top - o.top, bottom: o.bottom - t.bottom, th: t.height };
    });
    expect(geo.h).toBe(36);
    expect(geo.th).toBe(28);
    expect(Math.abs(geo.top - geo.bottom)).toBeLessThanOrEqual(0.5);
    // no number or word in or beside the ring: nothing inside it, and the box shows no digits, % or "tokens"
    const words = await ring(page).evaluate((e) => ({ kids: e.childNodes.length, text: e.textContent, content: getComputedStyle(e, "::before").content, box: e.closest(".box")!.textContent }));
    expect([words.kids, words.text]).toEqual([0, ""]);
    expect(["\"\"", "none", "normal"]).toContain(words.content === "" ? "\"\"" : words.content);
    expect(words.box).not.toMatch(/\d|%|token|context/i);
    expect(m.ringBg).toContain("conic-gradient");
    expect(m.mask).toContain("radial-gradient");
    expect(m.discBg).toBe("rgba(0, 0, 0, 0)");
    expect([m.tabindex, m.role, m.spin]).toEqual([null, "img", 0]);
    expect(m.anim).toEqual(["none"]);
    expect(m.transition).toBe("0s");
    // before the buttons, the box's own gap (4 px) to the next one, nothing overlaps; the text field keeps room
    const stop = m.buttons.find((b) => b.name.includes("stop"))!;
    expect(Math.round(stop.left - m.slot.right)).toBe(4);
    expect(Math.abs(stop.top - m.slot.top)).toBeLessThanOrEqual(0.5);
    expect(m.text).toBeGreaterThan(width === 1200 ? 400 : 230);
    expect(m.fill).toBe(m.accent);
    await shot(page, "working-42", width);

    // 80 % and more: red, one step; the words stay
    await used(page, 206_400);
    await expect(ring(page)).toHaveAttribute("data-high", "true");
    await expect(ring(page)).toHaveAttribute("aria-label", "Context 80% used · 206k of 258k tokens");
    const high = await measure(page);
    expect(high.fill).toBe(high.err);
    expect(high.err).not.toBe(high.accent);
    await used(page, 222_000);
    await shot(page, "working-86", width);
    await used(page, 12_000);
    await expect(ring(page)).not.toHaveAttribute("data-high");

    // working with text: ring · soft Stop · Steer
    await box(page).fill("Also add a test for it");
    await expect(page.locator(`${pane} .box .btn.steer-btn`)).toBeVisible();
    const order = await page.locator(`${pane} .box`).evaluate((b) => [...b.children].slice(2).map((e) => e.className));
    expect(order).toEqual(["ctx", "btn stop soft", "btn steer-btn"]);
    await shot(page, "working-text", width);
    await box(page).fill("");

    // the turn ends: the ring stays, Send is next to it (every phase, not only while working)
    await settle(page, "chat_send", true, { turn: 1, text: "Done.", parts: ["Done."] });
    await expect(page.locator(`${pane} header .status`)).toHaveText("Codex · Ready");
    await expect(ring(page)).toHaveCount(1);
    const after = await measure(page);
    expect(after.buttons.map((b) => b.name)).toEqual(["btn send"]);
    expect(Math.round(after.buttons[0].left - after.slot.right)).toBe(4);
    await shot(page, "ready", width);
    // a window of 0 or none: the ring goes, the box is as before
    await used(page, 5_000, null);
    await expect(ring(page)).toHaveCount(0);
    expect(Math.abs((await box(page).boundingBox())!.width - textBefore)).toBeLessThanOrEqual(1);
  });

  test(`the ring is not in the tab order and takes no clicks at ${width}`, async ({ page }) => {
    await open(page, width);
    await used(page, 108_000);
    await box(page).fill("hello");
    // it cannot take focus (no tabindex, not a control), and a click on it does nothing: no command, no focus move
    const focus = await ring(page).evaluate((e) => {
      (e as HTMLElement).focus();
      return { tabIndex: (e as HTMLElement).tabIndex, focused: document.activeElement === e };
    });
    expect(focus).toEqual({ tabIndex: -1, focused: false });
    const before = await page.evaluate(() => (window as unknown as { __fake: { pending: unknown[] } }).__fake.pending.length);
    await ring(page).click();
    expect(await page.evaluate(() => (window as unknown as { __fake: { pending: unknown[] } }).__fake.pending.length)).toBe(before);
    await expect(box(page)).toHaveValue("hello");
  });

  test(`a draft that fits one line is not cut off when the ring takes room from it, and fits again when it goes at ${width}`, async ({ page }) => {
    await open(page, width);
    await working(page);
    // the most the box holds on one line without the ring (binary search in the engine: it wraps by character)
    const lines = () => box(page).evaluate((e) => ({ h: e.clientHeight, need: e.scrollHeight, over: getComputedStyle(e).overflowY }));
    const line = (await lines()).h; // one line (the box fits itself to its text: an empty one is one line high)
    let [lo, hi] = [10, 400];
    while (lo < hi) {
      const mid = Math.ceil((lo + hi) / 2);
      await box(page).fill("w".repeat(mid));
      if ((await lines()).need <= line) lo = mid;
      else hi = mid - 1;
    }
    await box(page).fill("w".repeat(lo));
    const one = await lines();
    expect([one.need, one.h]).toEqual([line, line]); // one line, to its last character
    await used(page, 108_000); // the ring comes: the line is now 32 px shorter, so this wraps to two lines
    await expect(ring(page)).toHaveCount(1);
    await expect.poll(async () => { const m = await lines(); return m.need <= m.h; }, { message: "all of the draft is shown, nothing hidden by overflow" }).toBe(true);
    expect((await lines()).h).toBeGreaterThan(one.h); // it grew to the second line
    await used(page, 5_000, null); // the ring goes: one line again
    await expect(ring(page)).toHaveCount(0);
    await expect.poll(async () => (await lines()).h).toBe(one.h);
    await box(page).fill("");
  });
}

test("the steps' small spinner still turns while a command runs, and stands still with reduced motion (Tester, #97)", async ({ page }) => {
  await open(page, 1200);
  await working(page);
  await emit(page, "chat://activity", { chat: "c1", turn: 1, item: "c1", kind: "command", phase: "started", status: "inProgress", detail: { command: "/bin/zsh -c 'npm test'", cwd: "/Users/sample/demo-app" } });
  const spin = page.locator(`${pane} .spin-s`);
  await expect(spin).toHaveCount(1);
  const animation = () => spin.evaluate((e) => ({ name: getComputedStyle(e).animationName, running: e.getAnimations().length }));
  expect(await animation()).toEqual({ name: "spin", running: 1 });
  await expect(page.locator(`${pane} .box .spin`)).toHaveCount(0); // none in the text box
  await page.emulateMedia({ reducedMotion: "reduce" });
  expect(await animation()).toEqual({ name: "none", running: 0 });
});
