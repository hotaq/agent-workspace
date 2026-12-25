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
      if ([a.text, b.text].some((t) => t.startsWith("lk-w ")) && [a.text, b.text].some((t) => t.startsWith("lk-chip "))) continue; // below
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
  // a label never covers a painted line of words: the words' own box is wider than what it shows
  for (const chip of map.querySelectorAll<HTMLElement>(".lk-chip")) {
    const c = chip.getBoundingClientRect();
    const hit = words.find(({ r }) => Math.min(c.right, r.right) - Math.max(c.left, r.left) > 1 && Math.min(c.bottom, r.bottom) - Math.max(c.top, r.top) > 1);
    if (hit) out.push(`meet: ${chip.textContent} / ${hit.text}`);
  }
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

/** a run as Rust answers it: the items, and the cards with what each may do (`links/mod.rs` `offers`) */
const run = (items: unknown[], cards: object[]) => ({ engine: "codex", items, over: 0, otherEngine: 0, result: { at: Date.now(), read: items.length, items, cards, over: 0, otherEngine: 0, gone: [] } });
const card = (kind: string, refs: string[], why: string, offers: object = {}) => ({ kind, refs, why, draft: null, ...offers });

// suggestions inside All chats: the case from the first real run (1), and three memories that all disagree (2)
const SAME = ["Keep answers short. Skip the long introduction.", "ตอบสั้น ๆ ไม่ต้องเกริ่นนำยาว", "Write in British English.", "The team meeting is every Monday at 9:00.", "ประชุมทีมทุกวันอังคาร เวลา 10:00 น.", "The office is on Rama 4 Road.", "Version 1.4 is planned for October 2026.", "Invoices must be paid within 30 days."];
const SAME_NOTES: [string, string][] = [["Home", "Backup steps"], ["Home", "How I back up"], ["", "Reading list"], ["Work", "Office move"], ["Work", "Release log"], ["Work", "Invoice rules"]];
function same(which: 1 | 2, relatedFirst = true) {
  const texts = which === 1 ? SAME : SAME.map((t, n) => (n === 1 ? "ตอบให้ละเอียดทุกครั้ง พร้อมตัวอย่างและที่มาของข้อมูล" : n === 2 ? "Answer in two sentences at most." : t));
  const items = [...texts.map((t, n) => memory(`a${n + 1}`, t)), ...SAME_NOTES.map(([folder, title], n) => note(`n${n + 1}`, folder, title))];
  const others = [card("conflict", ["a4", "a5"], "Two times for the same meeting."), card("stale", ["a6", "n4"], "The note says the office moved.")];
  const back = card("duplicate", ["n1", "n2"], "The same steps twice.");
  if (which === 2) {
    const long = "One asks for short answers, the other for long ones.";
    return run(items, [card("conflict", ["a1", "a2"], long), card("duplicate", ["a1", "a3"], "Both ask for short answers."), card("conflict", ["a3", "a2"], long), ...others, back]);
  }
  const related = [card("related", ["a1", "a3"], ""), card("related", ["a2", "a3"], "")];
  const cards = [card("duplicate", ["a1", "a2"], "Both ask for short answers."), ...others, card("stale", ["a7", "n5"], "The note has a newer date."), card("conflict", ["a8", "n6"], "The note says 15 days."), back];
  return run(items, relatedFirst ? [...related, ...cards] : [...cards, ...related]);
}

/** related lines on screen that pass under a label */
const underLabels = (page: Page) => page.evaluate(() => {
  const chips = [...document.querySelectorAll(".lk-chip")].map((c) => c.getBoundingClientRect());
  return [...document.querySelectorAll<SVGPathElement>(".lk-threads path[data-type=related]:not([data-hide])")].filter((path) => {
    const from = path.ownerSVGElement!.getBoundingClientRect();
    for (let at = 0; at <= path.getTotalLength(); at += 3) {
      const { x, y } = path.getPointAtLength(at);
      if (chips.some((r) => x + from.x > r.left && x + from.x < r.right && y + from.y > r.top && y + from.y < r.bottom)) return true;
    }
    return false;
  }).map((path) => path.dataset.link);
});

