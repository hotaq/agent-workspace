// S34: the Links map in the real built page (WebKit) with a fake Tauri, at 1200 and 420 px, with Thai and with English
// text: words and labels never meet, a label opens both full texts, and 200 items draw and scroll. Sample data only.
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

/** 200 items over 4 places, with as many links as a run may return: 30 to decide and 120 related */
function big(t: string[]) {
  const long = (n: number) => `${n} ${t[n % t.length]}`;
  const items = Array.from({ length: 200 }, (_, n) =>
    n % 2 ? note(`i${n + 1}`, n % 4 === 1 ? "Study" : "Work", long(n + 1)) : memory(`i${n + 1}`, long(n + 1), n % 4 ? { bot: "rev" } : "all"));
  const ref = (n: number) => `i${(n % 200) + 1}`;
  const cards = [
    ...Array.from({ length: 30 }, (_, n) => ({ kind: n < 3 ? "conflict" : n < 17 ? "duplicate" : n < 26 ? "stale" : "idea", refs: [ref(n * 13), ref(n * 13 + 5)], why: "Both are about the same work", draft: n < 26 ? null : `Draft ${n}` })),
    ...Array.from({ length: 120 }, (_, n) => ({ kind: "related", refs: [ref(n), ref(n * 7 + 3)], why: "", draft: null })),
  ];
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

/** What is wrong with the map as drawn: words or labels that meet, or that stick out of the map */
const wrong = (page: Page) => page.evaluate(() => {
  const map = document.querySelector(".lk-map")!;
  const boxes = [...map.querySelectorAll<HTMLElement>(".lk-it > span, .lk-col h3, .lk-chip")]
    .map((el) => ({ text: `${el.className || el.tagName} ${el.textContent}`, box: el.getBoundingClientRect() }));
  const edge = map.getBoundingClientRect();
  const out: string[] = [];
  boxes.forEach((a, i) => {
    if (a.box.left < edge.left - 1 || a.box.right > edge.right + 1) out.push(`outside the map: ${a.text}`);
    for (const b of boxes.slice(i + 1)) {
      if (Math.min(a.box.right, b.box.right) - Math.max(a.box.left, b.box.left) > 1 && Math.min(a.box.bottom, b.box.bottom) - Math.max(a.box.top, b.box.top) > 1) out.push(`meet: ${a.text} / ${b.text}`);
    }
  });
  return out;
});

const noSideScroll = async (page: Page, width: number) => expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);

for (const width of [1200, 420]) {
  for (const [language, texts] of Object.entries(WORDS)) {
    test(`at ${width} with ${language} text words and labels stay apart, and each label opens both full texts`, async ({ page }) => {
      await open(page, width);
      await settle(page, "links_view", true, data(texts));
      const chips = page.locator("section.links .lk-chip");
      await expect(chips).toHaveCount(4);
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/s34-links-${width}-${language}-map.png` });
      expect(await wrong(page)).toEqual([]);
      await noSideScroll(page, width);
      const slip = page.locator("section.links .lk-slip");
      for (let n = 0; n < 4; n++) {
        const chip = chips.nth(n), name = (await chip.getAttribute("aria-label"))!;
        await chip.click(); // fails if something lies over the label
        await expect(slip).toBeFocused();
        const full = await slip.locator(".lk-full").allTextContents();
        for (const words of name.slice(name.indexOf(": ") + 2).split(" · ")) expect(full, name).toContain(words);
        const box = (await slip.boundingBox())!;
        expect(box.x).toBeGreaterThanOrEqual(0);
        expect(box.x + box.width).toBeLessThanOrEqual(width);
        await expect(slip.locator("h3")).toBeInViewport();
        await noSideScroll(page, width);
        if (SHOTS) await page.screenshot({ path: `${SHOTS}/s34-links-${width}-${language}-open-${n + 1}.png` });
        await page.keyboard.press("Escape");
        await expect(slip).toHaveCount(0);
        await expect(chip).toBeFocused();
      }
    });
  }

  test(`at ${width} 200 items are all there with their words, and the map draws and scrolls`, async ({ page }) => {
    await open(page, width);
    const set = big(WORDS.english);
    const start = Date.now();
    await settle(page, "links_view", true, set);
    await expect(page.locator("section.links .lk-chip")).toHaveCount(30);
    console.log(`links: 200 items on screen at ${width} px in ${Date.now() - start} ms`);
    await expect(page.locator("section.links .lk-it")).toHaveCount(204); // with the four drafts
    expect(await wrong(page)).toEqual([]);
    await noSideScroll(page, width);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/s34-links-${width}-200.png` });
    // one step down each frame, over the whole map: how far apart the frames came (printed, a shared runner is no judge)
    const frames = await page.evaluate(() => new Promise<{ gaps: number[]; height: number }>((done) => {
      const main = document.querySelector("section.links main")!;
      const gaps: number[] = [];
      let last = performance.now();
      const step = (now: number) => {
        gaps.push(now - last);
        last = now;
        if (main.scrollTop + main.clientHeight >= main.scrollHeight - 1 || gaps.length > 600) return done({ gaps: gaps.slice(1), height: main.scrollHeight });
        main.scrollTop += 60;
        requestAnimationFrame(step);
      };
      requestAnimationFrame(step);
    }));
    const sorted = [...frames.gaps].sort((a, b) => a - b), at = (share: number) => Math.round(sorted[Math.floor((sorted.length - 1) * share)]);
    console.log(`links: scroll at ${width} px, ${frames.height} px high, ${sorted.length} frames: median ${at(0.5)} ms, 95% ${at(0.95)} ms, worst ${at(1)} ms`);
    expect(sorted.length).toBeGreaterThan(10);
  });
}

test("Open note goes to that note on the Notes page", async ({ page }) => {
  await open(page, 1200);
  await settle(page, "links_view", true, data(WORDS.english));
  await page.locator('section.links .lk-chip[data-type="stale"]').click(); // the pair with that note
  await page.getByRole("button", { name: `Open note: ${WORDS.english[4]}` }).click();
  const bot = { agent: "default", label: "Default" };
  const item = { id: "note-i5", folder: "Project", title: WORDS.english[4], tags: [], size: 4, rev: "r1", shared: false, flagged: false, seenBy: [] };
  await settle(page, "note_list", true, { notes: [item], bots: [bot], bytes: 1, limit: 1000, truncated: false, accessUnsafe: false });
  await settle(page, "access_get", true, { bots: [bot], rules: [], accessUnsafe: false });
  await settle(page, "note_get", true, { ...item, body: "The body of the plan." });
  await settle(page, "note_backlinks", true, { linked: [], mentions: [] });
  await expect(page.locator("section.notes-pane .nv h2")).toHaveText(WORDS.english[4]);
});
