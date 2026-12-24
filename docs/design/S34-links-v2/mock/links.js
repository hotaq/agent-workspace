// S34 Links v2, mock only, sample data. ?d=a|b|c  &open=<link id>  &lean=<item id>  &n=200 (adds items without links)  &gold=1 (B, brand colour: the owner's call)
// A: the map is the page. B: Thoth's scales, one pair at a time. C: one long sheet that folds until the two lines meet.
const P = new URLSearchParams(location.search);
const D = document.documentElement.dataset.d || P.get("d") || "a";
const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)];
const narrow = () => innerWidth <= 640;

// ---- sample data ----
const BOTS = { rev: ["Code review", "#8466c9"], tut: ["Study helper", "#3f9e95"], tri: ["Trip planner", "#4f7fd6"] };
const G = [["all", "All chats", 0], ["rev", "Code review", 1], ["tut", "Study helper", 1], ["tri", "Trip planner", 1], ["study", "Notes · Study", 2], ["work", "Notes · Work", 2], ["home", "Notes · Home", 2]];
const N = {
  a1: { g: "all", pin: 1, t: "ตอบเป็นภาษาไทยเสมอ" },
  a2: { g: "all", t: "ตอบสั้น ๆ ไม่ต้องทักทายยาว" },
  a3: { g: "all", t: "สอบปลายภาควิชาสถิติวันที่ 12 มีนาคม เวลา 9 โมงเช้า" },
  a4: { g: "all", t: "โปรเจกต์ demo-app ใช้ Node 18" },
  a5: { g: "all", t: "อธิบายทุกคำตอบอย่างละเอียด พร้อมตัวอย่างอย่างน้อยสองข้อ" },
  a6: { g: "all", web: 1, t: "สอบปลายภาควิชาสถิติวันที่ 19 มีนาคม เวลา 9 โมงเช้า ห้อง 204" },
  r1: { g: "rev", pin: 1, t: "รันเทสต์ทั้งหมดก่อนบอกว่าแก้บั๊กเสร็จแล้ว" },
  r2: { g: "rev", t: "เขียนรีวิวเป็นข้อ ๆ เรียงจากเรื่องสำคัญที่สุด" },
  r3: { g: "rev", t: "ก่อนบอกว่าแก้เสร็จ ต้องรันเทสต์ให้ผ่านทุกครั้ง" },
  s1: { g: "tut", t: "ตอนติวให้ถามกลับทีละข้อ อย่าเพิ่งเฉลย" },
  i1: { g: "tut", idea: 1, t: "ติวสถิติ: ทบทวนสูตรทุกคืน แล้วทำข้อสอบเก่าสามชุดหลังอ่านจบบทที่ 4" },
  t1: { g: "tri", t: "ถ้าเที่ยวในประเทศ ชอบนั่งรถไฟมากกว่าเครื่องบิน" },
  n1: { g: "study", note: "แผนอ่านสอบสถิติ", t: "อ่านบทที่ 1 ถึง 4 ให้จบก่อนสิ้นเดือนกุมภาพันธ์ แล้วทำข้อสอบเก่าสามชุด" },
  n2: { g: "study", note: "สรุปสูตรสถิติ", t: "ค่าเฉลี่ย ส่วนเบี่ยงเบนมาตรฐาน และช่วงความเชื่อมั่น ทวนก่อนนอนทุกคืน" },
  n3: { g: "work", note: "บันทึกอัปเกรด demo-app", t: "10 ธ.ค. ย้าย demo-app ไป Node 22 แล้ว เทสต์ผ่านทั้งหมด" },
  n4: { g: "work", note: "เช็กลิสต์ก่อนส่งงาน", t: "1. รันเทสต์\n2. ลองเปิดบน iPad\n3. อ่าน diff อีกรอบ" },
  n5: { g: "home", note: "ของที่ต้องเตรียมไปเชียงใหม่", t: "เสื้อกันหนาว ผ้าพันคอ รองเท้าเดิน\nบัตรประชาชน ตั๋วรถไฟ\nที่ชาร์จมือถือ แบตสำรอง" },
  n6: { g: "home", note: "ทริปเชียงใหม่", t: "รถไฟออกคืนวันที่ 9 ถึงเช้าวันที่ 10 กลับวันที่ 13" },
  n7: { g: "home", note: "จัดกระเป๋าเชียงใหม่", t: "เสื้อกันหนาว 2 ตัว รองเท้าเดิน\nที่ชาร์จกับแบตสำรอง\nยาแก้ปวดหัว ร่มพับ\nของฝากให้เจ้าของบ้าน" },
};
const E = [
  { id: "exam", k: "con", a: "a3", b: "a6", why: "วิชาเดียวกัน แต่วันสอบไม่ตรงกัน" },
  { id: "tone", k: "con", a: "a2", b: "a5", why: "ข้อหนึ่งให้ตอบสั้น อีกข้อให้ตอบละเอียด" },
  { id: "test", k: "dup", a: "r1", b: "r3", why: "ทั้งสองข้อบอกให้รันเทสต์ก่อนบอกว่าแก้เสร็จ" },
  { id: "pack", k: "dup", a: "n5", b: "n7", why: "เป็นรายการของที่ต้องเตรียมไปเชียงใหม่ทั้งคู่" },
  { id: "node", k: "old", a: "a4", b: "n3", why: "บันทึกบอกว่าย้ายไป Node 22 แล้วเมื่อ 10 ธ.ค." },
  { id: "idea", k: "idea", a: "n1", b: "i1", c: "n2", why: "ร่างจากโน้ต 2 เรื่องใน Study" },
  { id: "x1", k: "rel", a: "r1", b: "n4" }, { id: "x2", k: "rel", a: "t1", b: "n6" }, { id: "x3", k: "rel", a: "a3", b: "n1" },
];
const KIND = { con: "Conflict", dup: "Duplicate", old: "Stale", idea: "Idea" };
const extra = Math.max(0, (+P.get("n") || 0) - 18); // items without links, spread over the groups
const more = Object.fromEntries(G.map(([g], i) => [g, Math.floor(extra * [.24, .16, .12, .08, .16, .14, .1][i])]));
if (extra) more.all += extra - Object.values(more).reduce((a, b) => a + b, 0);