for (const width of [1200, 420]) {
  for (const which of [1, 2] as const) {
    test(`at ${width} suggestions inside All chats (same=${which}) each have a line, or say which item is at the other end`, async ({ page }) => {
      await open(page, width);
      await settle(page, "links_view", true, same(which));
      await expect(stops(page)).toHaveCount(6);
      if (SHOTS) await page.screenshot({ path: `${SHOTS}/s34-links-${width}-same${which}.png` });
      expect(await wrong(page)).toEqual([]);
      expect(await underLabels(page)).toEqual([]);
      await noSideScroll(page, width);
      if (width !== 1200) return;
      const ends = page.locator("section.links .lk-chip[data-at]");
      if (which === 1) {
        await expect(page.locator("section.links .lk-threads path[data-type]:not([data-type=related], [data-hide])")).toHaveCount(6);
        await expect(ends).toHaveCount(0);
      } else {
        await expect(ends).not.toHaveCount(0);
        for (const label of await ends.allTextContents()) expect(label).toMatch(/^(Conflict|Duplicate) with “.+”$/);
      }
    });
  }
}

test("a related link costs no suggestion its line, whatever order the links come in", async ({ page }) => {
  const lines = async (relatedFirst: boolean) => {
    await open(page, 1200);
    await settle(page, "links_view", true, same(1, relatedFirst));
    await expect(stops(page)).toHaveCount(6);
    return page.evaluate(() => [...document.querySelectorAll<SVGPathElement>(".lk-threads path[data-type]:not([data-type=related])")].map((p) => `${p.dataset.link} ${p.getAttribute("d")} ${p.hasAttribute("data-hide")}`).sort());
  };
  const first = await lines(true);
  expect(await lines(false)).toEqual(first);
});

// between a bot and All chats, as `offers` answers each: only the bot's memory can be deleted, and only where all read the other
const CROSS = run(
  [
    memory("m1", "Answer in Thai, every time, even when the question is in English."),
    memory("b1", "Write code review comments in English so the whole team can read them.", { bot: "rev" }),
    memory("m2", "Use pnpm, never npm, in every project."),
    memory("b2", "ใช้ pnpm ทุกโปรเจกต์ ห้ามใช้ npm", { bot: "rev" }),
    memory("m3", "The team meeting is every Monday at 9:00."),
    memory("b3", "The team meeting moved to Tuesday at 10:00 from this week on.", { bot: "rev" }),
    memory("m4", "Send the weekly summary on Friday afternoon."),
    { ref: "m5", kind: "memory", scope: "all", note: { id: "mem-m5", text: "Send the weekly summary on Friday, with the numbers first.", outside: true } },
    memory("m6", "Invoices must be paid within 30 days."),
    note("n1", "Work", "Invoice rules: pay within 15 days"),
  ],
  [
    card("conflict", ["m1", "b1"], "One asks for Thai, the other for English.", { delete: ["b1"], open: "m1", note: "reads" }),
    card("duplicate", ["m2", "b2"], "Both say to use pnpm.", { delete: ["b2"], note: "keeps" }),
    card("stale", ["m3", "b3"], "The newer one says the meeting moved.", { open: "m3", note: "newer" }),
    card("duplicate", ["m4", "m5"], "Both are about the weekly summary.", { keep: ["m4", "m5"], edit: true, confirm: ["m5"] }),
    card("conflict", ["m6", "n1"], "The note says 15 days.", { delete: ["m6"], edit: true, confirm: ["m6"], loses: { bots: ["Default"], limited: false } }),
  ],
);

