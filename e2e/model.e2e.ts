// S14 in the real built page (WebKit) with a fake Tauri: the model and thinking picker in the text box at 1200 and 420 px
// wide (docs/design/S14-model-picker/spec.md). Sample model names only. SHOTS_DIR keeps screenshots of each state.
import { expect, test, type Page } from "@playwright/test";
import { argsOf, emit, fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.SHOTS_DIR;
const pane = "section.pane:not([hidden])";
const box = (page: Page) => page.locator(`${pane} textarea`);
const picker = (page: Page) => page.locator(`${pane} .box .pick-in`);
const menu = (page: Page) => page.locator(`${pane} .pick-menu`);
const ring = (page: Page) => page.locator(`${pane} .ctx`);
const slider = (page: Page) => page.locator(`${pane} .pick-menu [role=slider]`);

const efforts = (...e: string[]) => e.map((effort) => ({ effort, description: null }));
const ALPHA = { id: "fake-alpha", name: "Alpha", description: "Fast and light", defaultEffort: "medium", isDefault: true, efforts: efforts("low", "medium", "high") };
const LONG = { id: "fake-long", name: "A model with a very long display name that goes on", description: "Long name", defaultEffort: "high", isDefault: false, efforts: efforts("minimal", "low", "medium", "high", "xhigh") };
const PLAIN = { id: "fake-plain", name: "Plain model with no thinking choice at all", description: null, defaultEffort: null, isDefault: false, efforts: [] };
const MODELS = [ALPHA, LONG, PLAIN];

async function open(page: Page, width: number, list: unknown = MODELS, own: unknown = { pick: { model: "fake-alpha", effort: "high" }, inUse: null }) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "c1" });
  await expect(box(page)).toBeEnabled();
  if (list === "fail") await settle(page, "models_list", false, { kind: "timeout", message: "x" });
  else await settle(page, "models_list", true, { models: list });
  await settle(page, "chat_model", true, own);
  await settle(page, "chat_model", true, own); // asked again when the list came
}
async function working(page: Page) {
  await box(page).fill("Seed the demo table with sample rows");
  await box(page).press("Enter");
  await expect(page.locator(`${pane} .btn.stop`)).toBeVisible();
}
/** The footer; with the menu open, the whole pane (the menu is above the footer). The menu's fade is waited for (screenshots only). */
async function shot(page: Page, name: string, width: number) {
  if (!SHOTS) return;
  await page.waitForTimeout(400); // the menu fades in (--t-menu)
  await page.locator(/open|slider/.test(name) ? pane : `${pane} footer`).screenshot({ path: `${SHOTS}/pick-${name}-${width}.png` });
}
const rect = (page: Page, sel: string) => page.locator(`${pane} ${sel}`).first().evaluate((e) => { const r = e.getBoundingClientRect(); return { left: r.left, right: r.right, top: r.top, bottom: r.bottom, w: r.width, h: r.height }; });
const pending = (page: Page) => page.evaluate(() => (window as unknown as { __fake: { pending: { cmd: string }[] } }).__fake.pending.map((p) => p.cmd));

