// The round buttons and the queue strip, measured in a real engine (S6 retro leftover; #43). Each check runs at 800 and
// 420 px wide, in every state: normal, hover, focus-visible, active (pressed), disabled, and with the queue strip.
// Sizes and hit areas come from getBoundingClientRect and elementFromPoint, so any CSS that changes them, whatever
// property it uses, shows up here.
import { expect, type Page, test } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

const WIDTHS = [800, 420];
const SIZE = 32; // --control: the queue strip's buttons (S9 system B: 32 px targets)
const ROUND = 28; // --round: the text box's Send, Stop and Steer (owner 2026-12-06: 28 px, so the box is 36)
const NEAR = 0.5; // px: rounding of a 32 px box

type State = "normal" | "hover" | "focus-visible" | "active";
const STATES: State[] = ["normal", "hover", "focus-visible", "active"];

async function open(page: Page, width: number) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 700 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "chat_new", true, { chat: "c1" });
  await expect(page.locator("textarea")).toBeEnabled();
}
const box = (page: Page) => page.locator("textarea");
async function working(page: Page) {
  await box(page).fill("question");
  await box(page).press("Enter");
  await expect(page.locator(".btn.stop")).toBeVisible();
}
async function queued(page: Page) {
  await working(page);
  await box(page).fill("later");
  await box(page).press("Tab");
  await expect(page.locator(".queued")).toBeVisible();
}

/** Puts `sel` in `state`, runs `check`, then lets go (a press is released away from the button, so nothing is clicked) */
async function inState(page: Page, sel: string, state: State, check: () => Promise<void>) {
  const el = page.locator(sel);
  await page.mouse.move(1, 1);
  if (state === "hover") await el.hover();
  if (state === "active") {
    const r = (await el.boundingBox())!;
    await page.mouse.move(r.x + r.width / 2, r.y + r.height / 2);
    await page.mouse.down();
  }
  if (state === "focus-visible") {
    // keyboard focus: a key press first (macOS WebKit does not Tab to buttons), so the engine treats the focus as
    // coming from the keyboard and :focus-visible is on
    await box(page).focus();
    await page.keyboard.press("ArrowRight"); // moves the caret only; a modifier key does not count
    await el.evaluate((e) => (e as HTMLElement).focus());
    expect(await el.evaluate((e) => e.matches(":focus-visible")), `${sel} :focus-visible`).toBe(true);
  }
  if (state === "hover" || state === "active") expect(await el.evaluate((e) => e.matches(":hover")), `${sel} :hover`).toBe(true);
  try {
    await check();
  } finally {
    if (state === "active") {
      await page.mouse.move(1, 1);
      await page.mouse.up();
    }
  }
}

/** A round button: exactly 28×28, a circle, and the circle is what takes clicks (not its corners, not past its edge) */
async function checkRound(page: Page, sel: string, what: string) {
  const m = await page.locator(sel).evaluate((el) => {
    const r = el.getBoundingClientRect();
    const cx = r.left + r.width / 2;
    const cy = r.top + r.height / 2;
    const hits = (x: number, y: number) => {
      const e = document.elementFromPoint(x, y);
      return !!e && (e === el || el.contains(e));
    };
    // the circle's own edge, every 15°: 2 px inside takes clicks, 2 px outside does not
    const ring = (d: number) => Array.from({ length: 24 }, (_, i) => hits(cx + d * Math.cos((i * Math.PI) / 12), cy + d * Math.sin((i * Math.PI) / 12)));
    const inside = ring(r.width / 2 - 2);
    const outside = ring(r.width / 2 + 2);
    // the radius WebKit really uses at each corner (whatever CSS set it), in px, both axes: a nearly round square
    // (13 px on 32) passes the rings above, so the corners are read too
    const cs = getComputedStyle(el);
    const radii = (["TopLeft", "TopRight", "BottomRight", "BottomLeft"] as const).flatMap((c) => {
      const [h, v = h] = cs.getPropertyValue(`border-${c.replace(/[A-Z]/g, (x) => `-${x.toLowerCase()}`).slice(1)}-radius`).split(" ");
      const px = (s: string, side: number) => (s.endsWith("%") ? (Number.parseFloat(s) / 100) * side : Number.parseFloat(s));
      return [px(h, r.width), px(v, r.height)];
    });
    const past = [[cx, r.top - 1], [cx, r.bottom + 1], [r.left - 1, cy], [r.right + 1, cy]].map(([x, y]) => hits(x, y));
    return { w: r.width, h: r.height, center: hits(cx, cy), inside, outside, past, radii };
  });
  expect(Math.abs(m.w - ROUND), `${what}: width ${m.w}`).toBeLessThanOrEqual(NEAR);
  expect(Math.abs(m.h - ROUND), `${what}: height ${m.h}`).toBeLessThanOrEqual(NEAR);
  expect(m.center, `${what}: the center takes the click`).toBe(true);
  expect(m.inside, `${what}: all of the circle takes clicks, right to its edge`).toEqual(Array(24).fill(true));
  expect(m.outside, `${what}: nothing just outside the circle does (it is a circle, not a rounded square)`).toEqual(Array(24).fill(false));
  for (const r of m.radii) expect(r, `${what}: corner radii ${m.radii.join(", ")} px: each at least half the width`).toBeGreaterThanOrEqual(m.w / 2 - 0.01);
  expect(m.past, `${what}: nothing past its edge takes its clicks`).toEqual([false, false, false, false]);
}