for (const width of [1200, 420]) {
  test(`at ${width} a bot against All chats: only the bot's memory has Delete, and a question shows both full texts`, async ({ page }) => {
    await open(page, width);
    await settle(page, "links_view", true, CROSS);
    await expect(stops(page)).toHaveCount(5);
    const slip = page.locator("section.links .lk-slip");
    const texts = (...refs: string[]) => refs.map((ref) => { const i = CROSS.items.find((x) => (x as { ref: string }).ref === ref) as { title?: string; text?: string; note?: { text: string } }; return i.note?.text ?? i.text!; });
    const shot = async (name: string) => {
      await noSideScroll(page, width);
      if (!SHOTS) return;
      await page.waitForTimeout(400);
      await page.screenshot({ path: `${SHOTS}/s34-links-${width}-${name}.png` });
    };
    expect(await wrong(page)).toEqual([]);
    await shot("cross-map");
    const openCard = (kind: string, text: string) => page.locator(`section.links .lk-chip[data-type="${kind}"]:not([tabindex])[aria-label*="${text.slice(0, 20)}"]`).click();

    for (const [kind, all, own, deletes] of [["conflict", "m1", "b1", 1], ["duplicate", "m2", "b2", 1], ["stale", "m3", "b3", 0]] as const) {
      await openCard(kind, texts(all)[0]);
      await expect(slip.locator(".lk-full")).toHaveText(texts(all, own));
      await expect(slip.locator(`[data-side="${own}"]`).getByRole("button", { name: /^Delete memory/ })).toHaveCount(deletes);
      await expect(slip.locator(`[data-side="${all}"]`).getByRole("button", { name: /^(Delete memory|Keep this one)/ })).toHaveCount(0);
      await shot(`cross-${kind}`);
      await page.keyboard.press("Escape");
      await expect(slip).toHaveCount(0);
    }

    for (const [kind, gone, kept, press] of [["duplicate", "m4", "m5", /^Keep this one.*numbers first/], ["conflict", "m6", "n1", /^Delete memory/]] as const) {
      await openCard(kind, texts(gone)[0]);
      await slip.getByRole("button", { name: press }).click();
      await expect(slip.getByRole("button", { name: "Cancel" })).toBeFocused();
      await expect(slip.locator(".lk-full")).toHaveText(texts(gone, kept));
      await shot(`ask-${kind === "duplicate" ? "tagged" : "note"}`);
      await page.keyboard.press("Escape"); // the question
      await page.keyboard.press("Escape"); // the card
      await expect(slip).toHaveCount(0);
    }
  });
}

// only a real engine refuses the focus on an inert bar; jsdom does not
for (const width of [1200, 420]) {
  for (const how of ["delete", "edit"] as const) {
    test(`at ${width} the focus is on Undo after ${how} from a confirm page`, async ({ page }) => {
      await open(page, width);
      const d = data(WORDS.english);
      const offers = how === "delete" ? { keep: ["i1", "i2"], confirm: ["i1"] } : { keep: ["i1", "i2"], edit: true };
      const run = { ...d, result: { ...d.result, cards: [{ ...d.result.cards[0], ...offers }] } };
      await settle(page, "links_view", true, run);
      await stops(page).click();
      const slip = page.locator(".lk-slip");
      if (how === "delete") {
        await slip.getByRole("button", { name: /^Keep this one/ }).first().click();
        await slip.getByRole("button", { name: /^Delete memory/ }).click();
      } else {
        await slip.getByRole("button", { name: "Edit both" }).click();
        await slip.locator("textarea").fill("Keep answers short");
        await slip.locator("select").selectOption("all");
        await slip.getByRole("button", { name: /^Save and/ }).click();
      }
      await settle(page, "links_change", true, { ...run, result: { ...run.result, cards: [] }, undo: { did: "deleted", stale: false, text: "x", pinLeft: false } });
      await expect(page.locator(".lk-done").getByRole("button", { name: "Undo" })).toBeFocused();
    });
  }
}