for (const width of [1200, 420]) {
  test(`the picker in the box at ${width}: after the text, before the ring and the buttons; 28 px; the label; the full words in title and aria-label`, async ({ page }) => {
    await open(page, width);
    const b = picker(page);
    await expect(b).toHaveCount(1);
    const info = await b.evaluate((e) => {
      const pm = e.querySelector(".pm") as HTMLElement;
      const cs = getComputedStyle(e);
      return {
        order: [...e.parentElement!.children].map((c) => c.className.split(" ")[0] || c.tagName),
        h: e.getBoundingClientRect().height, radius: cs.borderRadius, bg: cs.backgroundColor, pad: [cs.paddingLeft, cs.paddingRight],
        pm: getComputedStyle(pm).display, pe: e.querySelector(".pe")!.textContent, sep: (({ content, display }) => ({ content, display }))(getComputedStyle(e.querySelector(".pe")!, "::before")),
        title: e.getAttribute("title"), aria: e.getAttribute("aria-label"), tab: (e as HTMLButtonElement).tabIndex,
      };
    });
    expect(info.order).toEqual(["sr", "TEXTAREA", "pick-in", "btn"]);
    expect(info.h).toBe(28);
    expect(info.bg).toBe("rgba(0, 0, 0, 0)");
    expect(info.pad).toEqual(["8px", "8px"]);
    expect(info.radius).toBe("14px"); // round ends: half the 28 px, not an ellipse
    expect(info.pe).toBe("High");
    expect([info.title, info.aria]).toEqual(["Model: Alpha, thinking: High. Change model", "Model: Alpha, thinking: High. Change model"]);
    expect(info.tab).toBe(0);
    // 1200: "Alpha · High"; 420 or less: the effort only
    expect(info.pm).toBe(width > 560 ? "block" : "none"); // a flex item
    expect([info.sep.content, info.sep.display]).toEqual(width > 560 ? ["\"·\"", "inline"] : ["\"·\"", "none"]);
    // the box is still 36 px for one line, and the picker sits in its row, 4 px from the button
    const [boxR, pk, send] = await Promise.all([rect(page, ".box"), rect(page, ".pick-in"), rect(page, ".box .btn.send")]);
    expect(boxR.h).toBe(36);
    expect(Math.round(send.left - pk.right)).toBe(4);
    expect(Math.abs((pk.top + pk.bottom) / 2 - (send.top + send.bottom) / 2)).toBeLessThanOrEqual(0.5);
    await shot(page, "closed", width);
  });

  test(`a long model name ends in … at 160 px and the effort never shrinks; the text keeps its room with the ring, Stop and Steer at ${width}`, async ({ page }) => {
    await open(page, width, MODELS, { pick: { model: "fake-long", effort: "xhigh" }, inUse: null });
    await working(page);
    await emit(page, "chat://context", { chat: "c1", turn: 1, used: 108_000, window: 258_000 });
    await box(page).fill("Also add a test for the week number");
    await expect(page.locator(`${pane} .box .btn.steer-btn`)).toBeVisible();
    const m = await picker(page).evaluate((e) => {
      const pm = e.querySelector(".pm") as HTMLElement;
      const pe = e.querySelector(".pe") as HTMLElement;
      return { pm: getComputedStyle(pm).display, pmW: pm.getBoundingClientRect().width, cut: pm.scrollWidth > pm.clientWidth, pe: pe.textContent, peW: pe.getBoundingClientRect().width, full: e.getAttribute("aria-label"), overflow: getComputedStyle(pm).textOverflow };
    });
    expect(m.pe).toBe("Extra high");
    expect(m.full).toBe("Model: A model with a very long display name that goes on, thinking: Extra high. Change model");
    if (width > 560) {
      expect([m.pm, m.pmW <= 160, m.cut, m.overflow]).toEqual(["block", true, true, "ellipsis"]);
    } else {
      expect(m.pm).toBe("none");
    }
    expect(m.peW).toBeGreaterThan(20);
    const order = await page.locator(`${pane} .box`).evaluate((b) => [...b.children].slice(1).map((e) => (e.className || e.tagName).split(" ").slice(0, 2).join(" ")));
    expect(order).toEqual(["TEXTAREA", "pick-in", "ctx", "btn stop", "btn steer-btn"]);
    const t = await rect(page, ".box textarea");
    expect(t.w).toBeGreaterThanOrEqual(width === 1200 ? 300 : 190); // (S23: "Extra high" is wider than "Xhigh" was, so 420 px is 190, not 200; the spec's 383 px at 1200 is for Send alone; here are the ring, Stop and Steer too)
    await shot(page, "long-working-text", width);
  });
}

