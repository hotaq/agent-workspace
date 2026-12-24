// S34 PR 3: the Links page in the real built page (WebKit) with a fake Tauri, at 1200 and 420 px, with Thai and with
// English text: the words under the map's dots never meet and never hide most of a line. Sample data only.
import { expect, test, type Page } from "@playwright/test";
import { fakeTauri, settle } from "./fake-tauri.ts";

const SHOTS = process.env.LINKS_SHOTS; // a folder: screenshots are written there

const WORDS = {
  thai: [
    "ตอบสั้น ๆ และใช้ภาษาไทยเสมอ ไม่ต้องทักทายยาว",
    "อธิบายทุกคำตอบอย่างละเอียดพร้อมตัวอย่างประกอบหลายข้อ",
    "รีวิวโค้ดต้องรันเทสต์ก่อนคอมเมนต์ทุกครั้ง",
    "รันชุดทดสอบทั้งหมดก่อน commit ทุกครั้ง",
    "แผนการส่งงานโปรเจกต์ภาคการศึกษาปลาย",
    "ตารางสอบปลายภาคและสถานที่สอบของแต่ละวิชา",
    "ใช้ pnpm ไม่ใช้ npm",
    "ตารางอ่านหนังสือช่วงก่อนสอบ",
    "อ่านทบทวนทุกวันเสาร์ก่อนสัปดาห์สอบ",
  ],
  english: [
    "Keep answers short and skip the long greeting",
    "Explain every answer in full detail with several worked examples",
    "Review comments come only after the tests have run",
    "Run the whole test suite before every commit",
    "Submission plan for the second semester group project",
    "Final exam timetable and the room for every subject",
    "Use pnpm, never npm",
    "Reading schedule for the weeks before exams",
    "Revise every Saturday before exam week",
  ],
};

const note = (ref: string, folder: string, title: string) => ({ ref, kind: "note", id: `note-${ref}`, folder, title, text: title, chars: 2400, rev: "r1" });
const memory = (ref: string, text: string, scope: unknown = "all") => ({ ref, kind: "memory", scope, note: { id: `mem-${ref}`, text } });

function data(t: string[]) {
  const items = [memory("i1", t[0]), memory("i2", t[1]), memory("i3", t[2], { bot: "rev" }), memory("i4", t[3], { bot: "rev" }), note("i5", "Project", t[4]), note("i6", "Study", t[5]), memory("i7", t[6]), note("i8", "", t[7])];
  const card = (kind: string, refs: string[], draft: string | null = null) => ({ kind, refs, why: t[8], draft });
  const cards = [card("conflict", ["i1", "i2"]), card("duplicate", ["i3", "i4"]), card("idea", ["i5", "i6", "i8"], t[8]), card("stale", ["i7", "i5"]), card("related", ["i4", "i7"])];
  return { engine: "codex", items, over: 0, otherEngine: 0, result: { at: Date.now(), read: items.length, items, cards, over: 0, otherEngine: 0 } };
}

/** 200 items over 4 places, 12 of them on cards */
function big() {
  const items = Array.from({ length: 200 }, (_, n) =>
    n % 2 ? note(`i${n + 1}`, n % 4 === 1 ? "Study" : "Work", `Note ${n + 1}`) : memory(`i${n + 1}`, `Memory ${n + 1}`, n % 4 ? { bot: "rev" } : "all"));
  const cards = Array.from({ length: 6 }, (_, n) => ({ kind: "related", refs: [`i${n + 1}`, `i${n + 7}`], why: "Both are about the same work", draft: null }));
  return { engine: "codex", items, over: 40, otherEngine: 0, result: { at: Date.now(), read: items.length, items, cards, over: 40, otherEngine: 0 } };
}

async function open(page: Page, width: number) {
  await fakeTauri(page);
  await page.setViewportSize({ width, height: 800 });
  await page.goto("/");
  await settle(page, "chat_list", true, { chats: [], next: null });
  await settle(page, "bot_list", true, { bots: [{ id: "default", name: "Default", role: "General", color: 8, chats: 0, unread: 0 }, { id: "rev", name: "Code review", role: "Code", color: 2, chats: 0, unread: 0 }], pins: [], hidden: 0, broken: [], partial: false });
  await settle(page, "chat_new", true, { chat: "new" });
  if (width === 420) await page.getByRole("button", { name: /show sidebar/i }).click();
  await page.getByRole("button", { name: "Links", exact: true }).click();
}

/** What is wrong with the map as drawn: words that meet, lit lines they mostly cover, and lines that pass a dot that is
 * not their end */