// only a real engine shows where the focus ends when its control goes away or is shut
for (const width of [1200, 420]) {
  const d = data(WORDS.english);
  const oneCard = { ...d, result: { ...d.result, cards: [{ ...d.result.cards[0], keep: ["i1", "i2"], confirm: ["i1"], edit: true }] } };
  const none = { ...d, result: { ...d.result, cards: [] } };
  const LINE = { did: "deleted", stale: false, text: "x", pinLeft: false };
  const tab = "section.links [role=tab][aria-selected=true]";

  const card = async (page: Page) => {
    await open(page, width);
    await settle(page, "links_view", true, oneCard);
    await stops(page).press("Enter");
    return page.locator("section.links .lk-slip");
  };
  /** a delete, then Undo pressed with the keyboard and refused: the read that follows is not here yet */
  const refusedUndo = async (page: Page, why: string) => {
    const slip = await card(page);
    await slip.getByRole("button", { name: /^Keep this one/ }).first().press("Enter");
    await slip.getByRole("button", { name: /^Delete memory/ }).press("Enter");
    await settle(page, "links_change", true, { ...none, undo: LINE });
    const undo = page.locator(".lk-done").getByRole("button", { name: "Undo" });
    await expect(undo).toBeFocused();
    await undo.press("Enter");
    await settle(page, "links_undo", false, { kind: "links_undo_changed", message: why });
  };

  for (const why of ["edited", "deleted", "bot"]) {
    test(`at ${width} the focus stays on the line when Undo can never be done: ${why}`, async ({ page }) => {
      await refusedUndo(page, why);
      await settle(page, "links_view", true, none);
      await expect(page.locator(".lk-done [role=alert]")).toBeVisible();
      await expect(page.locator(".lk-done button")).toHaveCount(0);
      await expect(page.locator(".lk-done")).toBeFocused();
    });
  }

  test(`at ${width} a reason taller than the card is shown from its start, under the card title`, async ({ page }) => {
    const long = "Answer in Thai, every time, even a question in English. ".repeat(40);
    const items = d.items.map((i) => (i.ref === "i2" ? memory("i2", long) : i));
    await open(page, width);
    await settle(page, "links_view", true, { ...oneCard, items, result: { ...oneCard.result, items } });
    await stops(page).press("Enter");
    const slip = page.locator("section.links .lk-slip");
    await slip.getByRole("button", { name: /^Keep this one/ }).first().press("Enter");
    await slip.getByRole("button", { name: /^Delete memory/ }).press("Enter");
    await settle(page, "links_change", false, { kind: "links_changed", message: "i2" });
    await expect(slip.getByRole("alert")).toContainText(long.trim());
    // the title is under the "Back to map" bar, and the first line of the reason is above the bottom edge
    await expect.poll(() => slip.evaluate((el) => {
      const box = (s: string) => el.querySelector(s)!.getBoundingClientRect();
      return box(".lk-ttl").top >= box(".lk-hd").bottom && box("[role=alert]").top + 24 <= Math.min(innerHeight, el.getBoundingClientRect().bottom);
    })).toBe(true);
  });

  test(`at ${width} a focus moved elsewhere before the read is left alone`, async ({ page }) => {
    await refusedUndo(page, "edited");
    await page.locator(tab).focus();
    await settle(page, "links_view", true, none);
    await expect(page.locator(".lk-done button")).toHaveCount(0);
    await expect(page.locator(tab)).toBeFocused();
  });

  test(`at ${width} the focus is not lost when the first read is tried again`, async ({ page }) => {
    await open(page, width);
    await settle(page, "links_view", false, { kind: "memory_unavailable", message: "x" });
    await page.locator("section.links .lk-msg button").press("Enter");
    await expect(page.locator("section.links .lk h2")).toBeFocused();
    await settle(page, "links_view", true, oneCard);
    await expect(page.locator(tab)).toBeFocused();
  });

  test(`at ${width} the focus is not lost when a card that needed a new yes is gone`, async ({ page }) => {
    const slip = await card(page);
    await slip.getByRole("button", { name: /^Keep this one/ }).first().press("Enter");
    await slip.getByRole("button", { name: /^Delete memory/ }).press("Enter");
    await settle(page, "links_change", false, { kind: "links_confirm", message: "i1" });
    await settle(page, "links_view", true, none);
    await expect(slip).toHaveCount(0);
    await expect(page.locator(tab)).toBeFocused();
  });

  test(`at ${width} the focus is not lost when a save finds an item gone and shuts Save`, async ({ page }) => {
    const slip = await card(page);
    await slip.getByRole("button", { name: "Edit both" }).press("Enter");
    await slip.locator("textarea").fill("Keep answers short");
    await slip.locator("select").selectOption("all");
    await slip.getByRole("button", { name: /^Save and/ }).press("Enter");
    await settle(page, "links_change", false, { kind: "links_deleted", message: "i1" });
    await expect(slip.getByRole("button", { name: /^Save and/ })).toBeDisabled();
    await expect(slip).toBeFocused();
  });

  test(`at ${width} the focus is not lost when the card of a gone item is closed and the read takes its label`, async ({ page }) => {
    const slip = await card(page);
    await slip.getByRole("button", { name: /^Keep this one/ }).nth(1).press("Enter");
    await settle(page, "links_change", false, { kind: "links_deleted", message: "i2" });
    await expect(slip).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(stops(page)).toBeFocused();
    await settle(page, "links_view", true, none);
    await expect(page.locator("section.links .lk-chip")).toHaveCount(0);
    await expect(page.locator(tab)).toBeFocused();
  });
}

