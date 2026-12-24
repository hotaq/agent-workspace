// S34 Links: where the map puts words and lines. Pure and without a dependency: the same input gives the same map.
// The browser lays out the words in columns, so words never meet. Lines live in the gutters between the columns and in
// the free bands between two items, so no line crosses words. Dev can move both functions to layout.ts as they are.
const WIDE = 760; // px of the pane from which the map has 3 columns; below it 1
const WORDS = 24; // up to this many items every item shows its words; above it an item without a link is a dot
const WHOLE = 6; // a group kind is split over two columns only when a column would hold more items than this
const FEW = 4; // up to this many long lines are drawn at rest; with more, every long one becomes a label at both its ends
const LANE = 12, LANES = 8; // px between two lines side by side, and how many fit; more share the last lane
const HIGH = 12, APART = 32; // half a label's height, and px between the middles of two labels

/** The order inside each group: items of a suggestion side by side, and near the items they have a line to in other groups.
 * Then the items that only a related link joins, then the rest: a related link never moves an item of a suggestion.
 * An item never leaves its group and the groups keep their order. groups and links as in columns(). */
function arrange(groups, links, k) {
  const some = (chip) => links.filter((l) => !l.chip !== chip).flatMap((l) => l.pairs), pairs = some(true), related = some(false), home = {}, rank = {};
  groups.forEach((g) => g.items.forEach((id) => { home[id] = g.id; }));
  [...pairs, ...related].forEach(([a, b], i) => { rank[a] ??= i; rank[b] ??= i; });
  const tier = (id) => (rank[id] === undefined ? 2 : rank[id] < pairs.length ? 0 : 1);
  const mates = (id, same) => (tier(id) ? related : pairs).flatMap(([a, b]) => (a === id ? [b] : b === id ? [a] : [])).filter((o) => home[o] && (home[o] === home[id] && tier(o) === tier(id)) === same);
  // units: items of one group that a line joins, in a chain, surest first
  let now = groups.map((g) => {
    const left = [...g.items].sort((a, b) => (rank[a] ?? 1e9) - (rank[b] ?? 1e9)), units = [];
    while (left.length) {
      const unit = [], add = (id) => { left.splice(left.indexOf(id), 1); unit.push(id); mates(id, true).forEach((o) => left.includes(o) && add(o)); };
      const chain = new Set([left[0]]); chain.forEach((id) => mates(id, true).forEach((o) => chain.add(o)));
      add([...chain].find((id) => mates(id, true).length < 2) ?? left[0]);
      units.push(unit);
    }
    return units;
  });
  // where every item stands in its column, and how long all the lines are then
  const places = (list) => { const at = {}, n = [0, 0, 0]; list.forEach((units, i) => { const c = k === 1 ? 0 : groups[i].kind; n[c]++; units.flat().forEach((id) => { at[id] = n[c]++; }); }); return at; };
  const long = (list) => { const at = places(list); return pairs.reduce((sum, [a, b]) => sum + (home[a] && home[b] ? Math.abs(at[a] - at[b]) : 0), 0); };
  let best = now, least = long(now);
  for (let turn = 0; turn < 8; turn++) {
    for (let g = 0; g < now.length; g++) {
      const at = places(now), mean = (list) => list.reduce((a, b) => a + b, 0) / list.length;
      const key = new Map(now[g].map((u) => { const far = u.flatMap((id) => mates(id, false)); return [u, mean((far.length ? far : u).map((id) => at[id]))]; }));
      now = now.with(g, [...now[g]].sort((a, b) => tier(a[0]) - tier(b[0]) || key.get(a) - key.get(b)));
    }
    const l = long(now); if (l < least) { best = now; least = l; }
  }
  return groups.map((g, i) => ({ ...g, items: best[i].flat() }));
}

/** groups: [{ id, kind: 0 All chats | 1 bots and ideas | 2 notes, items: [id] }] in page order. links: [{ id, pairs: [[a, b]], chip }], surest first.
 * Returns the columns, each a list of { g, id }. */
function columns(groups, links, k) {
  const near = arrange(groups, links, k);
  const kinds = [0, 1, 2].map((c) => near.filter((g) => g.kind === c).flatMap((g) => g.items.map((id) => ({ g: g.id, id }))));
  if (k === 1) return [kinds.flat()];
  const share = kinds.map((list) => +(list.length > 0));
  // a kind that is missing gives its column to the longest one, which goes on in it like a newspaper; a short one stays whole
  for (let free = k - share.reduce((a, b) => a + b); free > 0; free--) {
    const long = kinds.reduce((best, l, i) => (l.length / (share[i] || 1) > kinds[best].length / (share[best] || 1) ? i : best), 0);
    if (kinds[long].length / share[long] > WHOLE) share[long]++;
  }
  return kinds.flatMap((list, c) => Array.from({ length: share[c] }, (_, s) => list.filter((_, i) => Math.floor((i * share[c]) / list.length) === s))).filter((c) => c.length);
}

