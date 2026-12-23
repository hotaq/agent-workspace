// Dev-only page: every S34 PR 3 state on the real tokens.css + app.css. Sample data only (made-up bots, memories and notes).
// `npx vite` → /links.html#results; states: results, map, few, zero, never, running, none, error, error-first, large, group, left-one,
// left-many, dismissed, nomatch, unread. The build only has index.html, so this never ships.
import { useState } from "react";
import { createRoot } from "react-dom/client";
import "../styles/tokens.css";
import "../styles/app.css";
import { B } from "../copy/bots.ts";
import { T } from "../copy/strings.ts";
import { BackButton, BotList, type BotRowData, BotsTop } from "../features/bots/BotsLook.tsx";
import type { ItemLink, LinkBot, LinkFilter, LinkGroup, LinkItem, LinksLookProps, Spots } from "../features/links/LinksLook.tsx";
import { LinksPage } from "../features/links/LinksPage.tsx";
import { Glyph } from "../ui/icons.tsx";

const no = () => {};
const state = location.hash.slice(1) || "results";
const narrow = innerWidth <= 560;
document.documentElement.dataset.titlebar = "overlay";

const ROWS: BotRowData[] = [
  { id: "default", name: "Default", role: "General", colour: 8, time: "9:40", preview: "Ran the tests: 41 passed, 0 failed." },
  { id: "research", name: "Research", role: "Research", colour: 2, time: "9:12", preview: "Two papers disagree on the sample size." },
  { id: "review", name: "Code review", role: "Code", colour: 3, time: "8:15", preview: "Two comments on the login page." },
  { id: "thesis", name: "Thesis helper", role: "Thesis", colour: 6, time: "Yesterday", preview: "Chapter 2 is three pages long." },
  { id: "trip", name: "Trip planner", role: "Planning", colour: 1, time: "Dec 17", preview: "Three days, one bag." },
  { id: "cooking", name: "Cooking", role: "Cooking", colour: 4, time: "Dec 15", preview: "Bread that rises overnight." },
];
const bot = (id: string): LinkBot => ROWS.find((r) => r.id === id)!;
const PACKING = `Packing for Berlin, December

Clothes
- 4 shirts, 2 jumpers, 1 warm coat
- thermal socks, gloves, scarf, hat
- walking shoes and one smarter pair
- rain jacket, folded at the top of the bag`;
const memory = (ref: string, where: LinkItem["where"], text: string, more?: Partial<LinkItem>): LinkItem => ({ ref, kind: "memory", where, text, ...more });
const note = (ref: string, folder: string, title: string, text: string, more?: Partial<LinkItem>): LinkItem => ({ ref, kind: "note", where: { folder }, title, text, ...more });
const ITEMS: Record<string, LinkItem> = Object.fromEntries([
  memory("i1", "all", "Answer in short bullet points."),
  memory("i2", "all", "Use metric units."),
  memory("i3", { bot: bot("review") }, "Run the tests before saying a fix works.", { pinned: true }),
  memory("i4", { bot: bot("review") }, "Always run the tests before calling something fixed."),
  memory("i5", { bot: bot("research") }, "The thesis deadline is March 14.", { outside: true }),
  memory("i6", "all", "The thesis deadline is March 21."),
  memory("i7", { bot: bot("trip") }, "Prefer trains over flights inside Europe."),
  memory("i8", "all", "Project demo-app uses Node 18."),
  note("i9", "Study", "Thesis plan", "Chapter 2 draft by Feb 1, full draft by the deadline."),
  note("i10", "Work", "demo-app upgrade log", "Dec 10: moved demo-app to Node 22. All tests pass."),
  note("i11", "Home", "Berlin trip", "Berlin, 9th to 12th. Train from Prague on the 9th."),
  note("i12", "Study", "Sample size papers", "Lee 2021 used 120 people, Ortiz 2023 used 80.", { outside: true }),
  note("i13", "Work", "Testing checklist", "1. Run the tests. 2. Check the build on iPad. 3. Read the diff once more."),
  note("i14", "Home", "Berlin packing list", "Coat, gloves, scarf, walking shoes.\nPassport, train tickets, insurance card.\nPhone charger and power bank.\nTea for the hosts."),
  note("i15", "Home", "Packing for Berlin", PACKING, { read: { chars: 1000, of: 1475 } }),
].map((i) => [i.ref, i]));
const LINKS: ItemLink[] = [
  { id: "c1", kind: "conflict", refs: ["i5", "i6"], why: "Two thesis deadlines: March 14 and March 21." },
  { id: "d1", kind: "duplicate", refs: ["i3", "i4"], why: "Both say to run the tests before calling a fix done." },
  { id: "d2", kind: "duplicate", refs: ["i14", "i15"], why: "Both are packing lists for the same trip to Berlin." },
  { id: "s1", kind: "stale", refs: ["i8", "i10"], why: "The upgrade log says demo-app moved to Node 22 on Dec 10." },
  { id: "x1", kind: "idea", refs: ["i9", "i12"], draft: "Chapter 2 sources: Lee 2021 (120 people) and Ortiz 2023 (80) disagree on sample size." },
  ...([["i3", "i13"], ["i5", "i9"], ["i6", "i9"], ["i9", "i12"], ["i7", "i11"]] as const).map((refs, n): ItemLink => ({ id: `r${n}`, kind: "related", refs: [...refs] })),
];
const SPOTS: Spots = { i3: [66, 12], i4: [86, 27], i13: [60, 36], i8: [36, 24], i10: [40, 48], i5: [16, 42], i6: [16, 64], i9: [40, 62], i12: [24, 80], x1: [52, 74], i7: [84, 48], i14: [58, 54], i15: [76, 80], i11: [84, 65] };
const GROUPS: LinkGroup[] = [{ id: "g1", name: "Thesis", count: 46, at: [22, 32] }, { id: "g2", name: "demo-app", count: 61, at: [70, 26] }, { id: "g3", name: "Travel", count: 22, at: [74, 74] }, { id: "g4", name: "Cooking", count: 18, at: [36, 78] }];
const GROUP_LINKS: [string, string][] = [["g1", "g2"], ["g2", "g3"], ["g1", "g4"]];
/** 200+ items: the same few cards again, as many as a run may return */
const MANY: ItemLink[] = [
  ...(["conflict", "duplicate", "stale", "idea"] as const).flatMap((kind) => {
    const of = LINKS.filter((l) => l.kind === kind);
    return Array.from({ length: { conflict: 3, duplicate: 14, stale: 9, idea: 4 }[kind] }, (_, n) => ({ ...of[n % of.length], id: `${kind}${n}` }));
  }),
  ...Array.from({ length: 120 }, (_, n): ItemLink => ({ id: `rel${n}`, kind: "related", refs: ["i5", "i9"] })),
];
const IN_GROUP: Record<string, string[]> = { g1: ["i5", "i6", "i9", "i12", "x1"], g2: ["i3", "i4", "i8", "i10", "i13"], g3: ["i7", "i11", "i14", "i15"], g4: [] };

