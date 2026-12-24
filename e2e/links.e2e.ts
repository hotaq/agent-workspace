// S34: the Links map in the real built page (WebKit) with a fake Tauri, at 1200 and 420 px, with Thai and with English
// text: words, labels and lines never meet at 4, 18 and 200 items, a label opens both full texts, pointing lights without
// moving anything, nothing moves on a filter or a dismiss, and 200 items draw and scroll. Sample data only.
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
  return { engine: "codex", items, over: 0, otherEngine: 0, result: { at: Date.now(), read: items.length, items, cards, over: 0, otherEngine: 0, gone: [] } };
}

/** the first 4 of them: two pairs, so that every line is a short one */
function few(t: string[]) {
  const all = data(t), items = all.items.slice(0, 4);
  return { ...all, items, result: { ...all.result, read: 4, items, cards: all.result.cards.slice(0, 2) } };
}

/** 18 items with more long lines than are drawn at rest, so that they are named at their ends */
function some(t: string[]) {
  const items = Array.from({ length: 18 }, (_, n) =>
    n % 3 === 2 ? note(`i${n + 1}`, "Study", t[n % t.length]) : memory(`i${n + 1}`, t[n % t.length], n % 3 ? { bot: "rev" } : "all"));
  const card = (kind: string, ...refs: number[]) => ({ kind, refs: refs.map((n) => `i${n}`), why: t[8], draft: kind === "idea" ? t[8] : null });
  const cards = [card("conflict", 1, 2), card("conflict", 4, 8), card("duplicate", 7, 3), card("stale", 10, 6), card("duplicate", 13, 17), card("idea", 9, 12), card("related", 5, 15)];
  return { engine: "codex", items, over: 0, otherEngine: 0, result: { at: Date.now(), read: items.length, items, cards, over: 0, otherEngine: 0, gone: [] } };
}