/** The links that are not drawn at rest. A short line joins two neighbours of one group and is always drawn; long ones only when they are few. */
function apart(cols, links) {
  const at = {}; cols.forEach((col, c) => col.forEach((x, i) => { at[x.id] = { c, i, g: x.g }; }));
  const long = (l) => l.pairs.filter(([a, b]) => { const p = at[a], q = at[b]; return p && q && !(p.c === q.c && p.g === q.g && Math.abs(p.i - q.i) === 1); }).length;
  return new Set(links.filter((l) => l.chip).reduce((n, l) => n + long(l), 0) > FEW ? links.filter(long).map((l) => l.id) : []);
}

/** box: { id: { c, g, y, l, r } } column, group, the first line's middle, where a line may start left and right.
 * cols: [{ x, l, r, blocks: [[top, bottom]] }] the column's left edge, its words' left and right edge, what stands in it.
 * links: [{ id, pairs: [[a, b]], chip }], chip: half the label's width, 0 for none (related). Returns [{ id, d, chip, hide }];
 * hide: a related line that a label is in the way of. It shows only while it is lit */
function route(box, links, cols, width, height, gap = APART) {
  if (!cols.length) return [];
  const one = cols.length === 1;
  links = [...links.filter((l) => l.chip), ...links.filter((l) => !l.chip)]; // suggestions choose their way first
  const gut = [...cols.map((c) => [c.x, c.l]), [cols.at(-1).r, width]];
  const taken = cols.map(() => []);
  // through a column: the free band that makes the shortest way, 7 px from the next line in it
  const band = (c, y1, y2) => {
    const edges = [0, ...cols[c].blocks.flat(), Math.max(height, cols[c].blocks.at(-1)[1] + 40)], ys = [];
    for (let i = 0; i < edges.length; i += 2) for (let y = edges[i] + 7; y <= edges[i + 1] - 7; y += 7) if (taken[c].every((t) => Math.abs(t - y) >= 7)) ys.push(y);
    const cost = (y) => Math.abs(y - y1) + Math.abs(y - y2);
    const y = ys.reduce((best, y) => (cost(y) < cost(best) ? y : best), ys[0] ?? edges.at(-1));
    taken[c].push(y);
    return y;
  };
  const runs = [], ways = [];
  for (const l of links) for (let [a, b] of l.pairs) {
    let p = box[a], q = box[b];
    if (!p || !q) continue;
    if (p.c > q.c || (p.c === q.c && p.y > q.y)) [p, q] = [q, p];
    const way = { l, p, q, runs: [] };
    const run = (g, y1, y2) => { const r = { g, y1, y2, l }; way.runs.push(r); runs.push(r); };
    if (p.c === q.c) run((way.right = one && p.g !== q.g) ? 1 : p.c, p.y, q.y);
    else for (let c = p.c + 1, y = p.y; c <= q.c; c++) { const to = c === q.c ? q.y : band(c, y, q.y); run(c, y, to); y = to; }
    ways.push(way);
  }
  // lanes: the shortest run gets the lane nearest the words, so that loops lie inside each other. Related ones take what is left
  const span = (r) => Math.abs(r.y2 - r.y1), lo = (r) => Math.min(r.y1, r.y2), hi = (r) => Math.max(r.y1, r.y2);
  gut.forEach(([from, to], g) => {
    const mine = runs.filter((r) => r.g === g).sort((a, b) => !a.l.chip - !b.l.chip || span(a) - span(b)), first = mine.filter((r) => r.l.chip);
    mine.forEach((r, i) => {
      const near = new Set(mine.slice(0, i).filter((o) => lo(o) < hi(r) + 8 && hi(o) > lo(r) - 8).map((o) => o.lane));
      r.lane = 0;
      while (near.has(r.lane) && r.lane < LANES - 1) r.lane++; // ponytail: from the 9th on they share a lane; the lit line tells them apart
    });
    const n = Math.max(1, ...(first.length ? first : mine).map((r) => r.lane + 1)), step = n > 1 ? Math.min(LANE, (to - from - 24) / (n - 1)) : 0;
    for (const r of mine) r.x = Math.min(to - 12, Math.max(from + 12, (from + to) / 2 + (one && g === 1 ? -1 : 1) * ((n - 1) / 2 - r.lane) * (step || LANE)));
  });
  const at = (n) => Math.round(n * 10) / 10;
  const out = links.map((l) => ({ id: l.id, l, d: "", dots: [] }));
  for (const { l, p, q, right, runs } of ways) {
    const o = out.find((x) => x.l === l); let x = 0, y = 0;
    const move = (nx, ny) => { x = nx; y = ny; o.d += `M${at(x)} ${at(y)}`; };
    const line = (nx, ny) => { const n = Math.ceil(Math.hypot(nx - x, ny - y) / 6); for (let i = 0; i <= n; i++) o.dots.push([x + ((nx - x) * i) / (n || 1), y + ((ny - y) * i) / (n || 1)]); o.d += ny === y ? `H${at(nx)}` : nx === x ? `V${at(ny)}` : `L${at(nx)} ${at(ny)}`; x = nx; y = ny; };
    const curve = (x1, y1, x2, y2, nx, ny) => { for (let i = 1; i < 16; i++) { const t = i / 16, u = 1 - t, mix = (a, b, c, d) => u * u * u * a + 3 * u * u * t * b + 3 * u * t * t * c + t * t * t * d; o.dots.push([mix(x, x1, x2, nx), mix(y, y1, y2, ny)]); } o.d += `C${[x1, y1, x2, y2, nx, ny].map(at).join(" ")}`; x = nx; y = ny; };
    // in from x1 level to the lane, along it, and out level to x2
    const bend = (x1, x2, r) => {
      const s = Math.sign(r.y2 - r.y1), ry = Math.min(span(r) / 2, 70);
      if (span(r) < 2) return line(x2, r.y2);
      line(x1, r.y1); curve(x1 + (r.x - x1) * 0.6, r.y1, r.x, r.y1 + s * ry * 0.4, r.x, r.y1 + s * ry);
      line(r.x, r.y2 - s * ry); curve(r.x, r.y2 - s * ry * 0.4, x2 + (r.x - x2) * 0.6, r.y2, x2, r.y2);
    };
    if (p.c === q.c) { const e = right ? cols[0].r : cols[p.c].l, side = right ? "r" : "l"; move(p[side], p.y); bend(e, e, runs[0]); line(q[side], q.y); }
    else { move(p.r, p.y); for (const r of runs) bend(gut[r.g][0], gut[r.g][1], r); line(q.l, q.y); }
  }
  // labels: on their own line, never on words, on another label or on another suggestion's line. A related line gives way instead. One may stand out of the gutter, in the free band between two items
  const chips = [], EDGE = 4;
  const open = (c, y) => !cols[c] || cols[c].blocks.every(([top, bottom]) => y + HIGH <= top || y - HIGH >= bottom);
  for (const o of out.filter((o) => o.l.chip && o.dots.length)) o.runs = runs.filter((r) => r.l === o.l).sort((a, b) => span(b) - span(a));
  for (const o of out.filter((o) => o.runs).sort((a, b) => span(a.runs[0]) - span(b.runs[0]))) {
    let best = null; const half = o.l.chip;
    // the longest upright part first; another one only when that leaves no free place
    for (const run of o.runs) {
      const [from, to] = gut[run.g], mid = (run.y1 + run.y2) / 2;
      const others = out.filter((x) => x !== o && x.l.chip).map((x) => x.dots.filter(([x, y]) => x > from - 2 * half && x < to + 2 * half && y > lo(run) - 60 && y < hi(run) + 60));
      for (let dy = 0; dy <= span(run) / 2; dy += 4) for (const y of dy ? [mid + dy, mid - dy] : [mid]) for (let dx = 0; dx <= half - EDGE; dx += 4) for (const x of dx ? [run.x + dx, run.x - dx] : [run.x]) {
        if (x - half < 0 || x + half > width || (x - half < from && !open(run.g - 1, y)) || (x + half > to && !open(run.g, y))) continue;
        if (chips.some((c) => Math.abs(c.y - y) < gap && Math.abs(c.x - x) < c.half + half + 4)) continue;
        const cost = dy / 2 + dx + 1000 * others.filter((dots) => dots.some(([a, b]) => Math.abs(a - x) < half + 4 && Math.abs(b - y) < HIGH + 4)).length;
        if (!best || cost < best.cost) best = { g: run.g, x, y, cost };
      }
      if (best?.cost < 1000) break;
    }
    // over: no free place, so this link needs a label at both ends instead
    const run = o.runs[0]; best ??= { g: run.g, x: run.x, y: (run.y1 + run.y2) / 2, cost: 1000 };
    chips.push({ ...best, half, l: o.l, over: best.cost >= 1000 });
  }
  const met = (dots) => dots.some(([x, y]) => chips.some((c) => Math.abs(x - c.x) < c.half + 4 && Math.abs(y - c.y) < HIGH + 4));
  return out.map(({ id, l, d, dots }) => ({ id, d, chip: chips.find((c) => c.l === l), hide: !l.chip && met(dots) }));
}