test("the line in an opened pair stays clear of both texts, and the dashed ring of the word beside it", async ({ page }) => {
  await open(page, 1200);
  await settle(page, "links_view", true, CROSS);
  const slip = page.locator("section.links .lk-slip");
  const measure = () => slip.evaluate((el) => {
    const halves = [...el.querySelectorAll(".lk-half")].map((h) => h.getBoundingClientRect());
    const path = el.querySelector<SVGPathElement>(".lk-tie path")!;
    const line = path.getBoundingClientRect(), cap = parseFloat(getComputedStyle(path).strokeWidth) / 2;
    const words = [...el.querySelectorAll(".lk-kind .lk-mk")].map((mark, n) => {
      const word = document.createRange();
      word.selectNode(mark.nextSibling!);
      const left = word.getBoundingClientRect().left;
      // the ring is 2 px out and 1.5 px thick
      return { at: left - halves[n].left, ring: mark.hasAttribute("data-outside") ? left - mark.getBoundingClientRect().right - 3.5 : null };
    });
    return { clear: Math.min(line.left - cap - halves[0].right, halves[1].left - line.right - cap), words };
  });
  const check = async (name: string) => {
    const { clear, words } = await measure();
    expect(clear).toBeGreaterThanOrEqual(12);
    // no word of the map is left cut in two at the panel's edge
    expect(await page.evaluate(() => {
      const panel = document.querySelector(".lk-slip")!.getBoundingClientRect();
      return [...document.querySelectorAll<HTMLElement>(".lk-back :is(.lk-w, .lk-col h3 > span, .lk-dust small, .lk-chip)")].filter((el) => {
        const r = el.getBoundingClientRect();
        return getComputedStyle(el).visibility !== "hidden" && r.right > panel.left && r.left < panel.right && r.bottom > panel.top && r.top < panel.bottom;
      }).map((el) => el.textContent);
    })).toEqual([]);
    expect(words[0].at).toBeCloseTo(words[1].at, 0);
    for (const { ring } of words) if (ring !== null) expect(ring).toBeGreaterThanOrEqual(5);
    if (!SHOTS) return;
    await page.waitForTimeout(400);
    await page.screenshot({ path: `${SHOTS}/s34-links-1200-tie-${name}.png` });
  };
  for (const [kind, text, name] of [["duplicate", "Send the weekly", "duplicate"], ["conflict", "Answer in Thai", "conflict"], ["stale", "The team meeting", "stale"]]) {
    await page.locator(`section.links .lk-chip[data-type="${kind}"]:not([tabindex])[aria-label*="${text}"]`).click();
    await expect(slip.locator(".lk-tie")).toBeVisible();
    await check(name);
    if (name === "duplicate") {
      await slip.getByRole("button", { name: /^Keep this one.*numbers first/ }).click();
      await expect(slip.getByRole("button", { name: "Cancel" })).toBeFocused();
      await check("ask");
      await page.keyboard.press("Escape");
    }
    await page.keyboard.press("Escape");
    await expect(slip).toHaveCount(0);
  }
});

