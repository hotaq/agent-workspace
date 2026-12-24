// S34 Links, the map. Mock only, made-up data (data.js); where things go is map.js. Parameters: see ../README.md
const $ = (s, r = document) => r.querySelector(s), $$ = (s, r = document) => [...r.querySelectorAll(s)];
const esc = (s) => String(s).replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);
const narrow = () => innerWidth <= 640;
const plural = (n, one, many = `${one}s`) => `${n} ${n === 1 ? one : many}`;
const PART1 = P.get("part") === "1"; // PR 3: read, run, dismiss. Nothing that changes a memory
const ST = P.get("s") || (COUNT === 3 ? "few" : "");

// ---- words. The ones the app already has are the same as in web/src/copy/links.ts ----
const KIND = { con: "Conflict", dup: "Duplicate", old: "Stale", idea: "Idea" };
const WHY = { // why a card can't delete the All chats memory, or needs not
  reads: "Every chat reads the All chats memory, so this card can’t delete it. Change it on the Memory page.",
  keeps: (bot) => `${bot} also reads the All chats memory, so it still has this.`,
  newer: "Every chat reads the old memory, so this card can’t delete it. Change it on the Memory page.",
  tagged: "The All chats memory is from a file or the web, so this card deletes neither. Check it on the Memory page.",
};
const SAY = { // state: [title, text, button, act]
  never: ["No suggestions yet", "Find links asks Codex to compare your memories and notes. It runs only when you press the button."],
  few: ["Too few items to link", "Links need at least 4 memories or notes. Add memories from a chat or on the Memory page, or write a note, then come back."],
  fewnow: ["Links didn’t start.", "Needs at least 4 items."],
  none: ["No links found", `Nothing in your ${TOTAL} memories and notes looks repeated, in conflict or out of date. Run it again after you add more.`],
  review: ["Nothing to review", `Nothing in your ${TOTAL} memories and notes looks repeated, in conflict or out of date. Run it again after you add more.`],
  dismissed: ["No suggestions left", "You dismissed them all. Your memories and notes did not change. Find links again to look once more."],
  changed: ["Your items changed", "Memories or notes were edited or deleted since the last run, so its suggestions no longer apply. Click Find links again."],
  filter: ["No suggestions match these filters.", "", "Clear filters", "clear"],
  error: ["Codex didn’t finish.", "The request timed out after 2 minutes. Nothing was changed. The suggestions below are from the last run.", "Try again", "run"],
  errorfirst: ["Codex didn’t finish.", "Its reply couldn’t be used. Nothing was changed.", "Try again", "run"],
  codex: ["Links needs Codex.", "Codex isn’t signed in. Run codex login in Terminal, then click Try again.", "Try again", "run"],
  unread: ["Couldn’t read your memories and notes.", "Something went wrong.", "Try again", "run"],
  reread: ["Couldn’t read your memories and notes again.", "This map may be out of date. Nothing was changed.", "Try again", "reread"],
};

// ---- state ----
if (["never", "none", "errorfirst", "codex"].includes(ST)) E = [];
if (ST === "dismissed") E = E.filter((e) => e.k !== "idea"); // the page was opened again since
if (ST === "review") E = E.filter((e) => e.k === "rel");
if (ST === "changed") { E = E.filter((e) => e.k === "rel"); }
for (const e of E) if (e.k === "idea") N[`d-${e.id}`] = { g: "idea", draft: 1, t: e.draft };
const S = { say: ST, open: P.get("open"), step: P.get("step"), pick: P.get("pick"), lean: P.get("lean"), tab: P.get("tab") || "all", bot: P.get("bot") || "", scope: P.get("scope") || "", closed: new Set(ST === "dismissed" ? E.map((e) => e.id) : []), gone: new Set(), hist: [], line: null, text: null, who: null, alert: "" };
const LOSES = { names: { bots: ["Code review", "Trip planner"] }, limited: { bots: [], limited: 1 }, both: { bots: ["Trip planner"], limited: 1 }, unknown: { bots: [] } };
let loses = LOSES[P.get("loses") || "names"];
const RUNNING = () => S.say === "running";
const nm = (g) => G.find((x) => x[0] === g)[1];
const nodes = (e) => (e.k === "idea" ? [`d-${e.id}`, ...e.ids] : e.ids);
const review = (e) => e.k !== "rel" && !S.closed.has(e.id);
const fits = (e) => (!S.bot || e.ids.some((id) => N[id].g === S.bot)) && (!S.scope || e.ids.some((id) => (S.scope === "note") === !!N[id].note));
const shown = (e) => (e.k === "rel" ? S.tab === "all" && !S.bot && !S.scope : review(e) && fits(e) && (S.tab === "all" || S.tab === e.k));
const cur = () => E.find((e) => e.id === S.open);
const tagged = E.some((e) => e.ids.some((id) => N[id].note || N[id].web)); // the run read a note or a tagged memory