// ---- state: the same for all three ----
const S = { open: P.get("open"), lean: P.get("lean"), ask: null, tab: "all", closed: new Set(), gone: new Set(), hist: [], say: "" };
const act = (e) => e.k !== "rel" && !S.closed.has(e.id) && (S.tab === "all" || S.tab === e.k);
const todo = () => E.filter(act);
const other = (e, id) => e.a === id ? e.b : e.a;
const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

// ---- small parts ----
const I = {
  links: '<svg viewBox="0 0 18 18" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-width="1.5"><circle cx="4.5" cy="5" r="2"/><circle cx="13.5" cy="4.5" r="2"/><circle cx="9" cy="13.5" r="2"/><path d="M6.4 5.6l5.2-.8M5.6 6.7l2.4 5M12.6 6.3l-2.6 5.4"/></g></svg>',
  x: '<svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>',
  back: '<svg viewBox="0 0 18 18" aria-hidden="true"><path d="M11 4l-5 5 5 5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>',
  chev: '<svg viewBox="0 0 12 12" aria-hidden="true" class="chev"><path d="M3 4.5l3 3 3-3" fill="none" stroke="currentColor" stroke-width="1.4" stroke-linecap="round"/></svg>',
  page: '<svg viewBox="0 0 18 18" aria-hidden="true"><rect x="3.5" y="2.5" width="11" height="13" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M6.5 6.5h5M6.5 9.5h5M6.5 12.5h3" stroke="currentColor" stroke-width="1.4"/></svg>',
  mem: '<svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 2.5h8v13l-4-3-4 3z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/></svg>',
};
const HEAD = "M24 15.5a12.5 12.5 0 0 1 11.6 7.8C47.5 26.5 55.5 38.5 58.5 55.5a1.6 1.6 0 0 1-3 .9C50.5 43 44.5 36.5 35.4 34.6A12.5 12.5 0 1 1 24 15.5Z"; // from web/src/ui/Brand.tsx
const brand = `<svg class="mark-brand" viewBox="0 0 64 64" width="16" height="16" aria-hidden="true"><path class="stone" d="M5 61 12 10h40l7 51Z"/><rect class="stone" x="9" y="6" width="46" height="4" rx="1"/><path class="door" d="M25 61V36a7 7 0 0 1 14 0v25Z"/><g transform="translate(25.5 31) scale(.3)"><path class="ibis" d="${HEAD}"/></g></svg>`;
const ln = (k) => `<svg class="ln t-${k}" viewBox="0 0 20 8" aria-hidden="true"><path d="M1 4H19"/></svg>`;
const mark = (n) => `<i class="mk ${n.idea ? "idea" : n.note ? "note" : "mem"}${n.web ? " web" : ""}" aria-hidden="true"></i>`;
const who = (n) => n.note ? G.find((g) => g[0] === n.g)[1].replace("Notes · ", "") : n.g === "all" ? "All chats" : BOTS[n.g][0];
const meta = (n) => `<span class="meta">${n.idea ? "Draft" : n.note ? "Note" : "Memory"} · ${who(n)}${n.pin ? " · Pinned" : ""}${n.web ? '<span class="tag">from file or web</span>' : ""}</span>`;
const btn = (l, a, id, c = "quiet", name) => `<button class="act ${c}" data-act="${a}" data-id="${id}"${name ? ` aria-label="${esc(name)}"` : ""}>${l}</button>`;
const kind = (e) => `<span class="kind k-${e.k}">${ln(e.k)}${KIND[e.k]}</span>`;
const dismiss = (e) => { const l = { idea: "Dismiss idea", old: "Dismiss stale suggestion, keep both" }[e.k] || `Dismiss ${KIND[e.k].toLowerCase()}, keep both`; return `<button class="icon" data-act="dismiss" data-id="${e.id}" aria-label="${l}" title="${l}">${I.x}</button>`; };