test("a window just over the narrow line (561 px) with the longest label, the ring, Stop and Steer still leaves the text 160 px", async ({ page }) => {
  await open(page, 561, MODELS, { pick: { model: "fake-long", effort: "xhigh" }, inUse: null });
  await working(page);
  await emit(page, "chat://context", { chat: "c1", turn: 1, used: 108_000, window: 258_000 });
  await box(page).fill("Also add a test");
  await expect(page.locator(`${pane} .box .btn.steer-btn`)).toBeVisible();
  expect((await rect(page, ".box textarea")).w).toBeGreaterThanOrEqual(160);
});

test("a model with no efforts shows its name only, also at 420 px, cut at 160 px", async ({ page }) => {
  await open(page, 420, MODELS, { pick: { model: "fake-plain", effort: null }, inUse: null });
  const m = await picker(page).evaluate((e) => { const pm = e.querySelector(".pm") as HTMLElement; return { pm: getComputedStyle(pm).display, w: pm.getBoundingClientRect().width, cut: pm.scrollWidth > pm.clientWidth, sep: getComputedStyle(pm, "::after").content, pe: e.querySelectorAll(".pe").length, label: e.getAttribute("aria-label") }; });
  expect([m.pm, m.w <= 160, m.cut, m.pe, m.label]).toEqual(["block", true, true, 0, "Model: Plain model with no thinking choice at all. Change model"]);
  expect(m.sep === "none" || m.sep === "normal").toBe(true);
});