/** what a card's buttons may do: the same table as `offers` in src-tauri/src/links/mod.rs */
function offers(e) {
  const o = { keep: [], del: [], ask: [], replaces: [] }, [a, b] = e.ids;
  if (PART1) return o;
  if (e.k === "idea") return { ...o, edit: 1, add: P.get("add") };
  const mem = e.ids.filter((id) => !N[id].note);
  if (!mem.length) return o;
  if (mem.length === 1) return { ...o, del: mem, edit: 1, replaces: mem, ask: P.get("beside") && P.get("loses") !== "none" ? mem : [] };
  const all = e.ids.find((id) => N[id].g === "all"), bot = e.ids.find((id) => N[id].g !== "all");
  if (all && bot) {
    if (N[all].web && !N[bot].web) return { ...o, open: all, why: WHY.tagged };
    if (e.k === "old") return a === bot ? { ...o, del: [a], edit: 1, replaces: [a] } : { ...o, open: a, why: WHY.newer };
    return e.k === "con" ? { ...o, del: [bot], open: all, why: WHY.reads } : { ...o, del: [bot], why: WHY.keeps(nm(N[bot].g)) };
  }
  if (e.k === "old") return { ...o, del: [a], edit: 1, replaces: [a], ask: N[b].web && !N[a].web ? [a] : [] };
  return { ...o, keep: [a, b], edit: e.k === "dup", replaces: [a, b], ask: e.ids.filter((id) => N[id].web && !N[other(e, id)].web) };
}
const other = (e, id) => e.ids.find((x) => x !== id);

// ---- small parts ----
const I = {
  links: '<svg viewBox="0 0 18 18" aria-hidden="true"><g fill="none" stroke="currentColor" stroke-width="1.5"><circle cx="4.5" cy="5" r="2"/><circle cx="13.5" cy="4.5" r="2"/><circle cx="9" cy="13.5" r="2"/><path d="M6.4 5.6l5.2-.8M5.6 6.7l2.4 5M12.6 6.3l-2.6 5.4"/></g></svg>',
  back: '<svg viewBox="0 0 18 18" aria-hidden="true"><path d="M11 4l-5 5 5 5" fill="none" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>',
  page: '<svg viewBox="0 0 18 18" aria-hidden="true"><rect x="3.5" y="2.5" width="11" height="13" rx="1.5" fill="none" stroke="currentColor" stroke-width="1.5"/><path d="M6.5 6.5h5M6.5 9.5h5M6.5 12.5h3" stroke="currentColor" stroke-width="1.4"/></svg>',
  mem: '<svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 2.5h8v13l-4-3-4 3z" fill="none" stroke="currentColor" stroke-width="1.5" stroke-linejoin="round"/></svg>',
};
const HEAD = "M24 15.5a12.5 12.5 0 0 1 11.6 7.8C47.5 26.5 55.5 38.5 58.5 55.5a1.6 1.6 0 0 1-3 .9C50.5 43 44.5 36.5 35.4 34.6A12.5 12.5 0 1 1 24 15.5Z"; // from web/src/ui/Brand.tsx
const brand = `<svg class="mark-brand" viewBox="0 0 64 64" width="16" height="16" aria-hidden="true"><path class="stone" d="M5 61 12 10h40l7 51Z"/><rect class="stone" x="9" y="6" width="46" height="4" rx="1"/><path class="door" d="M25 61V36a7 7 0 0 1 14 0v25Z"/><g transform="translate(25.5 31) scale(.3)"><path class="ibis" d="${HEAD}"/></g></svg>`;
const ln = (k) => `<svg class="ln t-${k}" viewBox="0 0 20 8" aria-hidden="true"><path d="M1 4H19"/></svg>`;
const mark = (n) => `<i class="mk ${n.draft ? "idea" : n.note ? "note" : "mem"}${n.web ? " web" : ""}" aria-hidden="true"></i>`;
const btn = (label, act, id = "", { cls = "quiet", name, off } = {}) => `<button type="button" class="act ${cls}" data-act="${act}" data-id="${id}"${name ? ` aria-label="${esc(name)}"` : ""}${off ? " disabled" : ""}>${label}</button>`;
const short = (id) => esc(N[id].note || N[id].t);
const meta = (n) => `<span class="meta">${n.draft ? "New memory · Not saved" : n.note ? nm(n.g) : `Memory · ${esc(nm(n.g))}`}${n.pin ? " · Pinned" : ""}${n.web ? '<span class="tag">from file or web</span>' : ""}</span>`;
const words = (n) => `${n.note ? `<b class="nt">${esc(n.note)}</b>` : ""}<p class="full">${esc(n.t)}</p>`;
const DEL = "Will be deleted", KEEP = "Will be kept";