type Rect = { left: number; right: number; top: number; bottom: number; width: number; height: number };
const overlap = (a: Rect, b: Rect) => Math.min(a.right, b.right) - Math.max(a.left, b.left) > NEAR && Math.min(a.bottom, b.bottom) - Math.max(a.top, b.top) > NEAR;

/** The queue strip: ↳ and ✕ take clicks on all of a 32×32 square (--control), the three never cover each other, one line, and the
 *  buttons reach past the strip by no more than the text box's padding, never onto Send or Stop */
async function checkStrip(page: Page, what: string) {
  const m = await page.evaluate(() => {
    const q = (s: string) => document.querySelector(s)!;
    const rect = (e: Element) => {
      const r = e.getBoundingClientRect();
      return { left: r.left, right: r.right, top: r.top, bottom: r.bottom, width: r.width, height: r.height };
    };
    const [strip, text, act, x] = [q(".queued"), q(".q-edit"), q(".q-act"), q(".q-x")];
    /** Who takes a click on a 5×5 grid over the element's own box, inset 3 px: the 10 px rounded corners of the
     *  32×32 square are not part of it (the engine clips hits to the radius) */
    const grid = (el: Element) => {
      const r = el.getBoundingClientRect();
      const out: boolean[] = [];
      for (let i = 0; i < 5; i++)
        for (let j = 0; j < 5; j++) {
          const e = document.elementFromPoint(r.left + 3 + ((r.width - 6) * i) / 4, r.top + 3 + ((r.height - 6) * j) / 4);
          out.push(!!e && (e === el || el.contains(e)));
        }
      return out;
    };
    const boxPad = Number.parseFloat(getComputedStyle(q(".box")).paddingTop);
    const controls = [...document.querySelectorAll(".box button, .box .ctx")].map(rect);
    return { strip: rect(strip), text: rect(text), act: rect(act), x: rect(x), boxPad, controls, hitAct: grid(act), hitX: grid(x), hitText: grid(text) };
  });
  for (const [name, r] of [["↳", m.act], ["✕", m.x]] as const) {
    expect(Math.abs(r.width - SIZE), `${what}: ${name} width ${r.width}`).toBeLessThanOrEqual(NEAR);
    expect(Math.abs(r.height - SIZE), `${what}: ${name} height ${r.height}`).toBeLessThanOrEqual(NEAR);
    expect(r.top, `${what}: ${name} reaches above the strip by more than the box padding`).toBeGreaterThanOrEqual(m.strip.top - m.boxPad - NEAR);
    expect(r.bottom, `${what}: ${name} reaches below the strip by more than the box padding`).toBeLessThanOrEqual(m.strip.bottom + m.boxPad + NEAR);
    for (const c of m.controls) expect(overlap(r, c), `${what}: ${name} covers Send/Stop`).toBe(false);
  }
  expect(m.hitAct, `${what}: all of ↳'s 32×32 takes its clicks`).toEqual(Array(25).fill(true));
  expect(m.hitX, `${what}: all of ✕'s 32×32 takes its clicks`).toEqual(Array(25).fill(true));
  expect(m.hitText, `${what}: all of the text takes its clicks`).toEqual(Array(25).fill(true));
  // text, ↳, ✕ side by side, left to right, not covering each other
  expect(overlap(m.text, m.act) || overlap(m.act, m.x) || overlap(m.text, m.x), `${what}: covering each other`).toBe(false);
  expect(m.text.right, `${what}: ↳ is right of the text`).toBeLessThanOrEqual(m.act.left + NEAR);
  expect(m.act.right, `${what}: ✕ is right of ↳`).toBeLessThanOrEqual(m.x.left + NEAR);
  // one line: all three on the strip's middle line, and the strip no taller than one button
  const mid = (r: Rect) => (r.top + r.bottom) / 2;
  for (const r of [m.text, m.act, m.x]) expect(Math.abs(mid(r) - mid(m.strip)), `${what}: not on one line`).toBeLessThanOrEqual(1);
  expect(m.strip.height, `${what}: strip height ${m.strip.height}`).toBeLessThanOrEqual(SIZE + NEAR); // one 32 px line (S9 system B)
  for (const r of [m.text, m.act, m.x]) {
    expect(r.left, `${what}: inside the strip`).toBeGreaterThanOrEqual(m.strip.left - NEAR);
    expect(r.right, `${what}: inside the strip`).toBeLessThanOrEqual(m.strip.right + NEAR);
  }
}