// one side of a suggestion: always the full text, what will happen to it, and only its own buttons
function side(e, id) {
  const n = N[id], fate = S.lean && e.k !== "idea" ? (S.lean === id ? "keep" : "del") : "";
  const label = n.note || n.t;
  const b = S.ask ? "" : e.k === "idea" ? (n.idea ? btn("Edit…", "same", id) : "") : e.k === "old" ? (n.note ? btn("Open note", "same", id) : btn("Delete memory", "keep", other(e, id), "danger", `Delete memory: ${n.t}`) + btn("Edit…", "same", id))
    : btn(n.note ? "Keep this one…" : "Keep this one", "keep", id, "quiet", `Keep this one: ${label}`);
  return `<div class="side" data-side="${id}" data-fate="${fate}" style="view-transition-name:i-${id}">${meta(n)}${n.note ? `<b class="nt">${esc(n.note)}</b>` : ""}<p class="full">${esc(n.t)}</p>${e.k === "idea" && !n.idea && e.c ? `<b class="nt">${esc(N[e.c].note)}</b><p class="full">${esc(N[e.c].t)}</p>` : ""}<div class="pick">${b}</div><span class="fate" aria-live="polite"><span class="f-keep">Will be kept</span><span class="f-del">Will be deleted</span></span></div>`;
}
// the second step: a note, or an untagged memory whose survivor came from a file or the web
function ask(e) {
  const gone = N[other(e, S.ask)], kept = N[S.ask];
  const head = gone.note ? `Delete “${esc(gone.note)}”?` : "Delete this memory and keep the one from a file or web?";
  return `<div class="ask2" role="group" aria-label="${head}"><b>${head}</b><span>${gone.note ? `“${esc(kept.note || "")}” stays as it is. ` : ""}${gone.pin ? "The pin will not move. " : ""}You can undo this until you leave this page.</span><span class="pick">${btn(gone.note ? "Delete note" : "Delete memory", "sure", S.ask, "danger")}${btn("Cancel", "cancel", "")}</span></div>`;
}
const why = (e) => `<p class="why">${esc(e.why)}</p>${S.ask ? "" : `<p class="does">${{ con: "Keeping one deletes the other.", dup: N[e.a].note ? "Keeping one deletes the other. You confirm first." : N[e.a].pin ? "Keeping one deletes the other, and the pin moves to the one you keep." : "Keeping one deletes the other.", old: "The memory may be out of date.", idea: "Read the text and choose who reads it before you save." }[e.k]}</p>`}${e.k === "dup" && !S.ask ? btn("Edit…", "same", e.id) : ""}`;