// ---- the page above the map ----
function topBar() {
  const c = (k) => E.filter((e) => review(e) && fits(e) && (k === "all" || e.k === k)).length;
  const few = ST === "few" || ST === "fewnow", none = ["never", "few", "errorfirst", "codex"].includes(S.say), items = Object.values(N).filter((n) => !n.draft), notes = items.filter((n) => n.note).length;
  const small = [few ? `You have ${plural(items.length - notes, "memory", "memories")} and ${plural(notes, "note")}.` : none ? "" : `Last run today 9:42 · ${plural(COUNT >= 200 ? 200 : ST === "fewnow" ? 4 : TOTAL, "item")}.${ST === "over" ? " Read 200 of 230. The rest were left out." : ""}`, ST === "left" ? "2 memories were left out. Their bots use Claude, so Codex doesn’t get them." : ""].filter(Boolean);
  const cost = few ? "Needs at least 4 items" : `Runs Codex once on ${TOTAL} memories and notes. Counts toward your Codex usage limit.`;
  const run = RUNNING() ? `<p role="status"><span>Finding links… Codex is reading ${TOTAL} items.</span><small>Usually under a minute. You can leave this page.</small></p>${btn("Cancel", "cancelrun")}`
    : `<p id="cost"><span>${cost}</span>${small.map((s) => `<small>${s}</small>`).join("")}</p>${SAY[S.say]?.[3] === "run" ? "" : `<button type="button" class="act quiet" data-act="run" aria-describedby="cost"${few ? " disabled" : ""}>${I.links}Find links</button>`}`;
  const sel = (label, key, opts) => `<label><span class="sr">${label}</span><select data-key="${key}">${opts.map(([v, t]) => `<option value="${v}"${S[key] === v ? " selected" : ""}>${esc(t)}</option>`).join("")}</select></label>`;
  const bar = S.say === "unread" || none || RUNNING() ? "" : `<div class="bar"><div class="tabs" role="group" aria-label="Type">${[["all", "All"], ["con", "Conflict"], ["dup", "Duplicate"], ["old", "Stale"], ["idea", "Ideas"]].map(([k, l]) => `<button type="button" aria-pressed="${S.tab === k}" data-act="tab" data-id="${k}">${k === "all" ? "" : ln(k)}${l}<span>${c(k)}</span></button>`).join("")}</div><div class="sel">${sel("Bot", "bot", [["", "All bots"], ...Object.entries(BOTS).map(([k, b]) => [k, b[0]])])}${sel("Scope", "scope", [["", "Memory and notes"], ["mem", "Memory"], ["note", "Notes"]])}</div></div>`;
  return `<div class="top"><h2>Links</h2>${S.say === "unread" ? "" : `<div class="run">${run}</div>`}</div>${bar}`;
}
/** the one message above the map; the state decides, then what is left to see */
function message() {
  const left = E.filter(review), key = SAY[S.say] ? S.say : RUNNING() ? "" : !left.length ? "dismissed" : !left.some(shown) ? "filter" : "";
  if (!key || (key === "fewnow" && !P.get("pressed"))) return "";
  const [title, text, label, act] = SAY[key];
  return `<div class="msg"${["error", "errorfirst", "codex", "unread", "reread", "fewnow"].includes(key) ? ' role="alert"' : ""}><b>${title}</b>${text ? `<span>${text}</span>` : ""}${label ? btn(label, act) : ""}</div>`;
}