for (const width of [1200, 420]) {
  test(`the menu at ${width}: upward from the box, 280 px, its right edge at the box's, the models, then Thinking`, async ({ page }) => {
    await open(page, width);
    await picker(page).click();
    await expect(menu(page)).toBeVisible();
    const [bx, mn, pk] = await Promise.all([rect(page, ".box"), rect(page, ".pick-menu"), rect(page, ".pick-in")]);
    expect(mn.w).toBe(280);
    expect(Math.abs(mn.right - bx.right)).toBeLessThanOrEqual(1);
    expect(Math.round(bx.top - mn.bottom)).toBe(8); // 8 px above the box
    expect(mn.top).toBeGreaterThanOrEqual(0);
    expect(mn.left).toBeGreaterThanOrEqual(0);
    expect(mn.h).toBeLessThanOrEqual(Math.min(360, 700 * 0.6) + 0.5);
    expect(pk.top).toBeGreaterThan(mn.bottom); // under it
    const rows = await menu(page).locator("[role=menuitemradio]").evaluateAll((els) => els.map((e) => [e.querySelector(".txt")!.firstChild!.textContent, e.getAttribute("aria-checked"), (e as HTMLElement).getBoundingClientRect().height]));
    expect(rows.map((r) => [r[0], r[1]])).toEqual([["Alpha", "true"], [LONG.name, "false"], [PLAIN.name, "false"]]);
    expect(Math.min(...rows.map((r) => r[2] as number))).toBeGreaterThanOrEqual(32);
    expect(await menu(page).locator(".menu-label").first().textContent()).toBe("Model · from the next message");
    expect(await menu(page).locator(".gate-head").textContent()).toBe("ThinkingHigh");
    await expect(page.locator(`${pane} .pick-menu [role=menuitemradio][aria-checked=true]`)).toBeFocused();
    await shot(page, "open", width);
    // the long name wraps in the menu, never cut
    const wrap = await menu(page).locator("[role=menuitemradio]").nth(1).evaluate((e) => { const t = e.querySelector(".txt")!; return { fits: t.scrollWidth <= t.clientWidth + 1, h: e.getBoundingClientRect().height }; });
    expect(wrap.fits).toBe(true);
    expect(wrap.h).toBeGreaterThan(40);
  });
  test(`a name with no space in it wraps in the menu at ${width}: no row is wider than the menu`, async ({ page }) => {
    const NOSPACE = { ...LONG, id: "fake-nospace", name: "x".repeat(70) };
    await open(page, width, [ALPHA, NOSPACE]);
    await picker(page).click();
    const r = await menu(page).evaluate((m) => ({ over: m.scrollWidth - m.clientWidth, rows: [...m.querySelectorAll("[role=menuitemradio]")].map((e) => e.scrollWidth - e.clientWidth) }));
    expect(r.over).toBeLessThanOrEqual(0);
    expect(Math.max(...r.rows)).toBeLessThanOrEqual(0);
  });
  test(`a long list in a short window at ${width}: only the models scroll; Thinking stays in view at the bottom of the menu`, async ({ page }) => {
    const MANY = Array.from({ length: 9 }, (_, i) => ({ ...ALPHA, id: `fake-m${i}`, name: `Sample model ${i + 1}`, description: "A sample model with a description that takes two lines in the menu", isDefault: i === 0 }));
    await open(page, width, MANY, { pick: { model: "fake-m7", effort: "medium" }, inUse: null });
    await page.setViewportSize({ width, height: 480 }); // 60vh: a 288 px menu
    await picker(page).click();
    await expect(slider(page)).toBeVisible();
    await shot(page, "open-long", width);
    const g = await menu(page).evaluate((m) => {
      const box = (e: Element) => e.getBoundingClientRect();
      const list = m.querySelector(".pick-list")!;
      const on = m.querySelector("[aria-checked=true]")!;
      return { m: box(m), l: box(list), s: box(m.querySelector("[role=slider]")!), on: box(on), scrolls: list.scrollHeight > list.clientHeight, menuScrolls: m.scrollHeight > m.clientHeight };
    });
    expect(g.scrolls).toBe(true); // the list is longer than the menu
    expect(g.menuScrolls).toBe(false); // but the menu itself never scrolls
    expect(g.s.top).toBeGreaterThanOrEqual(g.l.bottom); // the slider is under the list
    expect(g.s.bottom).toBeLessThanOrEqual(g.m.bottom); // and inside the menu
    expect(g.m.top).toBeGreaterThanOrEqual(0);
    // the picked model (8th of 9) is scrolled into view and focused
    expect(g.on.top).toBeGreaterThanOrEqual(g.l.top - 0.5);
    expect(g.on.bottom).toBeLessThanOrEqual(g.l.bottom + 0.5);
    await expect(menu(page).locator("[aria-checked=true]")).toBeFocused();
  });

  test(`the Thinking slider at ${width}: a 4 px track, a 6 px dot per effort, the 22 px logo on the picked one, the same in colour as the track`, async ({ page }) => {
    await open(page, width, MODELS, { pick: { model: "fake-long", effort: "medium" }, inUse: null });
    await picker(page).click();
    await expect(slider(page)).toBeVisible();
    await expect(slider(page)).toHaveAttribute("aria-valuetext", "Medium");
    const g = await slider(page).evaluate((s) => {
      const r = s.getBoundingClientRect();
      const tr = s.querySelector(".gate-tr")!.getBoundingClientRect();
      const dots = [...s.querySelectorAll(".gate-tk")].map((d) => { const q = d.getBoundingClientRect(); return { x: q.left + q.width / 2, w: q.width, h: q.height, on: d.hasAttribute("data-on"), bg: getComputedStyle(d).backgroundColor }; });
      const th = s.querySelector(".gate-th")!.getBoundingClientRect();
      const fill = getComputedStyle(s.querySelector(".gate-tr")!, "::before");
      const soft = getComputedStyle(s.querySelector(".gate-tr")!).backgroundColor;
      const probe = (v: string) => { const p = document.createElement("i"); p.style.background = `var(${v})`; document.body.append(p); const c = getComputedStyle(p).backgroundColor; p.remove(); return c; };
      return { r: { left: r.left, w: r.width, h: r.height }, tr: { h: tr.height, left: tr.left - r.left, right: r.right - tr.right }, dots, th: { w: th.width, h: th.height, x: th.left + th.width / 2, bottom: th.bottom, mid: (tr.top + tr.bottom) / 2 }, fill: fill.backgroundColor, fillW: parseFloat(fill.width), soft, stone: probe("--brand-stone"), edge: probe("--edge"), softToken: probe("--soft"), focus: getComputedStyle(s).outlineStyle };
    });
    expect([g.r.h, g.tr.h, g.tr.left, g.tr.right]).toEqual([32, 4, 11, 11]);
    expect(g.dots).toHaveLength(5);
    expect(g.dots.every((d) => d.w === 6 && d.h === 6)).toBe(true);
    expect(g.dots.map((d) => d.on)).toEqual([true, true, true, false, false]);
    expect(g.dots[0].bg).toBe(g.stone);
    expect(g.dots[4].bg).toBe(g.edge);
    expect(g.fill).toBe(g.stone);
    expect(g.soft).toBe(g.softToken);
    // the dots are evenly spaced and the thumb stands on the picked one (index 2: the middle)
    const gaps = g.dots.slice(1).map((d, i) => Math.round((d.x - g.dots[i].x) * 10) / 10);
    expect(Math.max(...gaps) - Math.min(...gaps)).toBeLessThanOrEqual(0.2);
    expect(g.dots[0].x - g.r.left).toBe(11);
    expect(Math.abs(g.th.x - g.dots[2].x)).toBeLessThanOrEqual(0.5);
    expect([g.th.w, g.th.h]).toEqual([22, 22]);
    expect(g.th.bottom).toBeLessThan(g.th.mid + 22); // stands on the track, not below it
    expect(g.fillW).toBeGreaterThan(0);
    await shot(page, "slider-5", width);
  });
}