function topBar() {
  const c = (k) => E.filter((e) => e.k !== "rel" && !S.closed.has(e.id) && (k === "all" || e.k === k)).length;
  const last = S.hist.at(-1);
  return `<div class="top"><h2>Links</h2><div class="run"><p><span>Runs Codex once on ${18 + extra} memories and notes. Counts toward your Codex usage limit.</span><small>Last run today 9:42. Nothing changes until you choose.</small></p><button class="act quiet" data-act="same">${I.links}Find links</button></div></div>
  <div class="bar"><div class="tabs" role="group" aria-label="Type">${[["all", "All"], ["con", "Conflict"], ["dup", "Duplicate"], ["old", "Stale"], ["idea", "Ideas"]].map(([k, l]) => `<button aria-pressed="${S.tab === k}" data-act="tab" data-id="${k}">${k === "all" ? "" : ln(k)}${l}<span>${c(k)}</span></button>`).join("")}</div><button class="dd" data-act="same">All bots, memory and notes${I.chev}</button></div>
  ${last || S.say ? `<div class="undo" role="status"><span>${S.say || `${last.w}: “${esc(last.t)}”`}</span>${last && !S.say ? btn("Undo", "undo", "") : ""}</div>` : ""}`;
}
const done = () => `<div class="none"><b>No suggestions left</b><span>Find links again to look once more.</span></div>`;

// ---- A: the map is the page. Columns by who can read it, threads between, computed from the data ----
function A() {
  const cols = [0, 1, 2].map((c) => `<div class="col">${G.filter((g) => g[2] === c).map(([g, name]) => { const ids = Object.keys(N).filter((id) => N[id].g === g && !S.gone.has(id)); return `<section><h3>${name}</h3>${ids.map((id, i) => `<div class="it${i % 2 ? " off" : ""}${linked(id) ? "" : " lone"}" data-id="${id}"${S.open && !on(id) ? "" : S.open ? "" : ` style="view-transition-name:i-${id}"`}>${mark(N[id])}<span>${esc(N[id].note || N[id].t)}</span></div>`).join("")}${dust(more[g])}</section>`; }).join("")}</div>`).join("");
  const e = E.find((x) => x.id === S.open);
  return `<div class="map${e ? " open" : ""}"><svg class="threads" aria-hidden="true"></svg><div class="cols">${cols}</div><div class="chips"></div>${e ? `<div class="slip" role="group" aria-label="${KIND[e.k]}" tabindex="-1">${head(e)}<div class="two">${side(e, e.a)}<svg class="tie t-${e.k}" aria-hidden="true" viewBox="0 0 60 20" preserveAspectRatio="none"><path d="M0 10C20 -2 40 22 60 10"/></svg>${side(e, e.b)}</div>${S.ask ? ask(e) : `<div class="foot">${why(e)}</div>`}</div>` : ""}${todo().length ? "" : done()}</div>`;
}
const head = (e) => `<div class="hd">${kind(e)}<span class="by">Suggested by Codex</span><span class="sp"></span>${dismiss(e)}</div>`;
const on = (id) => { const e = E.find((x) => x.id === S.open); return e && [e.a, e.b, e.c].includes(id); };
const linked = (id) => E.some((e) => (e.k === "rel" || act(e)) && [e.a, e.b, e.c].includes(id));
const dust = (n) => n ? `<div class="dust"><svg viewBox="0 0 170 ${Math.ceil(n / 17) * 10}" width="170" height="${Math.ceil(n / 17) * 10}" aria-hidden="true">${Array.from({ length: n }, (_, i) => `<circle cx="${(i % 17) * 10 + 3}" cy="${Math.floor(i / 17) * 10 + 4}" r="1.5"/>`).join("")}</svg><small>${n} more with no links</small></div>` : "";