// ---- the map ----
const linkedEver = new Set(E.flatMap(nodes)); // by the run, whatever is filtered or dismissed: words never turn into a dot while you look
const dust = (n) => (n ? `<div class="dust"><svg viewBox="0 0 170 ${Math.ceil(n / 17) * 10}" width="170" height="${Math.ceil(n / 17) * 10}" aria-hidden="true"><path d="${Array.from({ length: n }, (_, i) => `M${(i % 17) * 10 + 3} ${Math.floor(i / 17) * 10 + 4}h0`).join("")}"/></svg><small>${RUNNING() ? plural(n, "item") : `${n} more with no links`}</small></div>` : "");
let K = 3;
function map() {
  if (S.say === "unread") return "";
  const ids = Object.keys(N).filter((id) => !S.gone.has(id) && !(RUNNING() && N[id].draft)), dots = {}, on = new Set(E.filter(shown).flatMap(nodes)), out = (id) => N[id]?.draft && S.closed.has(id.slice(2));
  const all = RUNNING() || TOTAL > WORDS ? ids.filter((id) => RUNNING() || !linkedEver.has(id)) : [];
  for (const g of G) { const n = (MORE[g[0]] || 0) + all.filter((id) => N[id].g === g[0]).length; if (n) dots[g[0]] = n; }
  const groups = G.map(([id, , kind]) => ({ id, kind, items: ids.filter((i) => N[i].g === id && !all.includes(i)) }));
  const cols = columns(groups.map((g) => ({ ...g, items: g.items.length || !dots[g.id] ? g.items : [`dust-${g.id}`] })), E.map((e) => ({ ids: nodes(e) })), K);
  const last = {}; cols.forEach((c, i) => c.forEach((x) => { last[x.g] = i; }));
  const html = cols.map((col, c) => {
    const parts = []; for (const x of col) { if (parts.at(-1)?.g !== x.g) parts.push({ g: x.g, ids: [] }); parts.at(-1).ids.push(x.id); }
    return `<div class="col" role="presentation">${parts.map(({ g, ids }) => { const again = cols.slice(0, c).some((o) => o.some((x) => x.g === g)); return `<section${ids.every(out) ? ' class="out"' : ""}><h3${again ? ' aria-hidden="true"' : ""}><span>${esc(nm(g))}</span></h3><ul>${ids.filter((id) => N[id]).map((id, i) => `<li class="it${i % 2 && K > 1 ? " off" : ""}${on.has(id) ? "" : " lone"}${out(id) ? " out" : ""}" data-id="${id}">${mark(N[id])}<span class="w">${short(id)}</span></li>`).join("")}</ul>${last[g] === c ? dust(dots[g] || 0) : ""}</section>`; }).join("")}</div>`;
  }).join("");
  const rel = E.filter((e) => e.k === "rel").length, notes = [rel && !RUNNING() && S.tab === "all" && !S.bot && !S.scope ? `${plural(rel, "related link needs", "related links need")} no action.` : "", ST === "dropped" ? "2 suggestions are gone because their text changed after the last run." : ""].filter(Boolean);
  return `<div class="map${cur() ? " open" : ""}${RUNNING() ? " running" : ""}${TOTAL > WORDS ? " big" : ""}" style="--k:${cols.length}" data-k="${K}"><div class="back"${cur() ? " inert" : ""}><svg class="threads" aria-hidden="true"></svg><ul class="chips" aria-label="Suggestions"></ul><div class="cols">${html}</div></div>${cur() ? panel(cur()) : ""}</div>${notes.length ? `<div class="notes"${cur() ? " inert" : ""}>${notes.map((n) => `<p>${n}</p>`).join("")}</div>` : ""}`;
}
/** measures the words, then asks map.js for the lines */
function lines() {
  const back = $(".back"); if (!back || RUNNING()) return null;
  const o = back.getBoundingClientRect(), r = document.createRange(), box = {}, X = (x) => x - o.left, Y = (y) => y - o.top;
  const cols = $$(".col", back).map((col, c) => {
    const its = $$(".it", col).map((el) => { const m = $(".mk", el).getBoundingClientRect(), w = $(".w", el); r.selectNodeContents(w); const first = r.getClientRects()[0]; return (box[el.dataset.id] = { c, g: N[el.dataset.id].g, y: Y(m.top + m.height / 2), l: X(m.left) - 6, r: X(Math.min(first.right, w.getBoundingClientRect().right)) + 6 }); });
    const blocks = $$("h3, .it, .dust", col).map((el) => el.getBoundingClientRect()).map((b) => [Y(b.top), Y(b.bottom)]);
    return { x: X(col.getBoundingClientRect().left), l: Math.min(...its.map((i) => i.l), Infinity), r: Math.max(...its.map((i) => i.r), 0), blocks };
  });
  const pad = K === 1 ? 74 : 84;
  for (const c of cols) if (c.l === Infinity) { c.l = c.x + pad; c.r = c.l + 170; }
  const list = E.filter((e) => shown(e) && !e.ids.some((id) => S.gone.has(id)) && !(e.k === "rel" && K === 1)).map((e) => ({ id: e.id, pairs: e.k === "idea" ? e.ids.map((id) => [id, `d-${e.id}`]) : [e.ids], chip: e.k !== "rel" }));
  return { box, cols, list, out: route(box, list, cols, o.width, o.height, narrow() ? 46 : APART) };
}
function threads() {
  const m = lines(); if (!m) return;
  const by = (id) => E.find((e) => e.id === id);
  $(".threads").innerHTML = m.out.map((l) => `<path class="t-${by(l.id).k}" data-e="${l.id}" d="${l.d}"/>`).join("");
  const row = m.out.filter((l) => l.chip).sort((a, b) => a.chip.g - b.chip.g || a.chip.y - b.chip.y);
  $(".chips").innerHTML = row.map((l) => { const e = by(l.id); return `<li><button type="button" class="chip k-${e.k}" data-act="open" data-id="${e.id}" style="left:${l.chip.x}px;top:${l.chip.y}px" aria-label="${KIND[e.k]}: ${e.k === "idea" ? short(`d-${e.id}`) : e.ids.map(short).join(" and ")}">${KIND[e.k]}</button></li>`; }).join("");
  place();
}
/** the panel opens over its line, inside what is on screen */
function place() {
  const slip = $(".slip"), path = S.open && $(`.threads [data-e="${S.open}"]`); if (!slip || narrow()) return;
  const m = $(".map").getBoundingClientRect(), b = $(".body").getBoundingClientRect(), p = path?.getBBox() ?? { x: 0, y: 0, width: 0, height: 0 }, h = slip.offsetHeight, from = Math.max(0, b.top - m.top + 8), to = Math.max(from, b.bottom - m.top - h - 24);
  slip.style.top = `${Math.max(from, Math.min(to, p.y + p.height / 2 - h / 2))}px`;
  slip.style.left = `${Math.max(0, Math.min(m.width - slip.offsetWidth, p.x + p.width / 2 - slip.offsetWidth / 2))}px`;
}

