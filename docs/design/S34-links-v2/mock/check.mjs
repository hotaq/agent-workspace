// Checks the map in WebKit, in about 20 seconds. From the repo root: node docs/design/S34-links-v2/mock/check.mjs
// 1. words, labels and lines never meet, also with 60 made-up sets of links (sizes, long Thai, long names, 4 widths)  2. the same data gives the same map
// 3. every state draws, nothing scrolls sideways, touch targets  4. one pair lights up; keyboard, focus, Escape, reduced motion
import { webkit } from "playwright";
const page0 = new URL("index.html", import.meta.url).href, bad = [];
const DATA = ["n=4", "same=1", "same=2", "n=18", "n=200", "long=1", "n=200&long=1", "only=all", "only=all&long=1", "s=fewnow", "cross=con", "cross=old&long=1", "beside=1", "tab=dup", "bot=tut&scope=note"];
const STATES = ["never", "few&n=3", "fewnow&pressed=1", "running", "none", "review", "dismissed", "changed", "error", "errorfirst", "codex", "unread", "reread", "left", "over", "dropped"].map((s) => `s=${s}`);
const PANELS = ["open=exam", "open=pack", "open=plan", "open=exam&part=1", "open=plan&part=1", "open=exam&step=ask&pick=a6", "open=train&beside=1&step=ask", "open=train&beside=1&step=ask&loses=unknown&moved=shown", "open=test&step=edit", "open=node&step=edit", "open=plan&step=edit", "open=node&step=lost", "open=cross&cross=con", "open=cross&cross=dup", "open=cross&cross=old", "open=cross&cross=new", "open=cross&cross=web", "open=exam&long=1", "after=1", "after=edited", "after=full", "after=bot", "after=bot&earlier=1"];

/** in the page: every pair of things that must not touch */
function meet() {
  const out = [], R = (el) => el.getBoundingClientRect(), hit = (a, b, m = 0) => a.left < b.right - m && b.left < a.right - m && a.top < b.bottom - m && b.top < a.bottom - m;
  const range = document.createRange(), text = [];
  for (const el of document.querySelectorAll(".it, .cols h3, .dust small")) {
    const w = el.querySelector(".w") ?? el.querySelector("span") ?? el, box = R(w); range.selectNodeContents(w);
    // each line of text by itself, cut to what is shown
    const lines = [...range.getClientRects()].filter((r) => r.top < box.bottom - 4).map((r) => ({ left: r.left, right: Math.min(r.right, box.right), top: r.top + 3, bottom: Math.min(r.bottom, box.bottom) - 3 }));
    text.push({ el, id: el.dataset.id, name: el.textContent.slice(0, 20), lines, box });
  }
  text.forEach((a, i) => text.slice(i + 1).forEach((b) => hit(a.box, b.box, 1) && out.push(`words meet: ${a.name} / ${b.name}`)));
  const chips = [...document.querySelectorAll(".chip")];
  chips.forEach((c, i) => { chips.slice(i + 1).forEach((d) => hit(R(c), R(d)) && out.push(`chips meet: ${c.textContent} / ${d.textContent}`)); text.forEach((t) => t.lines.some((l) => hit(R(c), l)) && out.push(`chip on words: ${c.textContent} / ${t.name}`)); });
  // a label at an end is whole, and inside the room its text made for it
  for (const c of chips) if (c.matches(".end")) { const s = R(document.querySelector(`.it[data-id="${c.dataset.at}"] .slot[data-e="${c.dataset.id}"]`)), r = R(c); if ([...c.children].flatMap((x) => [...x.getClientRects()]).some((x) => x.left < r.left || x.right > r.right || x.top < r.top || x.bottom > r.bottom) || r.top < s.top - 0.5 || r.bottom > s.bottom + 0.5) out.push(`label is cut: ${c.textContent}`); }
  const svg = document.querySelector(".threads"); if (!svg) return out;
  const o = R(svg);
  for (const p of svg.querySelectorAll("path")) {
    const len = p.getTotalLength(), on = new Set();
    for (let d = 0; d <= len; d += 3) { const q = p.getPointAtLength(d), x = q.x + o.left, y = q.y + o.top; for (const t of text) if (t.lines.some((l) => x > l.left && x < l.right && y > l.top && y < l.bottom)) on.add(t.name); }
    const over = new Set();
    if (!p.matches(".hit, .hide")) for (let d = 0; d <= len; d += 3) { const q = p.getPointAtLength(d), x = q.x + o.left, y = q.y + o.top; for (const c of chips) { const r = R(c); if (c.dataset.id !== p.dataset.e && x > r.left && x < r.right && y > r.top && y < r.bottom) over.add(c.dataset.id); } }
    if (over.size) out.push(`label on another line: ${[...over].join(", ")} / ${p.dataset.e}`);
    if (on.size) out.push(`line on words: ${p.dataset.e} / ${[...on].join(", ")}`);
  }
  return out;
}
const wide = () => { const b = document.querySelector(".body"), s = document.querySelector(".slip"); return [b.scrollWidth > b.clientWidth && "page scrolls sideways", s && s.scrollWidth > s.clientWidth && "panel scrolls sideways"].filter(Boolean); };
const small = (min) => [...document.querySelectorAll("button, select, textarea")].filter((b) => !b.closest("[inert]")).filter((b) => { const r = b.getBoundingClientRect(), a = getComputedStyle(b, "::after"), y = a.content !== "none" ? -2 * parseFloat(a.top || 0) : 0; return r.height + y < min - 0.5; }).map((b) => `small target: ${b.textContent.slice(0, 20)}`);