test("keys and a press on the slider: arrows step and each is a pick; Home/End; a press or a drag only picks and the menu stays open; Enter closes and the text box takes focus", async ({ page }) => {
  await open(page, 1200, MODELS, { pick: { model: "fake-long", effort: "medium" }, inUse: null });
  await picker(page).click();
  await slider(page).focus();
  const thumb = () => slider(page).locator(".gate-th").evaluate((e) => e.getBoundingClientRect().left + 11);
  const x0 = await thumb();
  await page.keyboard.press("ArrowRight");
  expect(await argsOf(page, "chat_model_set")).toEqual({ chat: "c1", model: "fake-long", effort: "high" });
  await settle(page, "chat_model_set", true, { model: "fake-long", effort: "high" });
  await expect(slider(page)).toHaveAttribute("aria-valuetext", "High");
  await expect.poll(thumb).toBeGreaterThan(x0 + 10);
  await expect(menu(page)).toBeVisible();
  await page.keyboard.press("Home");
  await expect(slider(page)).toHaveAttribute("aria-valuetext", "Minimal");
  await settle(page, "chat_model_set", true, { model: "fake-long", effort: "minimal" });
  await page.keyboard.press("End");
  await expect(slider(page)).toHaveAttribute("aria-valuetext", "Extra high");
  await settle(page, "chat_model_set", true, { model: "fake-long", effort: "xhigh" });
  await expect(picker(page)).toHaveAttribute("aria-label", `Model: ${LONG.name}, thinking: Extra high. Change model`);
  // a press on the row at the second dot: jumps there and picks; the menu stays open
  const row = await slider(page).boundingBox();
  await page.mouse.click(row!.x + 11 + (row!.width - 22) / 4, row!.y + 16);
  expect(await argsOf(page, "chat_model_set")).toEqual({ chat: "c1", model: "fake-long", effort: "low" });
  await settle(page, "chat_model_set", true, { model: "fake-long", effort: "low" });
  await expect(menu(page)).toBeVisible();
  await expect(slider(page)).toBeFocused();
  await expect(picker(page)).toHaveAttribute("aria-label", `Model: ${LONG.name}, thinking: Low. Change model`);
  // a drag only moves the mark: nothing is picked until the button is let go; Esc-like cancel is not testable here
  const tr = (await slider(page).boundingBox())!;
  const y = tr.y + 16;
  await page.mouse.move(tr.x + 11, y);
  await page.mouse.down();
  await page.mouse.move(tr.x + tr.width - 11, y, { steps: 6 });
  await expect(slider(page)).toHaveAttribute("aria-valuetext", "Extra high");
  expect((await pending(page)).filter((c) => c === "chat_model_set")).toEqual([]); // shown, not picked
  await page.mouse.up();
  expect(await argsOf(page, "chat_model_set")).toEqual({ chat: "c1", model: "fake-long", effort: "xhigh" });
  await settle(page, "chat_model_set", true, { model: "fake-long", effort: "xhigh" });
  await expect(menu(page)).toBeVisible(); // letting go does not close it (owner, 2026-12-09)
  await expect(slider(page)).toBeFocused();
  // Enter on the slider: closes, and focus goes to the text box
  await slider(page).focus();
  await page.keyboard.press("Enter");
  await expect(menu(page)).toHaveCount(0);
  await expect(box(page)).toBeFocused();
});