// ---- the panel: one suggestion, full texts ----
function side(e, id, o) {
  const n = N[id], b = [], fate = o.keep.length || o.del.length ? `<span class="fate"><span class="f-keep">${KEEP}</span><span class="f-del">${DEL}</span></span>` : "";
  if (n.note) b.push(btn("Open note", "same", id, { name: `Open note: ${n.note}` }));
  if (o.keep.includes(id)) b.push(btn("Keep this one", "keep", id, { name: `Keep this one: ${n.t}` }));
  if (o.del.includes(id)) b.push(btn("Delete memory", "del", id, { name: `Delete memory: ${n.t}` }));
  if (o.open === id) b.push(btn("Open memory", "same", id, { name: `Open memory: ${n.t}` }));
  if (n.draft && o.add) b.push(btn("Add memory", "add", id));
  if ((n.draft || (o.edit && o.replaces.length === 1 && o.replaces[0] === id)) && !PART1) b.push(btn("Edit…", "edit", id));
  return `<div class="side" data-side="${id}">${meta(n)}${words(n)}${n.draft && o.add ? '<span class="meta">All chats will read it.</span>' : ""}${b.length || fate ? `<div class="pick">${b.join("")}${fate}</div>` : ""}</div>`;
}
const top2 = (label, act, title, by = "") => `<div class="hd">${`<button type="button" class="act bare" data-act="${act}">${I.back}${label}</button>`}</div><div class="ttl"><h3 id="ph">${title}</h3>${by}</div>`;
const tie = (e) => `<svg class="tie t-${e.k}" aria-hidden="true" viewBox="0 0 60 20" preserveAspectRatio="none"><path d="M0 10C20 -2 40 22 60 10"/></svg>`;
function panel(e) {
  const o = offers(e), wrap = (html, cls = "") => `<div class="slip ${cls}" role="group" aria-labelledby="ph" tabindex="-1">${html}</div>`;
  const kind = `<span class="kind k-${e.k}">${ln(e.k)}${KIND[e.k]}</span>`, by = '<span class="by">Suggested by Codex</span>';
  if (S.step === "ask") return wrap(ask(e, o, S.pick || o.ask[0]));
  if (S.step === "edit") return wrap(edit(e, o));
  if (S.step === "lost") return wrap(`${top2("Back to map", "close", kind, by)}<p class="warn" role="alert">${P.get("lost") === "deleted" ? "This memory was deleted after the run" : "This memory was edited after the run"}: “${short(e.ids[0])}”. Nothing was changed. Find links again to compare the new text.</p><div class="two">${side(e, e.ids[0], offers({ ...e, ids: [], k: "" }))}${tie(e)}${side(e, e.ids[1], offers({ ...e, ids: [], k: "" }))}</div>`);
  const out = e.k === "idea" ? "Dismiss idea" : "Dismiss, keep both";
  const does = PART1 ? "" : o.why || (o.keep.length ? `Keeping one deletes the other.${o.keep.some((id) => N[id].pin) ? " The pin moves to the one you keep." : ""}` : e.k === "idea" ? "You read the text and choose who reads it before it is saved." : e.k === "old" ? "The memory may be out of date." : "");
  const body = e.k === "idea"
    ? `<div class="two">${side(e, `d-${e.id}`, o)}${tie(e)}<div class="from"><span class="meta">Draft from ${plural(e.ids.length, "item")}</span>${e.ids.map((id) => `<div class="side">${meta(N[id])}${words(N[id])}${N[id].note ? `<div class="pick">${btn("Open note", "same", id, { name: `Open note: ${N[id].note}` })}</div>` : ""}</div>`).join("")}</div></div>`
    : `<div class="two">${side(e, e.ids[0], o)}${tie(e)}${side(e, e.ids[1], o)}</div>`;
  return wrap(`${top2("Back to map", "close", kind, by)}<p class="why">${esc(e.why)}</p>${body}<div class="foot"><span class="does">${does}</span><span class="pick">${o.edit && o.replaces.length === 2 ? btn("Edit…", "edit", e.id, { name: "Edit both into one memory" }) : ""}${btn(out, "dismiss", e.id)}</span></div>`);
}
/** the second press. Focus starts on Cancel */
function ask(e, o, id) {
  const beside = e.ids.some((x) => N[x].note), gone = beside || o.del.includes(id) ? (o.del[0]) : other(e, id), kept = other(e, gone), g = N[gone];
  const who = [loses.bots.length ? `${list(loses.bots)} can read this memory but not the note. ${loses.bots.length === 1 ? "It loses" : "They lose"} this text.` : "", loses.limited ? "The note is limited to some engines or chats. Others that read this memory lose this text." : ""].filter(Boolean).join(" ") || "Thoth couldn’t check who can read the note. Some bots may lose this text.";
  const [title, text] = beside ? ["Delete this memory? Not everyone who reads it can read the note.", who] : ["Delete this memory and keep the one from a file or web?", `The one you keep may hold text somebody else wrote. It keeps its “from file or web” tag.${g.pin ? " The pin does not move to it." : ""}`];
  return `<div class="ttl"><h3 id="ph">${title}</h3></div>${S.alert ? `<p class="warn" role="alert">${S.alert}</p>` : ""}<p class="why ui">${esc(text)}</p><div class="two"><div class="side"><b class="will del">${DEL}</b>${meta(g)}${words(g)}</div>${tie(e)}<div class="side"><b class="will">${KEEP}</b>${meta(N[kept])}${words(N[kept])}</div></div>
  <div class="foot"><span class="does">You can undo this until you leave this page.</span><span class="pick">${btn("Cancel", "cancel")}${btn("Delete memory", "sure", gone, { cls: "danger" })}</span></div>`;
}
const list = (names) => (names.length < 2 ? names.join("") : `${names.slice(0, -1).join(", ")} and ${names.at(-1)}`);
/** full texts of all that goes, one field, who reads it. What the last lines say follows the typing */
function edit(e, o) {
  const gone = o.replaces;
  S.text ??= e.draft ?? N[gone[0]].t;
  S.who ??= P.get("who") ?? gone.map((id) => N[id].g).find((g) => g !== "all") ?? (e.k === "idea" ? e.ids.map((id) => N[id].g).find((g) => BOTS[g]) : null) ?? "";
  return `<div class="ttl"><h3 id="ph">${gone.length === 2 ? "Edit both into one memory" : e.k === "idea" ? "Edit the new memory" : "Edit the memory"}</h3></div>${S.alert ? `<p class="warn" role="alert">${S.alert}</p>` : ""}<div class="two ed${gone.length ? "" : " solo"}">${gone.length ? `<div class="from"><b class="will del">${DEL}</b>${gone.map((id) => `<div class="side">${meta(N[id])}${words(N[id])}</div>`).join("")}</div><span></span>` : ""}<div class="side"><label class="will" for="tx">Will be saved</label><textarea id="tx" rows="${Math.min(12, Math.max(4, Math.ceil(S.text.length / 34)))}">${esc(S.text)}</textarea><label class="meta" for="wh">Who reads it</label><select id="wh" data-key="who">${S.who ? "" : '<option value="" selected>Choose…</option>'}${[["all", "All chats"], ...Object.entries(BOTS).map(([k, b]) => [k, b[0]])].map(([v, t]) => `<option value="${v}"${S.who === v ? " selected" : ""}>${esc(t)}</option>`).join("")}</select><p class="does" id="fx" aria-live="polite">${effect(e, gone)}</p></div></div>
  <div class="foot">${S.discard ? '<span class="does strong" role="alert">Discard your text?</span>' : `<span class="does">${gone.length ? "You can undo this until you leave this page." : ""}</span>`}<span class="pick">${S.discard ? btn("Keep editing", "stay") + btn("Discard", "discard", "", { cls: "danger" }) : btn("Cancel", "cancel") + btn(gone.length ? `Save and delete ${plural(gone.length, "memory", "memories")}` : "Save", "save", "", { cls: "quiet go", off: !S.who || !S.text.trim() })}</span></div>`;
}
/** 1. the tag, 2. who gains or loses it, 3. the pin: only the lines that say something */
function effect(e, gone) {
  const t = S.text.trim(), same = gone.find((id) => N[id].t === t), outside = same ? N[same].web : t === e.draft && tagged, out = [];
  if (!t) return "Write the text to save.";
  out.push(same ? (outside ? "Same text as the old memory, so it keeps its “from file or web” tag." : "") : t === e.draft ? (outside ? "This is Codex’s text and the run read your notes, so it is saved with the tag “from file or web”." : "This is Codex’s text, saved as a suggested memory.") : "You changed the text, so it is saved as yours, without a “from file or web” tag.");
  const had = new Set(gone.map((id) => N[id].g));
  if (!S.who) out.push("Choose who reads it to save.");
  else if (gone.length && S.who === "all" && !had.has("all")) out.push(`Every chat will read this, not only ${esc(nm([...had][0]))}.`);
  else if (gone.length && S.who !== "all" && had.has("all")) out.push(`Only ${esc(nm(S.who))} will read this. All other chats lose it.`);
  else out.push(S.who === "all" ? "Every chat will read this." : `Only ${esc(nm(S.who))} will read this.`);
  if (gone.some((id) => N[id].pin)) out.push(outside ? "The pin does not move to it." : "The pin moves to it.");
  return out.filter(Boolean).map((s) => `<span>${s}</span>`).join("");
}