// PR 6: two notes. Who reads what comes from Rust; the data is a sample
const reader = (name: string, level: "always" | "relevant") => (name === "Default" ? ["codex", "claude"] : ["codex"]).map((engine) => ({ agent: name === "Default" ? "default" : name, name, engine, level }));
const NOTE_A = {
  id: "note-i5", title: WORDS.english[4], folder: "Project", tags: ["semester"], more: false,
  text: "Draft by Friday.\nSlides by Monday.\n\nEveryone checks their own part.", seenBy: [...reader("Study", "relevant"), ...reader("Default", "relevant")],
};
const NOTE_B = {
  id: "note-i6", title: WORDS.thai[5], folder: "Study", tags: ["exam", "semester"], more: true,
  text: "สอบวันจันทร์ที่ห้อง 201\nเอาบัตรนักศึกษาไปด้วย\u200b\nปิดมือถือก่อนเข้าห้อง", seenBy: [...reader("Study", "relevant"), ...reader("Code review", "always")],
};
const KEEP = { ticket: 7, gone: NOTE_B, kept: NOTE_A, links: 2, lost: reader("Code review", "always"), after: NOTE_A.seenBy, gained: [], unshare: false, text: null };
const TEXT = `${NOTE_A.text}\n${NOTE_B.text}`.replace("\u200b", "");
const SAVE = { ...KEEP, ticket: 8, text: TEXT, lost: NOTE_B.seenBy, after: [], unshare: true, kept: { ...NOTE_A, more: true } };