const browser = await webkit.launch(), t0 = Date.now(); let n = 0;
const open = async (p, q) => { await p.goto(`${page0}?${q}`); await p.evaluate(() => document.fonts.ready.then(() => new Promise(requestAnimationFrame))); n++; };
const note = (where, list) => list.forEach((x) => bad.push(`${where}: ${x}`));
await Promise.all([1200, 1000, 700, 420].map(async (w) => {
  const p = await browser.newPage({ viewport: { width: w, height: 800 } }); let at = "";
  p.on("pageerror", (e) => bad.push(`${at}: page error ${e.message}`));
  for (const q of [...DATA, ...STATES, ...PANELS]) {
    at = `${w} ${q}`; await open(p, q);
    if (!q.startsWith("open")) note(at, await p.evaluate(meet));
    note(at, await p.evaluate(wide)); note(at, await p.evaluate(small, w <= 640 ? 44 : 32));
  }
  for (const q of ["n=18", "n=200"]) { const d = []; for (const _ of [1, 2]) { await open(p, q); d.push(await p.evaluate(() => document.querySelector(".threads").innerHTML + document.querySelector(".chips").innerHTML)); } if (d[0] !== d[1]) bad.push(`${w} ${q}: not the same twice`); }
  // one pair lights up from its label, either text or its line; the rest steps back
  const lit = () => p.evaluate(() => (document.querySelector(".back.lit") ? [...document.querySelectorAll(".it.on")].map((i) => i.dataset.id).sort().join(" ") : "none"));
  const same = (what, got, wanted) => got === wanted || bad.push(`${w} light, ${what}: ${got}, not ${wanted}`);
  await open(p, "n=200"); same("at rest", await lit(), "none");
  await p.locator('.chip[data-id="z11"]:not([tabindex="-1"])').focus(); same("label in focus", await lit(), "z110 z111");
  await p.locator('.it[data-id="z111"] button').focus(); same("item in focus", await lit(), "z110 z111");
  await p.evaluate(() => document.activeElement.blur()); await p.locator('.it[data-id="a3"] .w').hover(); same("pointer on an item", await lit(), "a3 a6 n1");
  await p.locator(".top h2").hover(); same("pointer away", await lit(), "none");
  await open(p, "n=18"); { const at = await p.evaluate(() => { const l = document.querySelector('.hit[data-id="exam"]'), o = document.querySelector(".threads").getBoundingClientRect(), q = l.getPointAtLength(l.getTotalLength() - 8); return [q.x + o.left, q.y + o.top]; }); await p.mouse.move(...at); same("pointer on a line", await lit(), "a3 a6"); }
  const touch = await browser.newPage({ viewport: { width: w, height: 800 }, hasTouch: true }); await open(touch, "n=200");
  const tapped = () => touch.evaluate(() => [...document.querySelectorAll(".it.on")].map((i) => i.dataset.id).sort().join(" ") || "none");
  await touch.locator('.it[data-id="z111"] .w').tap(); same("tap", await tapped(), "z110 z111"); await touch.locator('.it[data-id="z111"] .w').tap(); same("second tap", await tapped(), "none"); await touch.close();
  // 60 made-up sets of links on the same items, the same ones every time: other pairs than the mock's must fit too
  for (const q of ["n=18", "n=18&long=1"]) { await open(p, q); for (let seed = 1; seed <= 60; seed++, n++) note(`${w} ${q} set ${seed}`, [...(await p.evaluate((seed) => {
    let x = seed * 7919; const pick = (list) => list[(x = (x * 48271) % 2147483647) % list.length], seen = new Set();
    for (const id of Object.keys(N)) if (N[id].draft) delete N[id];
    const ids = Object.keys(N), size = pick([2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13]); E = [];
    for (let i = 0; i < size; i++) { const a = pick(ids), b = pick(ids), key = [a, b].sort().join(); if (a !== b && !seen.has(key)) { seen.add(key); E.push({ id: `f${i}`, k: pick(["con", "dup", "old", "rel"]), ids: [a, b], why: "" }); } }
    tight.clear(); draw(); return []; }, seed)), ...(await p.evaluate(meet))]); }
  // suggestions come first: a related link never costs one its line
  for (const q of ["same=1", "same=2", "n=18", "n=18&long=1", "n=200"]) { await open(p, q); note(`${w} ${q}`, await p.evaluate(() => {
    const all = E, out = [], ends = () => { tight.clear(); draw(); return new Set([...document.querySelectorAll(".chip.end")].map((c) => c.dataset.id)); };
    const ids = Object.keys(N).filter((id) => !N[id].draft); let x = 7919; const pick = (list) => list[(x = (x * 48271) % 2147483647) % list.length];
    for (let set = 0; set < 40; set++) {
      const some = set ? Array.from({ length: 1 + (set % 9) }, (_, i) => ({ id: `f${i}`, k: pick(["con", "dup", "old"]), ids: [pick(ids), pick(ids)], why: "" })).filter((e) => e.ids[0] !== e.ids[1]) : all.filter((e) => e.k !== "rel");
      const rel = Array.from({ length: 1 + (set % 6) }, (_, i) => ({ id: `r${i}`, k: "rel", ids: [pick(ids), pick(ids)], why: "" })).filter((e) => e.ids[0] !== e.ids[1]);
      E = some; const alone = ends(); E = [...rel, ...some]; const lost = [...ends()].filter((id) => !alone.has(id)); if (lost.length) out.push(`related links took the line of ${lost.join(", ")} in set ${set}`);
    }
    return out; })); n += 80; }
  // keyboard
  const focus = () => p.evaluate(() => { const a = document.activeElement; return a.className + "|" + (a.textContent || "").slice(0, 24) + "|" + (a.dataset.id ?? ""); });
  const want = (what, got, has) => got.includes(has) || bad.push(`${w} keyboard, ${what}: ${got}, not ${has}`);
  await p.emulateMedia({ reducedMotion: "reduce" }); at = `${w} keyboard`; await open(p, "n=18");
  await p.locator('.chip[data-id="exam"]').focus(); await p.keyboard.press("Enter"); want("a chip opens the panel", await focus(), "slip");
  await p.keyboard.press("Escape"); want("Escape goes back to the chip", await focus(), "exam");
  await p.keyboard.press("Enter"); await p.locator('.slip [data-act="dismiss"]').focus(); await p.keyboard.press("Enter"); want("dismiss", await focus(), "Undo");
  await p.keyboard.press("Enter"); want("undo", await focus(), "exam");
  await p.keyboard.press("Enter"); await p.locator('[data-act="keep"][data-id="a6"]').focus(); await p.keyboard.press("Enter"); want("asks first", await focus(), "Cancel");
  await p.keyboard.press("Escape"); want("Escape cancels", await focus(), "a6");
  await p.keyboard.press("Escape"); await p.locator('.chip[data-id="test"]').focus(); await p.keyboard.press("Enter"); await p.locator('[data-act="edit"]').focus(); await p.keyboard.press("Enter"); want("edit", await p.evaluate(() => document.activeElement.id), "tx");
  await p.keyboard.type("x"); await p.keyboard.press("Escape"); want("typed text is not lost", await focus(), "Keep editing");
  await p.locator('[data-act="stay"]').press("Enter"); want("keep editing", await p.evaluate(() => document.activeElement.id), "tx");
}));
await browser.close();
console.log(bad.length ? [...new Set(bad)].join("\n") : "all good", `\n${n} maps, ${bad.length} findings, ${((Date.now() - t0) / 1000).toFixed(0)} s`);
process.exit(bad.length ? 1 : 0);