const RUN = { engine: "Codex", counts: { memories: 8, notes: 7, reads: 15 }, bots: ROWS } as const;
const LAST = { when: "today 9:42" };
const DATA = { links: LINKS, spots: SPOTS, unlinked: 2 };
const STATES: Record<string, LinksLookProps> = {
  results: { ...RUN, ...DATA, last: LAST },
  few: { ...RUN, counts: { memories: 2, notes: 1, reads: 3 } },
  zero: { ...RUN, counts: { memories: 0, notes: 0, reads: 0 } },
  never: RUN,
  running: { ...RUN, spots: Object.fromEntries(Object.entries(SPOTS).filter(([id]) => id !== "x1")), running: true, last: LAST },
  none: { ...RUN, last: { ...LAST, items: 15 } },
  error: { ...RUN, ...DATA, last: LAST, error: { when: "10:05", reason: "The request timed out after 2 minutes." } },
  "error-first": { ...RUN, error: { when: "10:05", reason: "The request timed out after 2 minutes." } },
  large: { ...RUN, counts: { memories: 90, notes: 150, reads: 200 }, links: MANY, last: { ...LAST, read: 200, of: 240 }, groups: GROUPS, groupLinks: GROUP_LINKS, unlinked: 93 },
  "left-one": { ...RUN, ...DATA, last: LAST, leftOut: 1 },
  "left-many": { ...RUN, ...DATA, last: LAST, leftOut: 12 },
  dismissed: { ...RUN, ...DATA, links: LINKS.filter((l) => l.kind === "related"), dismissed: 5, last: LAST },
  nomatch: { ...RUN, ...DATA, last: LAST },
  unread: {}, // before the counts are read
};
STATES.map = STATES.results;
STATES.group = STATES.large;