function threads() {
  const box = $(D === "c" ? ".sheet" : ".map"); if (!box) return;
  const o = box.getBoundingClientRect(), svg = $(".threads", box), mids = []; if (!svg) return;
  const lane = (y) => { const n = mids.filter((m) => Math.abs(m - y) < 60).length; mids.push(y); return n; }; // loops with nearly the same middle go further out
  const at = (id) => { const el = $(`[data-id="${id}"].it`, box); if (!el) return; const m = $(".mk", el).getBoundingClientRect(), r = document.createRange(); r.selectNodeContents($("span", el)); const t = r.getBoundingClientRect(); return { l: m.left - o.left - 5, r: t.right - o.left + 7, y: m.top + m.height / 2 - o.top, c: el.closest(".col") }; };
  let lines = "", chips = "";
  for (const e of E) for (const [f, t] of e.c ? [[e.a, e.b], [e.c, e.b]] : [[e.a, e.b]]) {
    if (e.k === "rel" ? narrow() : !act(e)) continue;
    let p = at(f), q = at(t); if (!p || !q) continue;
    let d, x, y; const out = e.k === "rel" || f !== e.a ? 0 : (p.c === q.c || D === "c") ? lane((p.y + q.y) / 2) : 0;
    if (D === "c") {
      const g = $(".gut", box).getBoundingClientRect().width - 6, b = Math.min(g * (narrow() ? 1.2 : 1.28), (narrow() ? 14 : 60) + Math.abs(q.y - p.y) * (narrow() ? .16 : .62)) + out * (narrow() ? 0 : 88);
      d = `M${p.l} ${p.y}C${p.l - b} ${p.y} ${q.l - b} ${q.y} ${q.l} ${q.y}`; x = narrow() ? 27 : p.l - b * .75; y = (p.y + q.y) / 2;
    } else if (p.c === q.c) {
      const b = 34 + Math.abs(q.y - p.y) * (narrow() ? .12 : .2) + out * (narrow() ? 0 : 22); d = `M${p.l} ${p.y}C${p.l - b} ${p.y} ${q.l - b} ${q.y} ${q.l} ${q.y}`; x = (p.l + q.l) / 2 - b * .75; y = (p.y + q.y) / 2;
      if (narrow()) x = Math.max(x, 8);
    } else if (narrow()) { // stacked columns: go round the free right side
      const w = o.width + 26 - (e.k === "idea" ? 22 : 0); d = `M${p.r} ${p.y}C${w} ${p.y} ${w} ${q.y} ${q.r} ${q.y}`; x = o.width - 22; y = (p.y + q.y) / 2;
    } else {
      if (p.l > q.l) [p, q] = [q, p];
      const b = Math.max(40, (q.l - p.r) * .55); d = `M${p.r} ${p.y}C${p.r + b} ${p.y} ${q.l - b} ${q.y} ${q.l} ${q.y}`; x = (p.r + q.l) / 2; y = (p.y + q.y) / 2;
    }
    lines += `<path class="t-${e.k}" data-e="${e.id}" d="${d}"/>`;
    if (e.k !== "rel" && f === e.a) chips += `<button class="chip k-${e.k}" data-act="open" data-id="${e.id}" style="left:${x}px;top:${y}px" aria-label="${KIND[e.k]}: ${esc(N[e.a].note || N[e.a].t)}">${KIND[e.k]}</button>`;
  }
  svg.setAttribute("viewBox", `0 0 ${o.width} ${o.height}`); svg.innerHTML = lines; $(".chips", box).innerHTML = S.open ? "" : chips;
  const slip = $(".slip"), e = S.open && $(`path[data-e="${S.open}"]`, svg);
  if (slip && e && !narrow()) { const b = e.getBBox(), h = slip.offsetHeight; slip.style.top = Math.max(8, Math.min(o.height - h - 8, b.y + b.height / 2 - h / 2)) + "px"; slip.style.left = Math.max(0, Math.min(o.width - slip.offsetWidth, b.x + b.width / 2 - slip.offsetWidth / 2)) + "px"; }
}

// ---- B: Thoth's scales. Point at a side and it sinks: that one stays, the other goes ----
function B() {
  const list = todo(), e = list.find((x) => x.id === S.open) || list[0]; if (!e) return done();
  S.open = e.id; const i = list.indexOf(e), tilt = !S.lean ? 0 : S.lean === e.a ? -1 : 1;
  const pan = (id, c) => `<div class="pan ${c}"><svg class="fan" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden="true"><path d="M50 0L0 100M50 0L100 100"/></svg>${side(e, id)}<svg class="dish" viewBox="0 0 100 14" preserveAspectRatio="none" aria-hidden="true"><path d="M0 1C18 17 82 17 100 1Z"/></svg></div>`;
  return `<div class="weigh${P.get("gold") ? " gold" : ""}"><div class="say">${head(e)}${why(e)}</div>
  <div class="scale" style="--tilt:${tilt}"><div class="beam" aria-hidden="true"></div>${pan(e.a, "l")}<div class="post" aria-hidden="true"><svg viewBox="8 12 54 48"><path d="${HEAD}"/><circle cx="26.5" cy="26" r="2.8"/></svg><b><i></i></b></div>${pan(e.b, "r")}</div>${S.ask ? ask(e) : ""}
  <nav class="queue" aria-label="Suggestions"><span class="pos">${i + 1} of ${list.length}</span><div>${list.map((x) => `<button data-act="open" data-id="${x.id}"${x === e ? ' aria-current="true"' : ""} aria-label="${KIND[x.k]}: ${esc(N[x.a].note || N[x.a].t)}">${ln(x.k)}<span>${esc(N[x.a].note || N[x.a].t)}</span></button>`).join("")}</div></nav></div>`;
}