/** 200 items over 4 places, with as many cards as a run may return: 30, all to decide */
function big(t: string[]) {
  const long = (n: number) => `${n} ${t[n % t.length]}`;
  const items = Array.from({ length: 200 }, (_, n) =>
    n % 2 ? note(`i${n + 1}`, n % 4 === 1 ? "Study" : "Work", long(n + 1)) : memory(`i${n + 1}`, long(n + 1), n % 4 ? { bot: "rev" } : "all"));
  const ref = (n: number) => `i${(n % 200) + 1}`;
  const cards = [
    ...Array.from({ length: 30 }, (_, n) => ({ kind: n < 3 ? "conflict" : n < 17 ? "duplicate" : n < 26 ? "stale" : "idea", refs: [ref(n * 13), ref(n * 13 + 5)], why: "Both are about the same work", draft: n < 26 ? null : `Draft ${n}` })),
  ];
  return { engine: "codex", items, over: 40, otherEngine: 0, result: { at: Date.now(), read: items.length, items, cards, over: 40, otherEngine: 0, gone: [] } };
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

/** What is wrong with the map as drawn: words or labels that meet or stick out of the map, and lines over words */
const wrong = (page: Page) => page.evaluate(() => {
  const map = document.querySelector(".lk-map")!;
  const boxes = [...map.querySelectorAll<HTMLElement>(".lk-w, .lk-col h3 > span, .lk-dust small, .lk-chip")]
    .map((el) => ({ text: `${el.className || el.tagName} ${el.textContent}`, box: el.getBoundingClientRect() }));
  const edge = map.getBoundingClientRect();
  const out: string[] = [];
  boxes.forEach((a, i) => {
    if (a.box.left < edge.left - 1 || a.box.right > edge.right + 1) out.push(`outside the map: ${a.text}`);
    for (const b of boxes.slice(i + 1)) {
      if (Math.min(a.box.right, b.box.right) - Math.max(a.box.left, b.box.left) > 1 && Math.min(a.box.bottom, b.box.bottom) - Math.max(a.box.top, b.box.top) > 1) out.push(`meet: ${a.text} / ${b.text}`);
    }
  });
  // the words as painted, line by line, cut to what their box shows
  const words = [...map.querySelectorAll<HTMLElement>(".lk-w, .lk-col h3 > span, .lk-dust small")].flatMap((el) => {
    const range = document.createRange();
    range.selectNodeContents(el);
    const box = el.getBoundingClientRect();
    return [...range.getClientRects()].filter((r) => r.top < box.bottom - 1).map((r) => ({ r, text: el.textContent }));
  });
  // the lines that show only while lit must be clear of words too
  for (const path of map.querySelectorAll<SVGPathElement>(".lk-threads path[data-type]")) {
    const from = path.ownerSVGElement!.getBoundingClientRect(), length = path.getTotalLength();
    for (let at = 0; at <= length; at += 3) {
      const point = path.getPointAtLength(at), x = point.x + from.x, y = point.y + from.y;
      const hit = words.find(({ r }) => x > r.left + 1 && x < r.right - 1 && y > r.top + 1 && y < r.bottom - 1);
      if (hit) { out.push(`line ${path.dataset.link} over: ${hit.text}`); break; }
    }
  }
  return out;
});

/** one per suggestion: of its two labels, the one the keyboard stops at */
const stops = (page: Page) => page.locator("section.links .lk-chip:not([tabindex])");
const places = (page: Page) => page.evaluate(() => [...document.querySelectorAll<HTMLElement>(".lk-it, .lk-chip, .lk-threads path")]
  .map((el) => el.getAttribute("d") ?? `${el.textContent} ${el.offsetLeft},${el.offsetTop}`));

const noSideScroll = async (page: Page, width: number) => expect(await page.evaluate(() => document.documentElement.scrollWidth)).toBeLessThanOrEqual(width);

for (const width of [1200, 420]) {
  for (const [language, texts] of Object.entries(WORDS)) {
    test(`at ${width} with ${language} text words and labels stay apart, and each label opens both full texts`, async ({ page }) => {
      await open(page, width);
      await settle(page, "links_view", true, data(texts));
      const chips = stops(page);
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
        expect(name.slice(name.indexOf(": ") + 2)).toBe(name.startsWith("Idea") ? full[0] : full.join(" and "));
        const box = (await slip.boundingBox())!;
        expect(box.x).toBeGreaterThanOrEqual(0);
        expect(box.x + box.width).toBeLessThanOrEqual(width);
        await expect(slip.locator("h3")).toBeInViewport();
        await noSideScroll(page, width);
        if (SHOTS) {
          await page.waitForTimeout(400); // the two texts travel for 0.3 s: taken before that, both pages show at once
          await page.screenshot({ path: `${SHOTS}/s34-links-${width}-${language}-open-${n + 1}.png` });
        }
        await page.keyboard.press("Escape");
        await expect(slip).toHaveCount(0);
        await expect(chip).toBeFocused();
      }
    });
  }

  for (const [items, set, suggestions] of [[4, few, 2], [18, some, 6]] as const) {
    test(`at ${width} with ${items} items words and labels stay apart, and pointing lights without moving anything`, async ({ page }) => {
      await open(page, width);
      await settle(page, "links_view", true, set(WORDS.thai));
      await expect(stops(page)).toHaveCount(suggestions);
      expect(await wrong(page)).toEqual([]);
      await noSideScroll(page, width);
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/s34-links-${width}-${items}.png` });
      const before = await places(page);
      await stops(page).first().hover();
      await expect(page.locator("section.links .lk-back[data-lit]")).toHaveCount(1);
      await expect(page.locator("section.links .lk-it[data-on]")).toHaveCount(2);
      expect(await places(page)).toEqual(before);
      if (SHOTS) {
        await page.waitForTimeout(400); // the others fade first
        await page.screenshot({ path: `${SHOTS}/s34-links-${width}-${items}-lit.png` });
      }
    });
  }

  test(`at ${width} 200 items are all there with their words, and the map draws and scrolls`, async ({ page }) => {
    await open(page, width);
    const set = big(WORDS.english);
    const start = Date.now();
    await settle(page, "links_view", true, set);
    await expect(stops(page)).toHaveCount(30);
    console.log(`links: 200 items on screen at ${width} px in ${Date.now() - start} ms`);
    // an item with a link shows its words, the rest are dots; four drafts besides
    const linked = new Set(set.result.cards.flatMap((c) => c.refs)).size;
    await expect(page.locator("section.links .lk-it")).toHaveCount(linked + 4);
    const dots = await page.locator("section.links .lk-dust small").allTextContents();
    expect(dots.reduce((sum, d) => sum + parseInt(d, 10), 0)).toBe(200 - linked);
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

for (const width of [1200, 420]) {
  test(`at ${width} a filter, Dismiss and Undo move no item`, async ({ page }) => {
    await open(page, width);
    await settle(page, "links_view", true, data(WORDS.english));
    await expect(stops(page)).toHaveCount(4);
    const items = () => page.evaluate(() => [...document.querySelectorAll<HTMLElement>(".lk-it")].map((el) => `${el.dataset.ref} ${el.offsetLeft},${el.offsetTop}`));
    const before = await items();
    await page.locator("section.links [role=tab]", { hasText: "Conflict" }).click();
    await expect(stops(page)).toHaveCount(1);
    expect(await items()).toEqual(before);
    await stops(page).click();
    await page.getByRole("button", { name: "Dismiss, keep both" }).click();
    await expect(page.getByRole("button", { name: "Undo" })).toBeFocused();
    expect(await items()).toEqual(before);
    if (SHOTS) await page.screenshot({ path: `${SHOTS}/s34-links-${width}-dismissed.png` });
    await page.getByRole("button", { name: "Undo" }).click();
    await expect(stops(page)).toBeFocused();
    expect(await items()).toEqual(before);
  });
}

for (const [kind, left] of [["links_failed", 8], ["links_few", 2]] as const) {
  test(`Escape leaves the page after a run ends in ${kind}`, async ({ page }) => {
    await open(page, 1200);
    const all = data(WORDS.english);
    await settle(page, "links_view", true, all);
    await page.locator("section.links .lk-find").press("Enter");
    await settle(page, "links_run", false, { kind, message: "x" });
    await settle(page, "links_view", true, { ...all, items: all.items.slice(0, left) });
    await expect(page.getByRole("alert")).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator("section.links")).toHaveCount(0);
  });
}

test("Open note goes to that note on the Notes page", async ({ page }) => {
  await open(page, 1200);
  await settle(page, "links_view", true, data(WORDS.english));
  await page.locator('section.links .lk-chip[data-type="stale"]:not([tabindex])').click(); // the pair with that note
  await page.getByRole("button", { name: `Open note: ${WORDS.english[4]}` }).click();
  const bot = { agent: "default", label: "Default" };
  const item = { id: "note-i5", folder: "Project", title: WORDS.english[4], tags: [], size: 4, rev: "r1", shared: false, flagged: false, seenBy: [] };
  await settle(page, "note_list", true, { notes: [item], bots: [bot], bytes: 1, limit: 1000, truncated: false, accessUnsafe: false });
  await settle(page, "access_get", true, { bots: [bot], rules: [], accessUnsafe: false });
  await settle(page, "note_get", true, { ...item, body: "The body of the plan." });
  await settle(page, "note_backlinks", true, { linked: [], mentions: [] });
  await expect(page.locator("section.notes-pane .nv h2")).toHaveText(WORDS.english[4]);
});