for (const width of [1200, 420]) {
  test(`dragging the Thinking slider and letting go at ${width}: the effort is picked once, the menu stays open and the slider keeps focus`, async ({ page }) => {
    await open(page, width, MODELS, { pick: { model: "fake-long", effort: "medium" }, inUse: null });
    await picker(page).click();
    await expect(slider(page)).toBeVisible();
    const tr = (await slider(page).boundingBox())!;
    const y = tr.y + 16;
    await page.mouse.move(tr.x + tr.width / 2, y); // the middle dot: medium
    await page.mouse.down();
    await page.mouse.move(tr.x + tr.width - 11, y, { steps: 8 });
    await expect(slider(page)).toHaveAttribute("aria-valuetext", "Extra high");
    await shot(page, "slider-dragging", width);
    await page.mouse.up();
    expect(await argsOf(page, "chat_model_set")).toEqual({ chat: "c1", model: "fake-long", effort: "xhigh" });
    await settle(page, "chat_model_set", true, { model: "fake-long", effort: "xhigh" });
    await shot(page, "slider-released", width);
    await expect(menu(page)).toBeVisible();
    await expect(slider(page)).toBeFocused();
    await expect(slider(page)).toHaveAttribute("aria-valuetext", "Extra high");
    expect((await pending(page)).filter((c) => c === "chat_model_set")).toEqual([]); // once
    await page.keyboard.press("Escape"); // still closes the usual ways
    await expect(menu(page)).toHaveCount(0);
  });
}

test("picking a model keeps the menu open with focus on the slider; Esc closes the menu only: a running turn is not stopped; the tab order is text → picker → buttons", async ({ page }) => {
  await open(page, 1200);
  await working(page);
  // the tab order is the order in the box: text, picker, then the buttons, all in the order (this engine's Tab skips buttons, so it is read, not pressed)
  const order = await page.locator(`${pane} .box`).evaluate((b) => [...b.querySelectorAll("textarea, button")].filter((e) => (e as HTMLElement).tabIndex >= 0).map((e) => e.className || e.tagName));
  expect(order).toEqual(["TEXTAREA", "pick-in", "btn stop"]);
  await picker(page).focus();
  await page.keyboard.press("Enter");
  await expect(menu(page)).toBeVisible();
  await expect(page.locator(`${pane} .pick-menu [aria-checked=true]`)).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await page.keyboard.press("Enter"); // the second model
  expect((await argsOf(page, "chat_model_set"))).toEqual({ chat: "c1", model: "fake-long", effort: "high" });
  await expect(menu(page)).toBeVisible();
  await expect(slider(page)).toBeFocused();
  await expect(slider(page)).toHaveAttribute("aria-valuemax", "4");
  await page.keyboard.press("Escape");
  await expect(menu(page)).toHaveCount(0);
  await expect(picker(page)).toBeFocused();
  expect(await pending(page)).not.toContain("chat_stop");
  await box(page).focus();
  await page.keyboard.press("Escape"); // the box's own Esc still stops
  await expect.poll(() => pending(page)).toContain("chat_stop");
});