// ---- C: everything your bots know on one sheet. Open a link and the sheet folds until the two lines touch ----
function C() {
  const e = E.find((x) => x.id === S.open), rows = [];
  for (const [g, name] of G) {
    const ids = Object.keys(N).filter((id) => N[id].g === g && !S.gone.has(id));
    ids.forEach((id, i) => rows.push({ id, h: i ? "" : name })); if (more[g]) rows.push({ more: more[g], h: ids.length ? "" : name });
  }
  const row = (r) => `${r.h ? `<h3>${r.h}</h3>` : ""}${r.more ? `<div class="edge"><span class="ticks" aria-hidden="true">${"<i></i>".repeat(Math.min(r.more, 48))}</span><small>${r.more} more with no links</small></div>` : `<div class="it${linked(r.id) ? "" : " lone"}" data-id="${r.id}" style="view-transition-name:i-${r.id}">${mark(N[r.id])}<span>${N[r.id].note ? `<b>${esc(N[r.id].note)}</b> ` : ""}${esc(N[r.id].t)}</span></div>`}`;
  if (!e) return `<div class="sheet"><div class="gut"></div><svg class="threads" aria-hidden="true"></svg><div class="paper">${rows.map(row).join("")}</div><div class="chips"></div>${todo().length ? "" : done()}</div>`;
  const ix = (id) => rows.findIndex((r) => r.id === id), [p, q] = [ix(e.a), ix(e.b)].sort((x, y) => x - y);
  const between = rows.slice(p + 1, q).filter((r) => r.id !== e.c).reduce((s, r) => s + (r.more || 1), 0);
  const first = rows[p].id, second = rows[q].id;
  return `<div class="sheet folded"><div class="gut"><div class="tie2">${head(e)}${why(e)}</div></div><div class="paper"><div class="rest up" aria-hidden="true">${rows.slice(Math.max(0, p - 2), p).map((r) => row({ ...r, h: "" })).join("")}</div>
  ${side(e, first)}
  <button class="crease" data-act="close" aria-label="${between} ${between === 1 ? "line" : "lines"} folded away. Unfold"><span class="fc t" aria-hidden="true">${"<i></i>".repeat(Math.min(9, Math.ceil(between / 2)))}</span><span class="fc b" aria-hidden="true">${"<i></i>".repeat(Math.min(9, Math.floor(between / 2)))}</span><span class="cnt">${between ? `${between} ${between === 1 ? "line" : "lines"} folded away` : "Side by side already"}</span></button>
  ${side(e, second)}${S.ask ? ask(e) : ""}
  <div class="rest" aria-hidden="true">${rows.slice(q + 1, q + 5).map((r) => row({ ...r, h: "" })).join("")}</div></div></div>`;
}