for (const width of [1200, 420]) {
  const d = data(WORDS.english);
  const items = d.items.map((i) => (i.ref === "i5" ? { ...i, title: NOTE_A.title, text: NOTE_A.text } : i.ref === "i6" ? { ...i, title: NOTE_B.title, text: NOTE_B.text } : i));
  const cards = [{ kind: "duplicate", refs: ["i5", "i6"], why: "Both are plans for the same week.", draft: null, keep: ["i5", "i6"], edit: true }, d.result.cards[0]];
  const two = { ...d, items, result: { ...d.result, items, cards } };
  const after = (did: "deleted" | "merged") => ({ ...two, result: { ...two.result, cards: [cards[1]] }, undo: { did, note: true, stale: false, text: NOTE_B.title, pinLeft: false } });
  const shot = async (page: Page, name: string) => {
    await noSideScroll(page, width);
    if (!SHOTS) return;
    await page.waitForTimeout(400);
    await page.screenshot({ path: `${SHOTS}/s34-pr6-${width}-${name}.png` });
  };
  const card = async (page: Page, shown = two) => {
    await open(page, width);
    await settle(page, "links_view", true, shown);
    await page.locator(`section.links .lk-chip[data-type="duplicate"]:not([tabindex])`).press("Enter");
    const slip = page.locator("section.links .lk-slip");
    await expect(slip).toBeFocused();
    return slip;
  };
  /** the second press comes later than a double press would */
  const meant = async (page: Page, button: ReturnType<Page["locator"]>) => {
    await page.waitForTimeout(450);
    await button.press("Enter");
  };

  test(`at ${width} Keep this one of two notes: the question, the delete and Undo, with the keyboard`, async ({ page }) => {
    const slip = await card(page);
    await shot(page, "card");
    const keep = slip.getByRole("button", { name: /^Keep this one…/ }).first();
    await keep.press("Enter");
    await settle(page, "links_note_view", true, KEEP);
    const cancel = slip.getByRole("button", { name: "Cancel" });
    await expect(cancel).toBeFocused();
    await expect(slip.locator(".lk-full")).toHaveCount(2);
    await expect(slip).toContainText("⟨U+200B⟩");
    await shot(page, "keep");
    await page.keyboard.press("Escape");
    await expect(keep).toBeFocused();
    await keep.press("Enter");
    await settle(page, "links_note_view", true, KEEP);
    await expect(cancel).toBeFocused();
    // Enter held down or pressed twice does not delete
    const yes = slip.getByRole("button", { name: "Delete note" });
    await yes.press("Enter");
    await expect(yes).toBeVisible();
    await meant(page, yes);
    await settle(page, "links_note_apply", true, after("deleted"));
    const undo = page.locator(".lk-done").getByRole("button", { name: "Undo" });
    await expect(undo).toBeFocused();
    await expect(slip).toHaveCount(0);
    await shot(page, "deleted");
    await undo.press("Enter");
    await settle(page, "links_undo", true, two);
    await expect(page.locator(`section.links .lk-chip[data-type="duplicate"]:not([tabindex])`)).toBeFocused();
    await shot(page, "undone");
  });

  test(`at ${width} Edit both into one note: the field, the question, a refusal, with the keyboard`, async ({ page }) => {
    const slip = await card(page);
    const edit = slip.getByRole("button", { name: "Edit both into one note" });
    await edit.press("Enter");
    await settle(page, "links_note_start", true, { kept: "i5", widens: true, into: NOTE_A, from: NOTE_B, gained: reader("Default", "relevant") });
    const field = slip.locator("textarea");
    await expect(field).toBeFocused();
    await expect(slip.locator("select")).toHaveValue("not");
    await field.fill(TEXT);
    await shot(page, "edit");
    await page.keyboard.press("Escape");
    await expect(slip.getByRole("button", { name: "Keep editing" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(field).toBeFocused();
    const save = slip.getByRole("button", { name: "Save…" });
    await save.press("Enter");
    await settle(page, "links_note_view", true, SAVE);
    await expect(slip.getByRole("button", { name: "Cancel" })).toBeFocused();
    await expect(slip.getByRole("heading")).toBeInViewport({ ratio: 1 });
    await shot(page, "confirm");
    await page.keyboard.press("Escape");
    await expect(save).toBeFocused();
    await expect(field).toHaveValue(TEXT);
    await expect(save).toBeInViewport();
    await save.press("Enter");
    await settle(page, "links_note_view", true, SAVE);
    await meant(page, slip.getByRole("button", { name: "Save and delete" }));
    await settle(page, "links_note_apply", false, { kind: "links_moved", message: "i5" });
    await expect(slip.getByRole("button", { name: "Copy text" })).toBeFocused();
    await expect(field).toHaveValue(TEXT);
    await expect(slip.getByRole("alert")).toBeInViewport({ ratio: 1 });
    await shot(page, "refused");
    await page.keyboard.press("Escape");
    await expect(slip.getByRole("button", { name: "Keep editing" })).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(slip.getByRole("button", { name: "Copy text" })).toBeFocused();
    await slip.getByRole("button", { name: "Close" }).press("Enter");
    await slip.getByRole("button", { name: "Discard" }).press("Enter");
    await expect(field).toHaveCount(0);
    await expect(slip).toBeFocused();
    await page.keyboard.press("Escape");
    await expect(slip).toHaveCount(0);
  });

  test(`at ${width} a refusal for unsaved text keeps the card and its button`, async ({ page }) => {
    const slip = await card(page);
    const keep = slip.getByRole("button", { name: /^Keep this one…/ }).first();
    await keep.press("Enter");
    await settle(page, "links_note_view", false, { kind: "links_unsaved", message: "i6" });
    await expect(slip.getByRole("alert")).toContainText("unsaved changes");
    await expect(keep).toBeFocused();
    await shot(page, "unsaved");
  });

  // a card taller than the window: what a press brings is scrolled to, not left above or under the edge
  const lines = Array.from({ length: 40 }, (_, n) => `Step ${n + 1}: copy the folder and wait until it ends.`).join("\n");
  const tall = items.map((i) => (i.ref === "i5" || i.ref === "i6" ? { ...i, text: lines } : i));
  const long = { ...two, items: tall, result: { ...two.result, items: tall } };

  /** in view is not enough: the sheet's "Back to map" bar stays at its top, over what is scrolled there */
  const underBar = (slip: ReturnType<Page["locator"]>) => slip.evaluate((el) =>
    [...el.querySelectorAll(".lk-ttl, [role=alert]")].some((at) => at.getBoundingClientRect().top < el.querySelector(".lk-hd")!.getBoundingClientRect().bottom));

  test(`at ${width} the reason a long card was refused is on screen`, async ({ page }) => {
    const slip = await card(page, long);
    const keep = slip.getByRole("button", { name: /^Keep this one…/ }).last();
    await keep.press("Enter");
    await settle(page, "links_note_view", false, { kind: "links_unsaved", message: "i6" });
    await expect(slip.getByRole("alert")).toBeInViewport({ ratio: 1 });
    expect(await underBar(slip)).toBe(false);
    // the same refusal again is brought into view again
    await keep.press("Enter");
    await settle(page, "links_note_view", false, { kind: "links_unsaved", message: "i6" });
    await expect(slip.getByRole("alert")).toBeInViewport({ ratio: 1 });
    expect(await underBar(slip)).toBe(false);
    await keep.press("Enter");
    await settle(page, "links_note_view", true, { ...KEEP, gone: { ...NOTE_B, text: lines }, kept: { ...NOTE_A, text: lines } });
    await meant(page, slip.getByRole("button", { name: "Delete note" }));
    await settle(page, "links_note_apply", false, { kind: "links_changed", message: "i6" });
    await expect(slip.getByRole("button", { name: "Delete note" })).toHaveCount(0);
    await expect(slip.getByRole("alert")).toBeInViewport({ ratio: 1 });
    expect(await underBar(slip)).toBe(false);
    await shot(page, "refused-long");
  });

  test(`at ${width} "Discard your text?" under a long form is on screen`, async ({ page }) => {
    const slip = await card(page, long);
    await slip.getByRole("button", { name: "Edit both into one note" }).press("Enter");
    const into = { ...NOTE_A, text: lines }, from = { ...NOTE_B, text: lines };
    await settle(page, "links_note_start", true, { kept: "i5", widens: false, into, from, gained: [] });
    await slip.locator("textarea").fill(`${lines}\nand once more`);
    await slip.getByRole("button", { name: "Save…" }).press("Enter");
    await settle(page, "links_note_view", false, { kind: "links_moved", message: "i5" });
    await expect(slip.getByRole("alert")).toBeInViewport({ ratio: 1 });
    await page.keyboard.press("Escape");
    await expect(slip.getByRole("button", { name: "Keep editing" })).toBeFocused();
    await expect(slip.getByRole("button", { name: "Keep editing" })).toBeInViewport({ ratio: 1 });
    await expect(slip.locator(".lk-discard")).toBeInViewport({ ratio: 1 });
    // the question stands out from the grey lines at the foot
    const look = (at: ReturnType<Page["locator"]>) => at.evaluate((el) => [getComputedStyle(el).color, getComputedStyle(el).fontWeight]);
    expect(await look(slip.locator(".lk-discard"))).toEqual(await look(slip.locator(".lk-ttl h3")));
    await shot(page, "discard-long");
  });

  test(`at ${width} Tab does not reach what is dimmed behind the card`, async ({ page }) => {
    const slip = await card(page);
    const header = page.locator("section.links > header");
    await expect(header).toHaveJSProperty("inert", width === 420);
    if (width === 420) {
      for (let n = 0; n < 12; n++) {
        await page.keyboard.press("Tab");
        expect(await page.evaluate(() => !!document.activeElement?.closest("section.links > header, .lk-back, .lk-head"))).toBe(false);
      }
    }
    await slip.focus();
    await page.keyboard.press("Escape");
    await expect(header).toHaveJSProperty("inert", false);
  });
}