/** Stands in for the logic of the next PRs: enough to press everything */
function Sample() {
  const start = STATES[state] ?? STATES.results;
  const [gone, setGone] = useState<string[]>([]);
  const [running, setRunning] = useState(!!start.running);
  const [group, setGroup] = useState<string | null>(state === "group" ? "g1" : null);
  const [filter, setFilter] = useState<LinkFilter>({ bot: state === "nomatch" ? "cooking" : null, scope: "both" });
  const fits = (ref: string) => {
    const { kind, where } = ITEMS[ref];
    return (filter.scope === "both" || filter.scope === kind) && (!filter.bot || where === "all" ? !filter.bot || filter.bot !== "cooking" : "bot" in where && where.bot.id === filter.bot);
  };
  const inGroup = (l: ItemLink) => group === null || l.refs.every((r) => IN_GROUP[group].includes(r));
  const links = start.links?.filter((l) => !gone.includes(l.id) && l.refs.some(fits) && inGroup(l));
  const spots = group === null ? start.spots : Object.fromEntries(Object.entries(SPOTS).filter(([id]) => IN_GROUP[group].includes(id)));
  return (
    <LinksPage behind={false} narrow={narrow} onClose={no} toolbar={narrow ? <BackButton onBack={no} /> : undefined}
      {...start} items={ITEMS} links={links} spots={spots} group={group} unlinked={group === null ? start.unlinked : 0} dismissed={(start.dismissed ?? 0) + gone.length} running={running} filter={filter} onFilter={setFilter}
      onGroup={start.groups && setGroup} onFind={() => setRunning(true)} onCancel={() => setRunning(false)} onRetry={() => setRunning(true)} onDismiss={(id) => setGone([...gone, id])} onOpenNote={no} />
  );
}

createRoot(document.getElementById("root")!).render(
  <div className="shell" data-narrow={narrow || undefined} data-lights={narrow ? "header" : "list"}>
    {/* drawn here only: macOS draws them over the real window */}
    <svg className="lights" viewBox="0 0 54 14" width="54" height="14" aria-hidden="true" style={{ position: "absolute", zIndex: 9, left: 12, top: 13 }}><circle cx="7" cy="7" r="6" fill="#ff5f57" /><circle cx="27" cy="7" r="6" fill="#febc2e" /><circle cx="47" cy="7" r="6" fill="#28c840" /></svg>
    {!narrow && (
      <nav className="chats bots" aria-label={B.list}>
        <BotsTop query="" onQuery={no} onNew={no} creating={false} canCreate />
        <BotList bots={ROWS} current={null} tab="all" hidden={0} onTab={no} onOpen={no} onRetry={no} onPin={no} />
        <div className="chats-bottom">
          <button type="button" className="icon memory-entry" aria-label="Memory" title="Memory"><Glyph name="file" /></button>
          <button type="button" className="icon memory-entry notes-entry" aria-label={T.notes.page} title={T.notes.page}><Glyph name="note" /></button>
          <button type="button" className="icon memory-entry notes-entry" aria-label={T.links.page} title={T.links.page} aria-current="page"><Glyph name="links" /></button>
          <button type="button" className="icon memory-entry notes-entry settings-entry" aria-label="Settings" title="Settings"><Glyph name="settings" /></button>
        </div>
      </nav>
    )}
    <Sample />
  </div>,
);