const wrong = (page: Page) => page.evaluate(() => {
  const map = document.querySelector(".lk-map")!;
  const words = [...map.querySelectorAll(".lk-node > span")].filter((s) => getComputedStyle(s).display !== "none").map((s) => ({ text: s.textContent, box: s.getBoundingClientRect() }));
  const out: string[] = [];
  const edge = map.getBoundingClientRect();
  words.forEach((a, i) => {
    if (a.box.left < edge.left - 1 || a.box.right > edge.right + 1) out.push(`outside the map: ${a.text}`);
    for (const b of words.slice(i + 1)) {
      if (Math.min(a.box.right, b.box.right) - Math.max(a.box.left, b.box.left) > 1 && Math.min(a.box.bottom, b.box.bottom) - Math.max(a.box.top, b.box.top) > 1) out.push(`meet: ${a.text} / ${b.text}`);
    }
  });
  const svg = map.querySelector("svg")!.getBoundingClientRect();
  // a line that goes round is several pieces in one <g>: the whole of it is measured
  const lines = [...new Set([...map.querySelectorAll("line[data-lit]")].map((l) => l.parentElement!))];
  for (const line of lines) {
    let hidden = 0, all = 0;
    for (const piece of line.children) {
      const at = (name: string, size: number) => (parseFloat(piece.getAttribute(name)!) / 100) * size;
      const [x1, x2, y1, y2] = [svg.left + at("x1", svg.width), svg.left + at("x2", svg.width), svg.top + at("y1", svg.height), svg.top + at("y2", svg.height)];
      const steps = Math.ceil(Math.hypot(x2 - x1, y2 - y1) / 2);
      for (let n = 0; n < steps; n++, all++) {
        const x = x1 + ((x2 - x1) * n) / steps, y = y1 + ((y2 - y1) * n) / steps;
        if (words.some(({ box }) => x > box.left && x < box.right && y > box.top && y < box.bottom)) hidden++;
      }
    }
    if (hidden > all / 2) out.push(`${line.firstElementChild!.getAttribute("data-type")} line ${Math.round((100 * hidden) / all)}% under words`);
  }
  const dots = [...map.querySelectorAll<HTMLElement>(".lk-node")].map((n) => [parseFloat(n.style.left), parseFloat(n.style.top)]);
  for (const line of new Set([...map.querySelectorAll("line")].map((l) => l.parentElement!))) {
    const pieces = [...line.children].map((p) => ["x1", "y1", "x2", "y2"].map((name) => parseFloat(p.getAttribute(name)!)));
    const ends = [pieces[0].slice(0, 2), pieces[pieces.length - 1].slice(2)];
    for (const [left, top] of dots.filter(([x, y]) => !ends.some(([ex, ey]) => Math.hypot(ex - x, ey - y) < 0.01))) {
      for (const [x1, y1, x2, y2] of pieces) {
        const ax = ((x1 - left) * svg.width) / 100, ay = ((y1 - top) * svg.height) / 100, dx = ((x2 - x1) * svg.width) / 100, dy = ((y2 - y1) * svg.height) / 100;
        const t = Math.max(0, Math.min(1, -(ax * dx + ay * dy) / (dx * dx + dy * dy || 1)));
        if (Math.hypot(ax + t * dx, ay + t * dy) < 13.9) out.push(`${line.firstElementChild!.getAttribute("data-type")} line passes a dot at ${left}% ${top}%`);
      }
    }
  }
  return { out, words: words.length, lines: lines.length };
});

const noSideScroll = async (page: Page, width: number) => expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);

for (const width of [1200, 420]) {
  for (const [language, texts] of Object.entries(WORDS)) {
    test(`at ${width} with ${language} text the map's words stay apart and leave the picked lines to be seen`, async ({ page }) => {
      await open(page, width);
      await settle(page, "links_view", true, data(texts));
      const cards = page.locator("section.links .lk-card");
      await expect(cards.first()).toBeVisible();
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/s34-links-${width}-${language}-list.png` });
      const count = await cards.count();
      for (let n = 0; n < count; n++) {
        if (width === 420) await page.getByRole("tab", { name: "Suggestions" }).click();
        await cards.nth(n).click({ position: { x: 8, y: 8 } });
        if (width === 420) await page.getByRole("tab", { name: "Map" }).click();
        const seen = await wrong(page);
        expect(seen.words, "words are drawn").toBeGreaterThan(1);
        expect(seen.lines, "the picked card has a line").toBeGreaterThan(0);
        expect(seen.out, `card ${n + 1}`).toEqual([]);
        if (SHOTS && n === 0) await page.screenshot({ path: `${SHOTS}/s34-links-${width}-${language}-map.png` });
      }
      await noSideScroll(page, width);
    });
  }

  test(`at ${width} 200 items are shown as groups that do not meet`, async ({ page }) => {
    await open(page, width);
    const set = big();
    const start = Date.now();
    await settle(page, "links_view", true, set);
    if (width === 420) await page.getByRole("tab", { name: "Map" }).click();
    const groups = page.locator("section.links .lk-group");
    await expect(groups.first()).toBeVisible();
    console.log(`links: 200 items on screen at ${width} px in ${Date.now() - start} ms`);
    const boxes = await groups.evaluateAll((all) => all.map((g) => g.getBoundingClientRect().toJSON() as { left: number; right: number; top: number; bottom: number }));
    expect(boxes.length).toBe(4);
    boxes.forEach((a, i) => boxes.slice(i + 1).forEach((b) => expect(a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top).toBe(true)));
    await noSideScroll(page, width);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/s34-links-${width}-groups.png` });
  });
}

test("Open note goes to that note on the Notes page", async ({ page }) => {
  await open(page, 1200);
  await settle(page, "links_view", true, data(WORDS.english));
  await page.getByRole("button", { name: `Open note: ${WORDS.english[4]}` }).first().click();
  const bot = { agent: "default", label: "Default" };
  const item = { id: "note-i5", folder: "Project", title: WORDS.english[4], tags: [], size: 4, rev: "r1", shared: false, flagged: false, seenBy: [] };
  await settle(page, "note_list", true, { notes: [item], bots: [bot], bytes: 1, limit: 1000, truncated: false, accessUnsafe: false });
  await settle(page, "access_get", true, { bots: [bot], rules: [], accessUnsafe: false });
  await settle(page, "note_get", true, { ...item, body: "The body of the plan." });
  await settle(page, "note_backlinks", true, { linked: [], mentions: [] });
  await expect(page.locator("section.notes-pane .nv h2")).toHaveText(WORDS.english[4]);
});
