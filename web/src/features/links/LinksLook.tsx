// S34 PR 3: how the Links page looks (docs/stories/S34-links.md). Markup only: everything comes in as props and every
// change goes out through a callback. A button shows only when its callback is given, so nothing here does nothing.
// The few states kept here are about looking: the picked card, the open tab, "Show more".
import "./links.css";
import { type ReactNode, useEffect, useId, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { L } from "../../copy/links.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import { BotAvatar, type BotColour } from "../bots/BotAvatar.tsx";
import { type At, GROUP_CLEAR, GROUP_COLS, GROUP_ROW, route } from "./layout.ts";

export type Engine = "Codex" | "Claude";
export interface LinkBot { id: string; name: string; role: string; colour: BotColour }
/** Who reads an item: every chat, one bot, or the notes folder it is in */
export type Where = "all" | { bot: LinkBot } | { folder: string };
/** One thing the run read, under the run's short ref ("i1"): the names of `links/mod.rs` */
export interface LinkItem {
  ref: string; kind: "memory" | "note"; text: string; where: Where;
  /** a note's title; a memory has none, its text names it */
  title?: string; pinned?: boolean;
  /** its text came from a file or the web */
  outside?: boolean;
  /** a note longer than one run reads: how much was read, and its length */
  read?: { chars: number; of: number };
}
export type LinkKind = "conflict" | "duplicate" | "stale" | "idea" | "related";
type CardKind = Exclude<LinkKind, "related">;
/** `refs`: its two items, a stale one's old memory first; an idea has the 2 to 5 its `draft` came from */
export interface ItemLink { id: string; kind: LinkKind; refs: string[]; why?: string; draft?: string | null }
/** Where things sit on the map, in % of its width and height. An idea's draft sits under its link's id. */
export type Spots = Record<string, readonly [number, number]>;
export interface LinkGroup { id: string; name: string; count: number; at: readonly [number, number] }
export interface LinkFilter { bot: string | null; scope: "both" | "memory" | "note" }

export interface LinksLookProps {
  engine?: Engine;
  /** what one run would send; without it (not read yet) the page is only its title */
  counts?: { memories: number; notes: number; reads: number };
  /** memories left out because their bots use the other engine */
  leftOut?: number;
  running?: boolean;
  /** `when` is ready to show: "today 9:42". `of`: it read only `read` of them */
  last?: { when: string; items?: number; read?: number; of?: number };
  error?: { when: string; reason: string; title?: string };
  items?: Record<string, LinkItem>;
  /** already filtered, surest first */
  links?: ItemLink[];
  /** suggestions dismissed since the last run */
  dismissed?: number;
  spots?: Spots;
  /** px the dots or groups need; the map scrolls when it is shorter */
  mapHeight?: number;
  /** items without a link, not on the map */
  unlinked?: number;
  /** a big set: the map shows these until one is open (`group`) */
  groups?: LinkGroup[];
  groupLinks?: [string, string][];
  group?: string | null;
  bots?: LinkBot[];
  filter?: LinkFilter;
  onFilter?: (filter: LinkFilter) => void;
  onGroup?: (id: string | null) => void;
  onFind?: () => void;
  onCancel?: () => void;
  onRetry?: () => void;
  onDismiss?: (id: string) => void;
  onOpenNote?: (id: string) => void;
}

const MIN_ITEMS = 4;
const TYPES: CardKind[] = ["conflict", "duplicate", "stale", "idea"];
const isCard = (l: ItemLink): l is ItemLink & { kind: CardKind } => l.kind !== "related";
const X = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 5l8 8M13 5l-8 8" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;
const Pin = <svg className="lk-pin" viewBox="0 0 18 18" aria-hidden="true"><path d="M6.5 2.5h5l-.7 4.3 2.7 2.7v1.5H4.5V9.5l2.7-2.7z" fill="currentColor" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" /><path d="M9 11v4.5" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" /></svg>;
/** A sample of the type's line on the map: types differ by pattern and word, not by colour alone */
const Line = ({ type }: { type: LinkKind }) => <svg className="lk-line" viewBox="0 0 20 8" aria-hidden="true"><line data-type={type} x1="1" y1="4" x2="19" y2="4" /></svg>;
/** A line through its corners: an svg polyline takes no %, so one `<g>` of straight pieces */
const Path = ({ at, type, lit }: { at: At[]; type: LinkKind; lit?: boolean }) => (
  <g>{at.slice(1).map((to, i) => <line key={i} data-type={type} data-lit={lit || undefined} x1={`${at[i][0]}%`} y1={`${at[i][1]}%`} x2={`${to[0]}%`} y2={`${to[1]}%`} />)}</g>
);
const Dot = ({ is }: { is: "memory" | "note" | "outside" | "draft" }) => <i className="lk-dot" data-is={is} aria-hidden="true" />;

function Tabs<K extends string>({ label, className, tabs, value, panel, onPick }: {
  label: string; className?: string; tabs: { key: K; label: string; count?: number; panel?: string }[]; value: K; panel?: string; onPick: (key: K) => void;
}) {
  return (
    <div className={`lk-tabs ${className ?? ""}`} role="tablist" aria-label={label} onKeyDown={(e) => {
      const at = tabs.findIndex((t) => t.key === value);
      const to = { ArrowLeft: (at || tabs.length) - 1, ArrowRight: (at + 1) % tabs.length, Home: 0, End: tabs.length - 1 }[e.key];
      if (to === undefined) return;
      e.preventDefault();
      e.currentTarget.querySelectorAll<HTMLElement>("[role=tab]")[to].focus();
      onPick(tabs[to].key);
    }}>
      {tabs.map((t) => (
        <button key={t.key} type="button" className="lk-tab" role="tab" aria-selected={t.key === value} aria-controls={t.panel ?? panel} tabIndex={t.key === value ? 0 : -1} onClick={() => onPick(t.key)}>
          {t.label}{t.count !== undefined && <span className="n">{t.count}</span>}
        </button>
      ))}
    </div>
  );
}

const Menu = ({ label, value, options, onPick }: { label: string; value: string; options: [string, string][]; onPick: (value: string) => void }) => (
  <label className="lk-menu">
    <i>{label}</i>
    <select value={value} onChange={(e) => onPick(e.target.value)}>{options.map(([v, text]) => <option key={v} value={v}>{text}</option>)}</select>
    <Chevron to="down" />
  </label>
);

function Item({ item, engine, onOpen }: { item: LinkItem; engine: Engine; onOpen?: () => void }) {
  const { where, read } = item;
  return (
    <div className="lk-item">
      <div className="lk-kind">
        <Dot is={item.kind} />{item.kind === "note" ? L.note : L.memory}<span aria-hidden="true">·</span>
        {where === "all" ? <span>{L.allChats}</span> : "folder" in where ? <span>{L.inNotes(where.folder)}</span>
          : <span className="lk-bot"><BotAvatar role={where.bot.role} colour={where.bot.colour} size={16} />{where.bot.name}</span>}
        {item.pinned && <span className="lk-bot">{Pin}{L.pinned}</span>}
        {item.outside && <span className="lk-tag">{L.outside}</span>}
      </div>
      {item.title && <p className="lk-title">{item.title}</p>}
      <p className={item.kind === "note" ? "lk-cut" : undefined}>{item.text}</p>
      {read && <p className="lk-len">{L.readFirst(engine, read.chars, read.of)}</p>}
      {onOpen && <div className="lk-acts"><button type="button" className="act quiet" aria-label={`${L.openNote}: ${item.title}`} onClick={onOpen}>{L.openNote}</button></div>}
    </div>
  );
}

const draftFrom = (from: LinkItem[]) => {
  const kind = from.every((i) => i.kind === "note") ? "note" : from.every((i) => i.kind === "memory") ? "memory" : "item";
  const folders = new Set(from.map((i) => (typeof i.where === "object" && "folder" in i.where ? i.where.folder : "")));
  return L.draftFrom(from.length, kind, folders.size === 1 ? [...folders][0] : undefined);
};

function Card({ link, items, engine, picked, onPick, onDismiss, onOpenNote }: {
  link: ItemLink & { kind: CardKind }; items: LinkItem[]; engine: Engine; picked: boolean; onPick?: () => void; onDismiss?: (x: HTMLElement) => void; onOpenNote?: (id: string) => void;
}) {
  const { kind } = link;
  const name = useId();
  return (
    <article className="lk-card" id={`link-${link.id}`} data-type={kind} data-picked={picked || undefined} data-pick={onPick ? "" : undefined} aria-labelledby={name} tabIndex={-1} onClick={onPick} onFocus={onPick}>
      <header>
        <h3 id={name} data-type={kind}><Line type={kind} />{L.types[kind]}</h3>
        <span>{kind === "idea" ? draftFrom(items) : L.by(engine)}</span>
        {onDismiss && <button type="button" className="icon lk-x" aria-label={L.dismiss[kind]} title={L.dismiss[kind]} onClick={(e) => { e.stopPropagation(); onDismiss(e.currentTarget); }}>{X}</button>}
      </header>
      <div className="lk-items" data-one={kind === "idea" || undefined}>
        {kind === "idea"
          ? <div className="lk-item"><div className="lk-kind"><Dot is="memory" />{L.newMemory}<span aria-hidden="true">·</span><span>{L.notSaved}</span></div><p>{link.draft}</p></div>
          : items.map((i) => <Item key={i.ref} item={i} engine={engine} onOpen={i.kind === "note" && onOpenNote ? () => onOpenNote(i.ref) : undefined} />)}
      </div>
      {(link.why || kind === "stale") && <p className="lk-why">{[link.why, kind === "stale" && L.mayBeOld].filter(Boolean).join(" ")}</p>}
    </article>
  );
}

/** The dots and lines. `lit`: the ids to show at full strength with their words; the rest go dim. `by`: what lit them. */
function LinkMap({ items, links, spots, height, running, lit, by, onNode }: { items: Record<string, LinkItem>; links: ItemLink[]; spots: Spots; height?: number; running: boolean; lit: Set<string>; by?: "card" | "node"; onNode: (id: string) => void }) {
  const box = useRef<HTMLDivElement>(null);
  const x = (id: string) => `${spots[id][0]}%`;
  const y = (id: string) => `${spots[id][1]}%`;
  // a map taller than its box scrolls to what was picked; only the map moves, never the page
  const first = [...lit][0];
  useEffect(() => {
    const map = box.current!, node = map.querySelector<HTMLElement>(".lk-node[data-lit]");
    if (node && (node.offsetTop < map.scrollTop || node.offsetTop + 60 > map.scrollTop + map.clientHeight)) map.scrollTop = node.offsetTop - 48;
  }, [first]);
  const lines = links.flatMap((l) => (l.kind === "idea" ? l.refs.map((i) => [i, l.id]) : [l.refs]).map(([a, b]) => ({ id: l.id, a, b, type: l.kind }))).filter(({ a, b }) => spots[a] && spots[b]);
  const drafts = new Map(links.filter((l) => l.kind === "idea").map((l) => [l.id, l.draft ?? ""]));
  const round = (a: string, b: string) => route(spots[a], spots[b], Object.keys(spots).filter((i) => i !== a && i !== b).map((i) => spots[i]), height ?? 360);
  return (
    <div ref={box} className="lk-map" role="group" aria-label={L.mapName} data-by={by} data-running={running || undefined}><div className="lk-plot" style={{ height }}>
      <svg aria-hidden="true">{lines.map((l) => <Path key={`${l.id} ${l.a}`} at={round(l.a, l.b)} type={l.type} lit={lit.has(l.a) && lit.has(l.b)} />)}</svg>
      {Object.keys(spots).map((id) => {
        const item = items[id];
        const words = item ? item.title ?? item.text : drafts.get(id);
        if (words === undefined) return null;
        return (
          <button key={id} type="button" className="lk-node" data-lit={lit.has(id) || undefined} aria-current={lit.has(id) || undefined} style={{ left: x(id), top: y(id) }} title={words}
            aria-label={`${item ? (item.kind === "note" ? L.note : L.memory) : L.legendDraft}: ${words}${item?.outside ? `, ${L.outside}` : ""}`} onClick={() => onNode(id)}>
            <Dot is={item ? item.kind : "draft"} />{item?.outside && <Dot is="outside" />}
            <span>{item ? words : `${L.draft}: ${words}`}</span>
          </button>
        );
      })}
    </div></div>
  );
}

function Groups({ groups, links, height, unlinked = 0, onGroup }: { groups: LinkGroup[]; links: [string, string][]; height?: number; unlinked?: number; onGroup?: (id: string) => void }) {
  const at = Object.fromEntries(groups.map((g) => [g.id, g.at]));
  const round = (a: string, b: string) => route(at[a], at[b], groups.filter((g) => g.id !== a && g.id !== b).map((g) => g.at), height ?? 360, GROUP_COLS, GROUP_ROW, GROUP_CLEAR);
  return (
    <div className="lk-map lk-groups" role="group" aria-label={L.groupsName}><div className="lk-plot" style={{ height }}>
      <svg aria-hidden="true">{links.map(([a, b]) => at[a] && at[b] && <Path key={`${a} ${b}`} at={round(a, b)} type="related" />)}</svg>
      {groups.map((g) => {
        const look = { className: "lk-group", style: { left: `${g.at[0]}%`, top: `${g.at[1]}%`, "--d": `${Math.round(Math.min(144, Math.max(80, 18.5 * Math.sqrt(g.count))))}px` } as React.CSSProperties };
        const words = <><b>{g.name}</b><small>{L.items(g.count)}</small></>;
        return onGroup ? <button key={g.id} type="button" {...look} data-group={g.id} aria-label={L.openGroup(g.name, g.count)} onClick={() => onGroup(g.id)}>{words}</button> : <div key={g.id} {...look}>{words}</div>;
      })}
    </div>{unlinked > 0 && <span className="lk-hidden">{L.hidden(unlinked)}</span>}</div>
  );
}

const Legend = ({ engine }: { engine: Engine }) => (
  <div className="lk-legend">
    <span><Dot is="memory" />{L.memory}</span><span><Dot is="note" />{L.note}</span><span><Dot is="outside" />{L.legendOutside}</span><span><Dot is="draft" />{L.legendDraft}</span>
    {(["related", "duplicate", "conflict", "stale"] as const).map((t) => <span key={t}><Line type={t} />{L.types[t]}</span>)}
    <span>{L.legendNote(engine)}</span>
  </div>
);

const Say = ({ title, children }: { title: string; children: ReactNode }) => <div className="lk-say"><h3>{title}</h3><p>{children}</p></div>;

export function LinksLook(p: LinksLookProps) {
  const { engine = "Codex", counts, running = false, last, error, items = {}, links = [], spots = {}, groups, group = null, filter = { bot: null, scope: "both" }, onFilter, onGroup, onDismiss } = p;
  const id = useId();
  const root = useRef<HTMLDivElement>(null);
  const find = useRef<HTMLButtonElement>(null);
  const [type, setType] = useState<CardKind | "all">("all");
  const [view, setView] = useState<"list" | "map">("list");
  const [opened, setOpened] = useState<CardKind[]>([]);
  const [pick, setPick] = useState<{ card: string } | { node: string } | null>(null);

  // opening a group, or going back, takes the button away that was pressed: the focus goes to the one that undoes it
  const wasGroup = useRef(group);
  useEffect(() => {
    const from = wasGroup.current;
    wasGroup.current = group;
    if (from === group) return;
    const to = [...root.current!.querySelectorAll<HTMLElement>(group === null ? "[data-group]" : ".lk-all")].find((b) => group !== null || b.dataset.group === from);
    if (to) return focusWithDeferredRing(to);
  }, [group]);

  const title = <><h2>{L.page}</h2><p className="lk-lead">{L.lead(engine)}</p></>;
  // the counts could not be read: say so, with a way to try once more
  if (!counts) {
    return (
      <div className="lk" ref={root}>
        {title}
        {error && (
          <div className="lk-err" role="alert">
            <p><b>{L.unread}</b> {error.reason}</p>
            {p.onRetry && <button type="button" className="act quiet" onClick={p.onRetry}>{L.tryAgain}</button>}
          </div>
        )}
      </div>
    );
  }

  const total = counts.memories + counts.notes;
  const few = total < MIN_ITEMS;
  const cards = links.filter(isCard);
  const byType = (t: CardKind) => cards.filter((c) => c.kind === t);
  const related = links.length - cards.length;
  const shownTypes = type === "all" ? TYPES : [type];
  /** a big set shows one card of each type until its "Show more" is pressed */
  const short = (t: CardKind) => groups !== undefined && type === "all" && !opened.includes(t);
  const shown = shownTypes.flatMap((t) => (short(t) ? byType(t).slice(0, 1) : byType(t)));
  const overview = groups !== undefined && group === null;
  const filtered = filter.bot !== null || filter.scope !== "both";
  const has = links.length > 0 || filtered || (p.dismissed ?? 0) > 0;
  const say = few ? "few" : running ? "running" : has ? "cards" : last ? "none" : error ? "failed" : "never";
  // no card is left: related links are still links, so the page does not say that none was found
  const none = related > 0 ? L.nothingToReview : L.none;
  const found = cards.length > 0 ? L.found(cards.length) : filtered ? L.noMatch : p.dismissed ? L.allDismissed : none;
  const columns = say === "running" || say === "cards";

  // the first card is lit until another card, or a dot without a card, is picked
  const node = pick && "node" in pick && spots[pick.node] ? pick.node : null;
  const card = node === null ? shown.find((c) => pick && "card" in pick && c.id === pick.card) ?? shown[0] : undefined;
  const lit = new Set(running && !node ? [] : node !== null ? [node, ...links.filter((l) => l.refs.includes(node)).flatMap((l) => l.refs)] : card ? [...card.refs, ...(card.kind === "idea" ? [card.id] : [])] : []);

  const back = (then?: () => void) => () => { find.current?.focus(); then?.(); };
  const goTo = (target: string) => {
    const el = document.getElementById(`link-${target}`);
    if (el) { focusWithDeferredRing(el, { preventScroll: false }); el.scrollIntoView?.({ block: "nearest" }); }
  };
  const onNode = (n: string) => {
    const to = running ? undefined : cards.find((c) => c.id === n || c.refs.includes(n));
    if (!to) return setPick({ node: n });
    flushSync(() => {
      setPick({ card: to.id });
      if (type !== "all" && type !== to.kind) setType("all");
      setOpened((all) => (all.includes(to.kind) ? all : [...all, to.kind]));
      setView("list");
    });
    goTo(to.id);
  };
  const dismiss = onDismiss && ((link: string, x: HTMLElement) => {
    const all = [...root.current!.querySelectorAll<HTMLElement>(".lk-x")];
    const at = all.indexOf(x);
    (all[at + 1] ?? all[at - 1] ?? root.current!.querySelector<HTMLElement>(".lk-list"))?.focus();
    onDismiss(link);
  });

  const lastLine = few ? L.have(counts.memories, counts.notes) : error ? L.lastFailed(error.when, last?.when.replace(/^today /, "")) : last && L.lastRun(last.when, say === "none" ? last : { read: last.read, of: last.of });
  return (
    <div className="lk" ref={root}>
      {title}
      <p className="sr" role="status">{running ? L.reading(engine, counts.reads) : last && !error ? found : ""}</p>
      {p.onFind && (
        <div className="lk-run">
          <button ref={find} type="button" className="act" disabled={few} aria-disabled={running || undefined} onClick={() => { if (!running) p.onFind!(); }}>
            {running ? <span className="lk-busy" aria-hidden="true"><i /><i /><i /></span> : <Glyph name="links" />}{running ? L.finding : L.find}
          </button>
          {running && p.onCancel && <button type="button" className="act quiet" onClick={back(p.onCancel)}>{L.cancel}</button>}
          <div className="lk-meta">
            <p>{running ? L.reading(engine, counts.reads) : few ? L.tooFew : L.cost(engine, counts.reads)}</p>
            {running ? <p>{L.wait}</p> : <>{lastLine && <p>{lastLine}</p>}{!few && (p.leftOut ?? 0) > 0 && <p>{L.leftOut(p.leftOut!, engine)}</p>}</>}
          </div>
        </div>
      )}
      {error && !running && !few && (
        <div className="lk-err" role="alert">
          <p><b>{error.title ?? L.failed(engine)}</b> {error.reason}<span>{last && has ? L.kept : L.unchanged}</span></p>
          {p.onRetry && <button type="button" className="act quiet" onClick={back(p.onRetry)}>{L.tryAgain}</button>}
        </div>
      )}
      {columns && (
        <div className="lk-filters">
          {onFilter && (
            <>
              <Menu label={L.bot} value={filter.bot ?? ""} options={[["", L.allBots], ...(p.bots ?? []).map((b): [string, string] => [b.id, b.name])]} onPick={(v) => onFilter({ ...filter, bot: v || null })} />
              <Menu label={L.scope} value={filter.scope} options={Object.entries(L.scopes)} onPick={(v) => onFilter({ ...filter, scope: v as LinkFilter["scope"] })} />
            </>
          )}
          {say === "cards" && (
            <>
              {onFilter && <span className="lk-sep" aria-hidden="true" />}
              <Tabs label={L.type} value={type} panel={`${id}list`} onPick={setType}
                tabs={(["all", ...TYPES] as const).map((t) => ({ key: t, label: L.tabs[t], count: t === "all" ? cards.length : byType(t).length }))} />
            </>
          )}
        </div>
      )}
      {columns ? (
        <>
          <Tabs className="lk-views" label={L.view} value={view} onPick={setView} tabs={(["list", "map"] as const).map((v) => ({ key: v, label: L.views[v], panel: id + v }))} />
          <div className="lk-two" data-view={view}>
            <div className="lk-list" id={`${id}list`} role="tabpanel" aria-label={L.views.list} tabIndex={-1}>
              {running ? <Say title={L.looking}>{L.lookingHow(engine)}</Say> : (
                <>
                  {error && last && shown.length > 0 && <p className="lk-sec">{L.fromLast(last.when)}</p>}
                  {!error && groups && shown.length > 0 && <p className="lk-sec">{L.order(engine)}</p>}
                  {shownTypes.map((t) => {
                    const all = byType(t);
                    const now = short(t) ? all.slice(0, 1) : all;
                    return [
                      ...now.map((c) => (
                        <Card key={c.id} link={c} items={c.refs.flatMap((i) => items[i] ?? [])} engine={engine} picked={!overview && c === card} onPick={overview ? undefined : () => setPick({ card: c.id })}
                          onDismiss={dismiss && ((x) => dismiss(c.id, x))} onOpenNote={p.onOpenNote} />
                      )),
                      all.length > now.length && (
                        <button key={t} type="button" className="lk-more" onClick={() => { flushSync(() => setOpened([...opened, t])); goTo(all[1].id); }}>{L.more[t](all.length - now.length)}</button>
                      ),
                    ];
                  })}
                  {shown.length === 0 && (filtered || type !== "all" ? <p className="lk-rel">{L.noMatch}</p> : p.dismissed ? <Say title={L.allDismissed}>{L.allDismissedHow}</Say> : <Say title={none}>{L.noneHow(last?.items ?? total)}</Say>)}
                  {related > 0 && type === "all" && <p className="lk-rel">{L.related(related)}</p>}
                </>
              )}
            </div>
            <div className="lk-side" id={`${id}map`} role="tabpanel" aria-label={L.views.map}>
              <div className="lk-side-head">
                <h3>{overview ? L.mapGrouped : group !== null ? L.mapOf(groups?.find((g) => g.id === group)?.name ?? "") : card && !running ? L.mapLit : L.map}</h3>
                {group !== null && onGroup && <button type="button" className="lk-more lk-all" onClick={() => onGroup(null)}>{L.allGroups}</button>}
              </div>
              {overview
                ? <Groups groups={groups} links={p.groupLinks ?? []} height={p.mapHeight} unlinked={p.unlinked} onGroup={onGroup} />
                : <LinkMap items={items} links={running ? [] : links} spots={spots} height={p.mapHeight} running={running} lit={lit} by={node !== null ? "node" : lit.size > 0 ? "card" : undefined} onNode={onNode} />}
              {overview ? <div className="lk-legend"><span>{L.groups(groups.reduce((n, g) => n + g.count, 0), groups.length, !!onGroup)}</span></div> : !running && <Legend engine={engine} />}
              {!overview && !running && (p.unlinked ?? 0) > 0 && <p className="lk-legend">{L.hidden(p.unlinked!)}</p>}
            </div>
          </div>
        </>
      ) : say === "few" ? <Say title={L.few}>{L.fewHow}</Say>
        : say === "none" ? !error && <Say title={L.none}>{L.noneHow(last?.items ?? total)}</Say>
        : say === "never" && <Say title={L.never}>{L.neverHow(engine)}</Say>}
    </div>
  );
}