// ---- after a press: one line that stays in view ----
const U = { edited: "Can’t undo: that memory was edited since then. Nothing was changed, your edit stays.", deleted: "Can’t undo: that memory was deleted since then. Nothing was changed.", back: "Can’t undo: the deleted memory is back already. Nothing was changed.", full: "Couldn’t undo: All chats has no room. Nothing was changed. Make room on the Memory page, then press Undo again." };
if (P.get("after")) { const k = P.get("after"); if (U[k]) { S.closed.add("test"); S.gone.add(E.find((e) => e.id === "test").ids[1]); S.line = { say: U[k], undo: k === "full" }; } else { S.gone.add("a4"); S.closed.add("node"); S.line = { say: `Deleted a stale memory: “${short("a4")}”${P.get("pin") ? ". It was pinned. The pin did not move." : ""}`, undo: 1 }; } }
const line = () => (S.line ? `<div class="line" role="status"><span>${S.line.say}</span>${S.line.undo ? btn("Undo", "undo") : ""}</div>` : "");

// ---- draw ----
const nav = `<nav class="nav" aria-label="Bots"><div class="nt0"></div><ul>${[["Default", "#d6b685"], ...Object.values(BOTS)].map(([n, c]) => `<li><i style="background:${c}"></i><span>${esc(n)}</span></li>`).join("")}</ul><div class="nb"><span class="icon">${I.mem}</span><span class="icon">${I.page}</span><span class="icon cur">${I.links}</span></div></nav>`;
const width = () => { const b = $(".body"); if (!b) return narrow() ? 1 : 3; const s = getComputedStyle(b); return b.clientWidth - parseFloat(s.paddingLeft) - parseFloat(s.paddingRight) >= WIDE ? 3 : 1; };
function draw(focus) {
  const y = $(".body")?.scrollTop, cover = cur() && narrow() ? " inert" : "";
  const html = () => `<div class="shell2">${nav}<section class="pane2"><header>${narrow() ? `<button type="button" class="icon" aria-label="Back to bots">${I.back}</button>` : ""}<h1>${brand}Thoth</h1><span>Links</span></header><div class="body"><div class="head"${cover}>${topBar()}${message()}</div>${map()}${line()}</div></section></div>`;
  $("#root").innerHTML = html();
  if (width() !== K) { K = width(); $("#root").innerHTML = html(); }
  if (y) $(".body").scrollTop = y;
  threads();
  if (S.lean) lean(S.lean);
  if (focus) $(focus)?.focus({ preventScroll: focus !== ".slip" || narrow() });
}
const calm = matchMedia("(prefers-reduced-motion: reduce)");
/** the two texts travel between the map and the panel; only they get a name, so 200 items cost the same as 4 */
function go(focus, ids = []) {
  const mark = () => ids.forEach((id) => { const el = $(`[data-side="${id}"]`) ?? $(`.it[data-id="${id}"]`); if (el) el.style.viewTransitionName = `i-${id}`; });
  if (!document.startViewTransition || calm.matches) return draw(focus);
  mark(); document.startViewTransition(() => { draw(focus); mark(); });
}
const tell = (s) => { $("#live").textContent = s; };
function lean(keep) { // pointing at or focusing a button shows what would happen to each text
  $$(".slip > .two > .side").forEach((s) => { s.dataset.fate = !keep ? "" : s.dataset.side === keep ? "keep" : "del"; });
}
const leaning = (el) => { const b = el?.closest?.('[data-act="keep"], [data-act="del"]'), e = cur(); return !b || !e ? null : b.dataset.act === "keep" ? b.dataset.id : other(e, b.dataset.id); };
const shut = () => { S.open = S.step = S.pick = S.lean = S.text = S.who = null; S.alert = ""; S.discard = 0; };
function done(say, ids, e) { const h = { ids, e: e.id }; S.hist.push(h); ids.forEach((id) => S.gone.add(id)); S.closed.add(e.id); shut(); S.line = { say, undo: 1 }; go('[data-act="undo"]'); }
function removed(e, id) { done(`Deleted ${e.k === "old" ? "a stale memory" : "a memory"}: “${short(id)}”${N[id].pin && !e.ids.some((x) => N[x].pin && x !== id) && N[other(e, id)]?.web ? ". It was pinned. The pin did not move." : ""}`, [id], e); }
const ACT = {
  open(id) { shut(); S.open = id; const e = cur(); go(".slip", nodes(e)); },
  close() { const e = cur(); shut(); go(`.chip[data-id="${e.id}"]`, nodes(e)); },
  keep(id) { const e = cur(); if (offers(e).ask.includes(id)) { S.step = "ask"; S.pick = id; go('[data-act="cancel"]'); } else removed(e, other(e, id)); },
  del(id) { const e = cur(); if (offers(e).ask.includes(id)) { S.step = "ask"; S.pick = id; go('[data-act="cancel"]'); } else removed(e, id); },
  sure(id) {
    if (P.get("moved") && !S.moved) { S.moved = 1; loses = LOSES.both; S.alert = MOVED; return go('[data-act="cancel"]'); }
    removed(cur(), id);
  },
  edit() { S.step = "edit"; go("#tx"); },
  cancel() { const e = cur(), was = S.step; if (was === "edit" && S.text !== (e.draft ?? N[offers(e).replaces[0]].t) && !S.discard) { S.discard = 1; return draw('[data-act="stay"]'); } const pick = S.pick; S.step = S.pick = S.text = S.who = null; S.alert = ""; S.discard = 0; go(was === "edit" ? '[data-act="edit"]' : `.slip [data-id="${pick}"]`); },
  stay() { S.discard = 0; draw("#tx"); }, discard() { ACT.cancel(); },
  save() { const e = cur(), o = offers(e); done(`${o.replaces.length ? (o.replaces.length === 2 ? "Merged two memories" : "Edited a memory") : "Added a memory"}: “${esc(S.text)}”`, o.replaces, e); },
  add() { const e = cur(); done(`Added a memory: “${esc(e.draft)}”`, [], e); },
  dismiss(id) { const e = cur(); S.closed.add(id); S.hist.push({ ids: [], e: id }); shut(); S.line = { say: e.k === "idea" ? "Dismissed the idea. Nothing was saved." : `Dismissed. Both are kept.`, undo: 1 }; go('[data-act="undo"]'); },
  undo() { const h = S.hist.pop(); S.line = null; if (h) { h.ids.forEach((id) => S.gone.delete(id)); S.closed.delete(h.e); tell("Undone."); } go(h ? `.chip[data-id="${h.e}"]` : ".tabs button"); },
  tab(id) { S.tab = id; shut(); draw(`[data-act="tab"][data-id="${id}"]`); tell(plural(E.filter((e) => e.k !== "rel" && shown(e)).length, "suggestion")); },
  clear() { S.tab = "all"; S.bot = S.scope = ""; draw(".tabs button"); },
  run() { S.say = "running"; shut(); S.line = null; draw('[data-act="cancelrun"]'); }, cancelrun() { S.say = ""; draw('[data-act="run"]'); tell("Stopped. Nothing was changed."); }, reread() { S.say = ""; draw(".tabs button"); },
  same() { S.line = { say: "Opens the Notes or Memory page. Not in this mock." }; draw(); },
};
const MOVED = "Who can read the note changed while you were deciding. Nothing was deleted. Read the new list.";
if (P.get("moved") === "shown") { loses = LOSES.both; S.alert = MOVED; S.moved = 1; }
document.addEventListener("click", (ev) => { const b = ev.target.closest("[data-act]"); if (b) return b.disabled || ACT[b.dataset.act](b.dataset.id); if (S.open && !S.step && !ev.target.closest(".slip, select, label")) ACT.close(); });
document.addEventListener("change", (ev) => { const k = ev.target.dataset?.key; if (!k) return; S[k] = ev.target.value; if (k === "who") return draw("#wh"); shut(); draw(`[data-key="${k}"]`); });
document.addEventListener("input", (ev) => { if (ev.target.id !== "tx") return; S.text = ev.target.value; const e = cur(); $("#fx").innerHTML = effect(e, offers(e).replaces); $('[data-act="save"]').disabled = !S.who || !S.text.trim(); });
document.addEventListener("pointerover", (ev) => { if (ev.pointerType === "mouse" && S.open && !S.step) lean(leaning(ev.target) ?? leaning(document.activeElement)); if (ev.pointerType === "mouse") lit(ev.target); });
document.addEventListener("focusin", (ev) => { if (S.open && !S.step) lean(leaning(ev.target)); lit(ev.target); });
/** a chip under the pointer or in focus lights its line and its texts */
function lit(el) {
  const id = el?.closest?.(".chip")?.dataset.id ?? document.activeElement?.closest?.(".chip:focus-visible")?.dataset.id, back = $(".back"); if (!back) return;
  const e = E.find((x) => x.id === id), on = e ? nodes(e) : []; back.classList.toggle("lit", !!e);
  $$(".threads path").forEach((p) => p.classList.toggle("on", p.dataset.e === id)); $$(".it").forEach((i) => i.classList.toggle("on", on.includes(i.dataset.id)));
}
document.addEventListener("keydown", (ev) => { if (ev.key === "Escape" && S.open) S.discard ? ACT.stay() : S.step && S.step !== "lost" ? ACT.cancel() : ACT.close(); });
let w = innerWidth; addEventListener("resize", () => { if (innerWidth !== w) { w = innerWidth; draw(); } });
draw(S.step === "ask" ? '[data-act="cancel"]' : S.open ? ".slip" : ""); document.fonts.ready.then(() => { threads(); if (S.lean) lean(S.lean); });
