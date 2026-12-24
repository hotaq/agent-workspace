// S34 Links: where the map puts words and lines. Pure and without a dependency: the same input gives the same map.
// The browser lays out the words in columns, so words never meet. Lines live in the gutters between the columns and in
// the free bands between two items, so no line crosses words. Dev can move both functions to layout.ts as they are.
const WIDE = 760; // px of the pane from which the map has 3 columns; below it 1
const WORDS = 24; // up to this many items every item shows its words; above it an item without a link is a dot
const WHOLE = 6; // a group kind is split over two columns only when a column would hold more items than this
const LANE = 12, LANES = 8; // px between two lines side by side, and how many fit; more share the last lane
const CHIP = 37, APART = 32; // half a chip's width, and px between the middles of two chips

/** groups: [{ id, kind: 0 All chats | 1 bots and ideas | 2 notes, items: [id] }] in page order. links: [{ ids }], surest first.
 * Returns the columns, each a list of { g, id }. Items with a link come first, in the order of the links. */
function columns(groups, links, k) {
  const rank = {};
  links.forEach((l, i) => l.ids.forEach((id) => { rank[id] ??= i; }));
  const kinds = [0, 1, 2].map((c) => groups.filter((g) => g.kind === c).flatMap((g) => [...g.items].sort((a, b) => (rank[a] ?? 1e9) - (rank[b] ?? 1e9)).map((id) => ({ g: g.id, id }))));
  if (k === 1) return [kinds.flat()];
  const share = kinds.map((list) => +(list.length > 0));
  // a kind that is missing gives its column to the longest one, which goes on in it like a newspaper; a short one stays whole
  for (let free = k - share.reduce((a, b) => a + b); free > 0; free--) {
    const long = kinds.reduce((best, l, i) => (l.length / (share[i] || 1) > kinds[best].length / (share[best] || 1) ? i : best), 0);
    if (kinds[long].length / share[long] > WHOLE) share[long]++;
  }
  return kinds.flatMap((list, c) => Array.from({ length: share[c] }, (_, s) => list.filter((_, i) => Math.floor((i * share[c]) / list.length) === s))).filter((c) => c.length);
}

/** box: { id: { c, g, y, l, r } } column, group, the first line's middle, where a line may start left and right.
 * cols: [{ x, l, r, blocks: [[top, bottom]] }] the column's left edge, its words' left and right edge, what stands in it.
 * links: [{ id, pairs: [[a, b]], chip }]. Returns [{ id, d, chip }] */
function route(box, links, cols, width, height, apart = APART) {
  if (!cols.length) return [];
  const one = cols.length === 1;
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
  // lanes: the shortest run gets the lane nearest the words, so that loops lie inside each other
  const span = (r) => Math.abs(r.y2 - r.y1), lo = (r) => Math.min(r.y1, r.y2), hi = (r) => Math.max(r.y1, r.y2);
  gut.forEach(([from, to], g) => {
    const mine = runs.filter((r) => r.g === g).sort((a, b) => span(a) - span(b));
    mine.forEach((r, i) => {
      const near = new Set(mine.slice(0, i).filter((o) => lo(o) < hi(r) + 8 && hi(o) > lo(r) - 8).map((o) => o.lane));
      r.lane = 0;
      while (near.has(r.lane) && r.lane < LANES - 1) r.lane++; // ponytail: from the 9th on they share a lane; the lit line tells them apart
    });
    const n = Math.max(1, ...mine.map((r) => r.lane + 1)), step = n > 1 ? Math.min(LANE, (to - from - 24) / (n - 1)) : 0;
    for (const r of mine) r.x = (from + to) / 2 + (one && g === 1 ? -1 : 1) * ((n - 1) / 2 - r.lane) * step;
  });
  // chips: on their own line, never on another chip, and where the fewest other lines pass
  const chips = [];
  for (const l of links.filter((l) => l.chip)) l.run = runs.filter((r) => r.l === l).reduce((best, r) => (!best || span(r) > span(best) ? r : best), null);
  for (const l of links.filter((l) => l.chip && l.run).sort((a, b) => span(a.run) - span(b.run))) {
    const { run } = l, [from, to] = gut[run.g], x = Math.min(Math.max(run.x, from + CHIP), to - CHIP), mid = (run.y1 + run.y2) / 2;
    const spots = (gap, over) => { const ys = []; for (let d = 0; d <= span(run) / 2 + over; d += 4) ys.push(mid + d, mid - d); return ys.filter((y) => y > 12 && chips.every((c) => c.g !== run.g || Math.abs(c.y - y) >= gap)); };
    const cost = (y) => Math.abs(y - mid) + 60 * runs.filter((r) => r.g === run.g && r.l !== l && ((lo(r) < y + 12 && hi(r) > y - 12 && Math.abs(r.x - x) < CHIP) || Math.abs(r.y1 - y) < 12 || Math.abs(r.y2 - y) < 12)).length;
    const free = [spots(apart, 0), spots(APART, 0), spots(APART, 400)].find((s) => s.length) ?? [mid];
    chips.push({ g: run.g, x, y: free.reduce((best, y) => (cost(y) < cost(best) ? y : best)), l });
  }
  const at = (n) => Math.round(n * 10) / 10;
  // in from x1 level to the lane, along it, and out level to x2
  const bend = (x1, x2, r) => {
    const s = Math.sign(r.y2 - r.y1), ry = Math.min(span(r) / 2, 70);
    if (span(r) < 2) return `H${at(x2)}`;
    return `H${at(x1)}C${at(x1 + (r.x - x1) * 0.6)} ${at(r.y1)} ${at(r.x)} ${at(r.y1 + s * ry * 0.4)} ${at(r.x)} ${at(r.y1 + s * ry)}V${at(r.y2 - s * ry)}C${at(r.x)} ${at(r.y2 - s * ry * 0.4)} ${at(x2 + (r.x - x2) * 0.6)} ${at(r.y2)} ${at(x2)} ${at(r.y2)}`;
  };
  return links.map((l) => ({
    id: l.id,
    d: ways.filter((w) => w.l === l).map(({ p, q, right, runs }) => {
      if (p.c === q.c) { const e = right ? cols[0].r : cols[p.c].l, side = right ? "r" : "l"; return `M${at(p[side])} ${at(p.y)}${bend(e, e, runs[0])}H${at(q[side])}`; }
      return `M${at(p.r)} ${at(p.y)}${runs.map((r) => bend(gut[r.g][0], gut[r.g][1], r)).join("")}H${at(q.l)}`;
    }).join(""),
    chip: chips.find((c) => c.l === l),
  }));
}