// ---- page ----
const nav = `<nav class="nav" aria-label="Bots"><div class="nt0"></div><ul>${[["Default", "#d6b685"], ...Object.values(BOTS)].map(([n, c]) => `<li><i style="background:${c}"></i>${n}</li>`).join("")}</ul><div class="nb"><span class="icon">${I.mem}</span><span class="icon">${I.page}</span><span class="icon cur">${I.links}</span></div></nav>`;
function draw(focus) {
  const y = $(".body")?.scrollTop;
  $("#root").innerHTML = `<div class="shell2" data-d="${D}">${nav}<section class="pane2"><header>${narrow() ? `<button class="icon" aria-label="Back to bots">${I.back}</button>` : ""}<h1>${brand}Thoth</h1><span>Links</span></header><div class="body">${topBar()}${{ a: A, b: B, c: C }[D]()}</div></section></div>`;
  if (D !== "b") threads();
  if (y && !(D === "c" && S.open)) $(".body").scrollTop = y;
  if (focus) $(focus)?.focus({ preventScroll: D !== "c" });
}
const calm = matchMedia("(prefers-reduced-motion: reduce)");
const go = (focus) => document.startViewTransition && !calm.matches ? document.startViewTransition(() => draw(focus)) : draw(focus);
function lean(id) { // hover or focus only shows what would happen; nothing re-renders, so it costs one style pass
  if (S.ask || S.lean === id) return; const e = E.find((x) => x.id === S.open); if (!e || e.k === "idea") return; S.lean = id;
  $$(".side").forEach((s) => { s.dataset.fate = !id ? "" : s.dataset.side === id ? "keep" : "del"; });
  $(".scale")?.style.setProperty("--tilt", !id ? 0 : id === e.a ? -1 : 1);
}
function remove(keep) {
  const e = E.find((x) => x.id === S.open), id = other(e, keep), n = N[id];
  S.hist.push({ w: n.note ? "Deleted a note" : e.k === "old" ? "Deleted a stale memory" : "Deleted a memory", t: n.note || n.t, id, e: e.id });
  S.gone.add(id); S.closed.add(e.id); S.open = S.lean = S.ask = null; S.say = ""; go('[data-act="undo"]');
}
const ACT = {
  open(id) { S.open = id; S.lean = S.ask = null; go(D === "a" ? ".slip" : D === "b" ? '.queue [aria-current]' : ".crease"); },
  close() { const id = S.open; S.open = S.lean = S.ask = null; go(`.chip[data-id="${id}"]`); },
  keep(id) { const e = E.find((x) => x.id === S.open), g = N[other(e, id)]; if (g.note || (N[id].web && !g.web)) { S.ask = S.lean = id; go('[data-act="cancel"]'); } else remove(id); },
  sure: remove, cancel() { const id = S.ask; S.ask = S.lean = null; go(`[data-act="keep"][data-id="${id}"]`); },
  dismiss(id) { S.closed.add(id); S.open = S.lean = S.ask = null; go('.tabs [aria-pressed="true"]'); },
  undo() { const h = S.hist.pop(); S.gone.delete(h.id); S.closed.delete(h.e); go('[data-act="undo"]'); },
  tab(id) { S.tab = id; S.open = S.lean = S.ask = null; go(`[data-act="tab"][data-id="${id}"]`); },
  same() { S.say = "Same as the approved screens, so it is not in this mock."; draw(); setTimeout(() => { S.say = ""; draw(); }, 2500); },
};
const target = (el) => { const b = el.closest?.('[data-act="keep"]'); return b ? b.dataset.id : null; };
document.addEventListener("click", (ev) => { const b = ev.target.closest("[data-act]"); if (b) return ACT[b.dataset.act](b.dataset.id); if (D === "a" && S.open && !ev.target.closest(".slip")) return ACT.close(); const s = ev.target.closest(".side"), e = E.find((x) => x.id === S.open); if (s && e && !(e.k === "old" && !N[s.dataset.side].note)) lean(s.dataset.side); });
document.addEventListener("pointerover", (ev) => { if (ev.pointerType === "mouse") { const t = target(ev.target); if (t) lean(t); else if (!ev.target.closest(".side")) lean(target(document.activeElement)); } });
document.addEventListener("focusin", (ev) => { const t = target(ev.target); if (t) lean(t); });
document.addEventListener("keydown", (ev) => {
  if (ev.key === "Escape" && S.open) return S.ask ? ACT.cancel() : D !== "b" && ACT.close();
  if ((ev.key === "ArrowLeft" || ev.key === "ArrowRight") && S.open && !S.ask) { const k = $$('[data-act="keep"]'); if (k.length) { ev.preventDefault(); k[ev.key === "ArrowLeft" ? 0 : k.length - 1].focus(); } }
});
addEventListener("resize", () => draw());
if (P.get("ask")) { S.ask = S.lean = P.get("ask"); }
draw(S.ask && '[data-act="cancel"]'); document.fonts.ready.then(() => D !== "b" && threads());