test("the draft is fitted again when the picker's label changes the text's width, not only when the text changes (the #97 lesson)", async ({ page }) => {
  await open(page, 700, MODELS, { pick: { model: "fake-plain", effort: null }, inUse: null });
  // fill with the most one line holds beside the short label ("Plain model…" is cut at 160 px, so Alpha is a little narrower)
  const lines = () => box(page).evaluate((e) => ({ h: e.clientHeight, need: e.scrollHeight }));
  const line = (await lines()).h;
  let [lo, hi] = [10, 400];
  while (lo < hi) {
    const mid = Math.ceil((lo + hi) / 2);
    await box(page).fill("w".repeat(mid));
    if ((await lines()).need <= line) lo = mid;
    else hi = mid - 1;
  }
  await box(page).fill("w".repeat(lo));
  const one = await lines();
  expect([one.need, one.h]).toEqual([line, line]);
  // pick a model whose label is wider (the long name at its cap and a long effort word)
  await picker(page).click();
  await menu(page).locator("[role=menuitemradio]").nth(1).click();
  await expect(picker(page)).toHaveAttribute("aria-label", /thinking: High/);
  await page.keyboard.press("Escape");
  await expect.poll(async () => { const m = await lines(); return m.need <= m.h; }, { message: "all of the draft is shown, nothing hidden by overflow" }).toBe(true);
  expect((await lines()).h).toBeGreaterThan(one.h);
  // and back: the narrower label gives the line back
  await picker(page).click();
  await menu(page).locator("[role=menuitemradio]").nth(2).click();
  await page.keyboard.press("Escape");
  await expect.poll(async () => (await lines()).h).toBe(one.h);
});

test("no list: only what the thread uses, locked: it can't open, its title says why; no list and nothing in use: no picker", async ({ page }) => {
  await open(page, 1200, "fail", { pick: { model: "fake-long", effort: "low" }, inUse: { model: "fake-alpha", effort: "high" } });
  const b = picker(page);
  await expect(b).toHaveAttribute("aria-disabled", "true");
  await expect(b).toHaveAttribute("title", "Model: fake-alpha, thinking: High. Couldn’t load the models, so this chat keeps them.");
  await expect(b.locator(".pm")).toHaveText("fake-alpha");
  await expect(b.locator(".pe")).toHaveText("High");
  await expect(b.locator(".chev")).toHaveCount(0);
  const look = await b.evaluate((e) => ({ color: getComputedStyle(e).color, ink2: (() => { const p = document.createElement("i"); p.style.color = "var(--ink-2)"; document.body.append(p); const c = getComputedStyle(p).color; p.remove(); return c; })(), cursor: getComputedStyle(e).cursor }));
  expect(look.color).toBe(look.ink2);
  await b.click({ force: true }); // (a disabled-looking button is refused by the test tool, not by the page)
  await expect(menu(page)).toHaveCount(0);
  await b.focus();
  await page.keyboard.press("ArrowUp");
  await expect(menu(page)).toHaveCount(0);
  await shot(page, "locked", 1200);
});

test("no list and nothing in use (a new chat): no picker and the box is as before", async ({ page }) => {
  await open(page, 1200, "fail", { pick: null, inUse: null });
  await expect(picker(page)).toHaveCount(0);
  const kids = await page.locator(`${pane} .box`).evaluate((b) => [...b.children].map((e) => e.tagName));
  expect(kids).toEqual(["LABEL", "TEXTAREA", "BUTTON"]);
});