for (const width of WIDTHS) {
  test.describe(`${width} px wide`, () => {
    test("Send: 28×28 circle when disabled (empty box) and in every state with text", async ({ page }) => {
      await open(page, width);
      await expect(page.locator(".btn.send")).toBeDisabled();
      await checkRound(page, ".btn.send", "Send disabled");
      await inState(page, ".btn.send", "hover", () => checkRound(page, ".btn.send", "Send disabled, hover"));
      await box(page).fill("hello");
      for (const s of STATES) await inState(page, ".btn.send", s, () => checkRound(page, ".btn.send", `Send ${s}`));
      await expect(page.locator(".btn.stop")).toHaveCount(0); // nothing was sent while pressing
    });

    test("Stop while Codex answers: a 28×28 circle in every state (the context ring is in context.e2e.ts)", async ({ page }) => {
      await open(page, width);
      await working(page);
      await expect(page.locator(".spin")).toHaveCount(0); // no spinner any more (S13)
      for (const s of STATES) await inState(page, ".btn.stop", s, () => checkRound(page, ".btn.stop", `Stop ${s}`));
    });

    test("soft Stop and steer with text while Codex answers: 28×28 circles in every state, steer also disabled", async ({ page }) => {
      await open(page, width);
      await working(page);
      await box(page).fill("more");
      for (const sel of [".btn.stop.soft", ".btn.steer-btn"]) {
        for (const s of STATES) await inState(page, sel, s, () => checkRound(page, sel, `${sel} ${s}`));
      }
      await box(page).fill("x".repeat(66 * 1024)); // over 64 KB: steer is disabled
      await expect(page.locator(".btn.steer-btn")).toBeDisabled();
      await checkRound(page, ".btn.steer-btn", "steer disabled");
    });

    test("queue strip: ↳ and ✕ in every state, and ↳ disabled", async ({ page }) => {
      await open(page, width);
      await queued(page);
      await checkStrip(page, "strip");
      for (const sel of [".q-act", ".q-x", ".q-edit"]) {
        for (const s of STATES) await inState(page, sel, s, () => checkStrip(page, `${sel} ${s}`));
      }
      await expect(page.locator(".queued")).toBeVisible(); // pressing sent or dropped nothing
      // the queued send ends busy: the queue waits and ↳ is disabled (nothing runs to steer into)
      await settle(page, "chat_send", true, { turn: 1, text: "a", parts: ["a"] });
      await settle(page, "chat_send", false, { kind: "busy", message: "x", turn: 2 });
      await expect(page.locator(".q-act")).toBeDisabled();
      await checkStrip(page, "↳ disabled");
      await inState(page, ".q-act", "hover", () => checkStrip(page, "↳ disabled, hover"));
    });
  });
}
