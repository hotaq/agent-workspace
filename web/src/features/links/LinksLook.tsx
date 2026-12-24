// S34: how the Links page looks, design A "the map" (docs/design/S34-links-v2/spec.md, part 1). Markup only: everything
// comes in as props and every change goes out through a callback. A button shows only when its callback is given, so
// nothing here does nothing. The few states kept here are about looking: the open tab, the opened pair, what is lit.
import "./links.css";
import { type CSSProperties, type ReactNode, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { L } from "../../copy/links.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import { BotAvatar, type BotColour } from "../bots/BotAvatar.tsx";
import { apart, APART, type Box, type Cell, type Col, columns, ends, type Group, groups, pairs, route, slipAt, type Thread, type Way, WIDE, WORDS } from "./layout.ts";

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
  /** reading again failed: what is on screen may be out of date */
  reread?: boolean;
  /** every item of the map, filtered or not: nothing moves when a filter changes */
  items?: Record<string, LinkItem>;
  /** the links to show: not dismissed, and inside the Bot and Scope filters; surest first */
  links?: ItemLink[];
  /** every link of the run, so that filtering and dismissing never move an item. Without it: `links` */
  every?: ItemLink[];
  /** ids of the suggestions dismissed since the last run */
  dismissed?: string[];
  /** suggestions left out because an item of theirs changed or was deleted since the run */
  gone?: number;
  bots?: LinkBot[];
  filter?: LinkFilter;
  onFilter?: (filter: LinkFilter) => void;
  onFind?: () => void;
  onCancel?: () => void;
  onRetry?: () => void;
  onReread?: () => void;
  onDismiss?: (id: string) => void;
  onUndo?: (id: string) => void;
  onOpenNote?: (id: string) => void;
}

const MIN_ITEMS = 4;
/** characters of an item's text kept on the map: three lines never show more */
const HEAD = 240;
/** half a label's width where the browser can't say it */
const HALF = 37;
const TYPES: CardKind[] = ["conflict", "duplicate", "stale", "idea"];
const NO_ITEMS: Record<string, LinkItem> = {};
const NO_LINKS: ItemLink[] = [];
const NO_FILTER: LinkFilter = { bot: null, scope: "both" };
const isCard = (l: ItemLink): l is ItemLink & { kind: CardKind } => l.kind !== "related";
const matches = (query: string) => window.matchMedia?.(query).matches ?? false;
/** the window in which the opened pair is a sheet at the bottom: the same query as in links.css */
const phone = () => matches("(max-width: 640px)");

const BackIcon = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M11 4l-5 5 5 5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;
const Pin = <svg className="lk-pin" viewBox="0 0 18 18" aria-hidden="true"><path d="M6.5 2.5h5l-.7 4.3 2.7 2.7v1.5H4.5V9.5l2.7-2.7z" fill="currentColor" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" /><path d="M9 11v4.5" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" /></svg>;
/** A sample of the type's line on the map: types differ by pattern and word, not by colour alone */
const Line = ({ type }: { type: LinkKind }) => <svg className="lk-line" viewBox="0 0 20 8" aria-hidden="true"><path data-type={type} d="M1 4H19" /></svg>;
type MarkKind = "memory" | "note" | "draft";
const Mark = ({ is, outside, label }: { is: MarkKind; outside?: boolean; label?: string }) => (
  <i className="lk-mk" data-is={is} data-outside={outside || undefined} role={label ? "img" : undefined} aria-label={label} title={label} aria-hidden={label ? undefined : true} />
);
const words = (item: LinkItem) => item.title ?? item.text.slice(0, HEAD);

function Tabs<K extends string>({ label, tabs, value, panel, onPick }: {
  label: string; tabs: { key: K; label: string; count: number; line?: LinkKind }[]; value: K; panel: string; onPick: (key: K) => void;
}) {
  return (
    <div className="lk-tabs" role="tablist" aria-label={label} onKeyDown={(e) => {
      const at = tabs.findIndex((t) => t.key === value);
      const to = { ArrowLeft: (at || tabs.length) - 1, ArrowRight: (at + 1) % tabs.length, Home: 0, End: tabs.length - 1 }[e.key];
      if (to === undefined) return;
      e.preventDefault();
      e.currentTarget.querySelectorAll<HTMLElement>("[role=tab]")[to].focus();
      onPick(tabs[to].key);
    }}>
      {tabs.map((t) => (
        <button key={t.key} type="button" className="lk-tab" role="tab" aria-selected={t.key === value} aria-controls={panel} tabIndex={t.key === value ? 0 : -1} onClick={() => onPick(t.key)}>
          {t.line && <Line type={t.line} />}{t.label}<span className="n">{t.count}</span>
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

/** One side of an opened pair: always the full text */
function Full({ item, engine, onOpen }: { item: LinkItem; engine: Engine; onOpen?: () => void }) {
  const { where, read } = item;
  return (
    <div className="lk-item" data-side={item.ref}>
      <div className="lk-kind">
        <Mark is={item.kind} outside={item.outside} />{item.kind === "note" ? L.note : L.memory}<span aria-hidden="true">·</span>
        {where === "all" ? <span>{L.allChats}</span> : "folder" in where ? <span>{L.inNotes(where.folder)}</span>
          : <span className="lk-bot"><BotAvatar role={where.bot.role} colour={where.bot.colour} size={16} />{where.bot.name}</span>}
        {item.pinned && <span className="lk-bot">{Pin}{L.pinned}</span>}
        {item.outside && <span className="lk-tag">{L.outside}</span>}
      </div>
      {item.title && <p className="lk-title">{item.title}</p>}
      <p className="lk-full">{item.text}</p>
      {read && <p className="lk-len">{L.readFirst(engine, read.chars, read.of)}</p>}
      {onOpen && <button type="button" className="act quiet" aria-label={`${L.openNote}: ${item.title}`} onClick={onOpen}>{L.openNote}</button>}
    </div>
  );
}

const draftFrom = (from: LinkItem[]) => {
  const kind = from.every((i) => i.kind === "note") ? "note" : from.every((i) => i.kind === "memory") ? "memory" : "item";
  const folders = new Set(from.map((i) => (typeof i.where === "object" && "folder" in i.where ? i.where.folder : "")));
  return L.draftFrom(from.length, kind, folders.size === 1 ? [...folders][0] : undefined);
};

/** The opened suggestion: both full texts with the line still between them */
function Pair({ link, items, engine, onBack, onDismiss, onOpenNote }: {
  link: ItemLink & { kind: CardKind }; items: LinkItem[]; engine: Engine; onBack: () => void; onDismiss?: () => void; onOpenNote?: (id: string) => void;
}) {
  const { kind } = link;
  const name = useId();
  const full = (i: LinkItem) => <Full key={i.ref} item={i} engine={engine} onOpen={i.kind === "note" && onOpenNote ? () => onOpenNote(i.ref) : undefined} />;
  return (
    <div className="lk-slip" role="group" aria-labelledby={name} tabIndex={-1} data-link={link.id}>
      <div className="lk-hd"><button type="button" className="act bare" onClick={onBack}>{BackIcon}{L.back}</button></div>
      <div className="lk-ttl"><h3 id={name} data-type={kind}><Line type={kind} />{L.types[kind]}</h3><span>{L.by(engine)}</span></div>
      {link.why && <p className="lk-why">{link.why}</p>}
      <div className="lk-pair">
        <div className="lk-half">
          {kind === "idea"
            ? <div className="lk-item" data-side={link.id}><div className="lk-kind"><Mark is="draft" />{L.newMemory}<span aria-hidden="true">·</span><span>{L.notSaved}</span></div><p className="lk-full">{link.draft}</p></div>
            : items.slice(0, 1).map(full)}
        </div>
        <svg className="lk-tie" viewBox="0 0 60 20" preserveAspectRatio="none" aria-hidden="true"><path data-type={kind} d="M0 10C20 -2 40 22 60 10" /></svg>
        <div className="lk-half">
          {kind === "idea" && <p className="lk-from">{draftFrom(items)}</p>}
          {(kind === "idea" ? items : items.slice(1)).map(full)}
        </div>
      </div>
      <div className="lk-foot">
        <span>{kind === "stale" ? L.mayBeOld : ""}</span>
        {onDismiss && <button type="button" className="act quiet" onClick={onDismiss}>{L.dismiss[kind]}</button>}
      </div>
    </div>
  );
}

/** A dot for each item without a link: one path for them all */
function Dust({ count, running }: { count: number; running: boolean }) {
  const height = Math.ceil(count / 17) * 10;
  return (
    <div className="lk-dust">
      <svg viewBox={`0 0 170 ${height}`} width="170" height={height} aria-hidden="true">
        <path d={Array.from({ length: count }, (_, i) => `M${(i % 17) * 10 + 3} ${Math.floor(i / 17) * 10 + 4}h0`).join("")} />
      </svg>
      <small>{running ? L.items(count) : L.dots(count)}</small>
    </div>
  );
}

/** what the browser made of the words: the lines, and where the labels at the ends of the others go. `c`: column */
interface Drawn {
  paths: (Thread & { hide?: boolean })[];
  tips: { id: string; at: string; c: number; x: number; y: number; w: number }[];
}

/** what a pointer or the focus is on: a label or a line ("l:" and its link), or an item ("r:" and its ref) */
const source = (el: EventTarget) => {
  const at = el as Element;
  const link = at.closest<HTMLElement>(".lk-chip, .lk-hit");
  if (link) return `l:${link.dataset.chip ?? link.dataset.link}`;
  const item = at.closest<HTMLElement>(".lk-it");
  return item ? `r:${item.dataset.ref}` : null;
};

/** The columns, the lines between them and their labels. The browser lays the words out; after that the lines are drawn
 * between the boxes it made. Every link of the run has its place, so filtering, dismissing, lighting and opening never
 * move an item, a line or a label. */
function LinkMap({ id, items, every, shown, out, bots, running, open, held, onOpen, children }: {
  id: string; items: Record<string, LinkItem>; every: ItemLink[]; shown: ItemLink[];
  /** dismissed ideas: their drafts leave an empty place */
  out: (ref: string) => boolean;
  bots: string[]; running: boolean; open: boolean;
  /** the item pressed last: its links stay lit */
  held: string | null;
  onOpen: (id: string) => void; children?: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [k, setK] = useState<1 | 3>(3);
  const [drawn, setDrawn] = useState<Drawn>({ paths: [], tips: [] });
  /** links whose line has no free place for a label at this width: they get one at both ends instead */
  const [tight, setTight] = useState<{ width: number; ids: string[] }>({ width: 0, ids: [] });
  const [hover, setHover] = useState<string | null>(null);
  const [focus, setFocus] = useState<string | null>(null);
  /** for a suggestion with two labels: the end that was used last */
  const [used, setUsed] = useState<Record<string, string>>({});
  // a draft dismissed before the page was opened takes no place
  const [before] = useState(() => new Set(every.filter((l) => out(l.id)).map((l) => l.id)));

  const list = Object.values(items);
  const drafts = new Map(every.filter((l) => l.kind === "idea" && !(before.has(l.id) && out(l.id))).map((l) => [l.id, l.draft ?? ""]));
  const linked = new Set(every.flatMap(ends));
  const dot = (ref: string) => !!items[ref] && (running || (list.length > WORDS && !linked.has(ref)));
  const dots = new Map<string, number>();
  // a group of dots only still takes its place: one stand-in cell
  const all = groups(list, bots, [...drafts.keys()]).map((g): Group => {
    const refs = g.refs.filter((ref) => !dot(ref));
    if (refs.length < g.refs.length) dots.set(g.id, g.refs.length - refs.length);
    return { ...g, refs: refs.length ? refs : [`dots:${g.id}`] };
  });
  const net: Way[] = every.map((l) => ({ id: l.id, pairs: pairs(l), chip: l.kind === "related" ? 0 : HALF }));
  const cols = columns(all, net, k);
  const far = new Set([...apart(cols, net), ...tight.ids]);
  const byId = new Map(all.map((g) => [g.id, g]));
  const home = new Map(all.flatMap((g) => g.refs.map((ref) => [ref, g.name])));
  const first = new Map<string, number>(), last = new Map<string, number>();
  cols.forEach((col, c) => col.forEach(({ g }) => { if (!first.has(g)) first.set(g, c); last.set(g, c); }));
  const on = new Set(shown.flatMap(ends));

  // the pointer first, then the focus, then the pressed item
  const linksOf = (key: string | null) => {
    if (!key) return [];
    const what = key.slice(2);
    return shown.filter((l) => (key[0] === "l" ? l.id === what : ends(l).includes(what))).map((l) => l.id);
  };
  const lit = new Set([hover, focus, held && `r:${held}`].map(linksOf).find((ids) => ids.length) ?? []);
  const litRefs = new Set(shown.filter((l) => lit.has(l.id)).flatMap(ends));

  // measure after layout and when the width changes, never while scrolling
  const what = JSON.stringify([k, running, tight.ids]);
  useLayoutEffect(() => {
    const map = box.current!;
    const draw = () => {
      const width = map.clientWidth;
      const fit = width > 0 && width < WIDE ? 1 : 3;
      if (fit !== k) return setK(fit);
      // at another width the labels may fit again; a scroll bar that comes or goes is not another width
      if (tight.ids.length && Math.abs(width - tight.width) > 24) return setTight({ width, ids: [] });
      const back = map.firstElementChild!;
      const o = back.getBoundingClientRect();
      const range = document.createRange();
      const boxes: Record<string, Box> = {};
      const columnsNow = [...back.querySelectorAll<HTMLElement>(".lk-col")];
      const measured = columnsNow.map((col, c): Col => {
        const its = [...col.querySelectorAll<HTMLElement>(".lk-it")].map((el) => {
          const mark = el.firstElementChild!.getBoundingClientRect(), text = el.querySelector(".lk-w")!;
          let right = text.getBoundingClientRect().right;
          // a line leaves right after the words of the first line, not after the widest one
          if (typeof range.getClientRects === "function") {
            range.selectNodeContents(text);
            right = Math.min(right, range.getClientRects()[0]?.right ?? right);
          }
          return (boxes[el.dataset.ref!] = { c, g: el.dataset.g!, y: mark.top + mark.height / 2 - o.top, l: mark.left - o.left - 6, r: right - o.left + 6 });
        });
        const blocks = [...col.querySelectorAll("h3, .lk-it, .lk-dust")].map((el): [number, number] => {
          const bottom = Math.max(...[el, ...el.querySelectorAll(".lk-slot")].map((x) => x.getBoundingClientRect().bottom));
          return [el.getBoundingClientRect().top - o.top, bottom - o.top];
        });
        const x = col.getBoundingClientRect().left - o.left;
        const none = x + (k === 1 ? 74 : 84);
        return its.length ? { x, l: Math.min(...its.map((i) => i.l)), r: Math.max(...its.map((i) => i.r)), blocks } : { x, l: none, r: none + 170, blocks };
      });
      const halves = new Map<LinkKind, number>();
      const half = (kind: LinkKind) => {
        if (!halves.has(kind)) {
          const probe = document.createElement("button");
          probe.className = "lk-chip";
          probe.textContent = L.types[kind];
          back.append(probe);
          halves.set(kind, probe.offsetWidth / 2 || HALF);
          probe.remove();
        }
        return halves.get(kind)!;
      };
      const ways = every.map((l): Way => ({ id: l.id, pairs: pairs(l), chip: l.kind === "related" ? 0 : half(l.kind) }));
      // drawn at rest: not the far ones, and in one column no related line. The others find their way alone, to show while lit
      const rest = (l: Way) => !far.has(l.id) && (l.chip > 0 || k > 1);
      const lines = (some: Way[]) => route(boxes, some, measured, o.width, o.height, phone() ? 46 : APART);
      const paths: Drawn["paths"] = [...lines(ways.filter(rest)), ...ways.filter((l) => !rest(l)).flatMap((l) => lines([l]).map((t) => ({ id: t.id, d: t.d, hide: true })))];
      const over = paths.filter((t) => t.chip?.over && !tight.ids.includes(t.id)).map((t) => t.id);
      if (over.length) return setTight({ width, ids: [...tight.ids, ...over] });
      const tips = columnsNow.flatMap((col, c) => [...col.querySelectorAll<HTMLElement>(".lk-slot")].map((slot) => {
        const b = slot.getBoundingClientRect();
        return { id: slot.dataset.e!, at: slot.closest<HTMLElement>(".lk-it")!.dataset.ref!, c, x: b.left - o.left, y: b.top - o.top + b.height / 2, w: b.width };
      }));
      const next: Drawn = { paths, tips };
      setDrawn((old) => (JSON.stringify(old) === JSON.stringify(next) ? old : next));
    };
    draw();
    void document.fonts?.ready.then(() => map.isConnected && draw());
    if (typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(() => draw());
    watch.observe(map);
    return () => watch.disconnect();
  }, [items, every, what]); // eslint-disable-line react-hooks/exhaustive-deps

  // an opened pair sits over its line, inside what is on screen; on a phone the style sheet puts it at the bottom
  useLayoutEffect(() => {
    const map = box.current!, slip = map.querySelector<HTMLElement>(".lk-slip");
    if (!slip || phone()) return;
    const m = map.getBoundingClientRect(), screen = (map.closest("main") ?? document.documentElement).getBoundingClientRect();
    const by = (sel: string, key: "link" | "chip") => [...map.querySelectorAll<SVGElement | HTMLElement>(sel)].find((p) => p.dataset[key] === slip.dataset.link);
    // over its line; over its label where no line is drawn
    const path = (by("path[data-type]:not([data-hide])", "link") ?? by(".lk-chip:not([tabindex])", "chip"))?.getBoundingClientRect();
    const spot = slipAt(
      path ? { x: path.x + path.width / 2 - m.x, y: path.y + path.height / 2 - m.y } : { x: 0, y: 0 },
      { width: slip.offsetWidth, height: slip.offsetHeight },
      { width: m.width, from: Math.max(0, screen.top - m.top + 8), to: screen.bottom - m.top - 24 },
    );
    slip.style.left = `${spot.left}px`;
    slip.style.top = `${spot.top}px`;
  }, [open, drawn]);

  const name = (l: ItemLink) => L.named(L.types[l.kind], l.kind === "idea" ? [(l.draft ?? "").slice(0, HEAD)] : l.refs.flatMap((r) => (items[r] ? words(items[r]) : [])));
  /** the words of a label at one end: its type, then where the other end is. A "·" stays with the words beside it */
  const tip = (l: ItemLink, ref: string) => {
    const other = home.get(l.refs.find((r) => r !== ref)!) ?? "";
    const where = l.kind === "idea" ? (ref === l.id ? L.end.from(l.refs.length) : L.end.inDraft)
      : l.kind !== "stale" ? L.end.with(other) : ref === l.refs[0] ? L.end.newer(other) : L.end.older(other);
    return <><b>{L.types[l.kind]}</b> <span>{where.replaceAll(" · ", "\u00a0·\u00a0")}</span></>;
  };

  const item = ({ g, ref }: Cell, i: number) => {
    const draft = drafts.get(ref), it = items[ref];
    const label = it && [it.kind === "note" ? L.note : L.memory, it.pinned && L.pinned, it.outside && L.outside].filter(Boolean).join(", ");
    const mine = linked.has(ref) ? every.filter((l) => ends(l).includes(ref)) : [];
    const text = <span className="lk-w">{draft !== undefined ? draft : words(it)}</span>;
    return (
      <li key={ref} className="lk-it" data-ref={ref} data-g={g} data-off={(i % 2 === 1 && k === 3) || undefined}
        data-lone={!on.has(ref) || undefined} data-out={out(ref) || undefined} data-on={litRefs.has(ref) || undefined}>
        {draft !== undefined ? <Mark is="draft" label={L.ideas} /> : <Mark is={it.kind} outside={it.outside} label={label} />}
        {mine.length ? (
          <button type="button" className="lk-tx" aria-pressed={held === ref} aria-description={[...new Set(mine.map((l) => L.types[l.kind]))].join(", ")}>
            {text}
            {/* keeps the room for the label, which is drawn above it with the others */}
            {mine.filter((l) => isCard(l) && far.has(l.id)).map((l) => <span key={l.id} className="lk-slot" data-e={l.id} aria-hidden="true">{tip(l, ref)}</span>)}
          </button>
        ) : <span className="lk-tx">{text}</span>}
      </li>
    );
  };

  // left to right, then top to bottom: the order of Tab. The lines are one render behind a change of links: a link that
  // just went has no label
  const cards = new Map(shown.filter(isCard).map((l) => [l.id, l]));
  const labels: { link: ItemLink & { kind: CardKind }; at?: string; c: number; x: number; y: number; w?: number }[] = [
    ...drawn.paths.flatMap((t) => (t.chip && cards.has(t.id) ? [{ link: cards.get(t.id)!, c: t.chip.g, x: t.chip.x, y: t.chip.y }] : [])),
    ...drawn.tips.flatMap(({ id: link, ...t }) => (cards.has(link) ? [{ link: cards.get(link)!, ...t }] : [])),
  ].sort((a, b) => a.c - b.c || a.y - b.y);
  // two labels of one suggestion are one stop for the keyboard and a screen reader: the end used last, else the first text's
  const stop = (link: ItemLink) => {
    const its = labels.filter((r) => r.link.id === link.id);
    const want = used[link.id] ?? ends(link)[0];
    return (its.find((r) => r.at === want) ?? its[0])?.at;
  };

  return (
    <div ref={box} id={id} className="lk-map" role="tabpanel" aria-label={L.mapName} data-k={k} data-open={open || undefined}
      data-big={list.length > WORDS || undefined} data-running={running || undefined} style={{ "--k": Math.max(1, cols.length) } as CSSProperties}>
      <div className="lk-back" inert={open || undefined} data-lit={lit.size > 0 || undefined}
        onPointerOver={(e) => setHover(e.pointerType === "mouse" ? source(e.target) : null)} onPointerLeave={() => setHover(null)}
        onFocus={(e) => {
          let keyboard = false;
          try { keyboard = e.target.matches(":focus-visible"); } catch { /* an engine without it lights on the pointer only */ }
          if (keyboard) setFocus(source(e.target));
        }}
        onBlur={() => setFocus(null)}>
        <svg className="lk-threads" aria-hidden="true">
          {drawn.paths.map((t) => {
            const link = shown.find((l) => l.id === t.id);
            return link && (
              <g key={t.id}>
                <path data-type={link.kind} data-link={t.id} data-hide={t.hide || undefined} data-on={lit.has(t.id) || undefined} d={t.d} />
                {t.chip && <path className="lk-hit" data-link={t.id} d={t.d} onClick={() => { setHover(null); onOpen(t.id); }} />}
              </g>
            );
          })}
        </svg>
        {labels.length > 0 && (
          <ul className="lk-chips" aria-label={L.suggestions}>
            {labels.map(({ link, at, x, y, w }) => {
              const second = at !== undefined && stop(link) !== at;
              return (
                <li key={`${link.id} ${at ?? ""}`} aria-hidden={second || undefined}>
                  <button type="button" className="lk-chip" data-type={link.kind} data-chip={link.id} data-at={at} data-on={lit.has(link.id) || undefined}
                    tabIndex={second ? -1 : undefined} style={{ left: x, top: y, maxWidth: w && w + 6 }} aria-label={name(link)}
                    onClick={() => { setHover(null); setFocus(null); if (at) setUsed((u) => ({ ...u, [link.id]: at })); onOpen(link.id); }}>
                    {at ? tip(link, at) : L.types[link.kind]}
                  </button>
                </li>
              );
            })}
          </ul>
        )}
        <div className="lk-cols">
          {cols.map((col, c) => {
            const parts: { g: string; cells: Cell[] }[] = [];
            for (const cell of col) {
              if (parts.at(-1)?.g !== cell.g) parts.push({ g: cell.g, cells: [] });
              parts.at(-1)!.cells.push(cell);
            }
            return (
              <div key={c} className="lk-col">
                {parts.map(({ g, cells }) => {
                  const shownCells = cells.filter(({ ref }) => !ref.startsWith("dots:"));
                  return (
                    <section key={g} data-out={cells.every(({ ref }) => out(ref)) || undefined}>
                      {/* a group that goes on in the next column says its name again, to the eye only */}
                      <h3 aria-hidden={c > first.get(g)! || undefined}><span>{byId.get(g)!.name}</span></h3>
                      {shownCells.length > 0 && <ul>{shownCells.map(item)}</ul>}
                      {last.get(g) === c && dots.has(g) && <Dust count={dots.get(g)!} running={running} />}
                    </section>
                  );
                })}
              </div>
            );
          })}
        </div>
      </div>
      {children}
    </div>
  );
}

const Say = ({ title, alert, children, action }: { title: string; alert?: boolean; children?: ReactNode; action?: ReactNode }) => (
  <div className="lk-msg" role={alert ? "alert" : undefined}><h3>{title}</h3>{children && <p>{children}</p>}{action}</div>
);

/** The two texts travel between the map and the panel. Only they get a name, so 200 items cost the same as 4 */
function travel(root: HTMLElement, refs: string[], change: () => void) {
  if (!document.startViewTransition || matches("(prefers-reduced-motion: reduce)")) return change();
  const all = (sel: string) => [...root.querySelectorAll<HTMLElement>(sel)];
  const name = () => refs.flatMap((ref, i) => {
    const el = all("[data-side]").find((e) => e.dataset.side === ref) ?? all(".lk-it").find((e) => e.dataset.ref === ref);
    if (el) el.style.viewTransitionName = `lk-${i}`;
    return el ? [el] : [];
  });
  const clear = (els: HTMLElement[]) => els.forEach((el) => { el.style.viewTransitionName = ""; });
  const from = name();
  let to: HTMLElement[] = [];
  const transition = document.startViewTransition(() => {
    clear(from);
    change();
    to = name();
  });
  void transition.finished.finally(() => clear(to));
}

export function LinksLook(p: LinksLookProps) {
  const { engine = "Codex", counts, running = false, last, error, items = NO_ITEMS, links = NO_LINKS, filter = NO_FILTER, onFilter, onDismiss, onUndo } = p;
  const every = p.every ?? links;
  const gone = p.gone ?? 0;
  const id = useId();
  const root = useRef<HTMLDivElement>(null);
  const find = useRef<HTMLButtonElement>(null);
  const cancel = useRef<HTMLButtonElement>(null);
  const [type, setType] = useState<CardKind | "all">("all");
  const [open, setOpen] = useState<string | null>(null);
  /** the suggestion dismissed last: its line with Undo */
  const [line, setLine] = useState<string | null>(null);
  /** what was just done, for the one status line */
  const [said, setSaid] = useState("");
  /** the item pressed last */
  const [held, setHeld] = useState<string | null>(null);

  const cards = links.filter(isCard);
  const card = running ? undefined : cards.find((c) => c.id === open && (type === "all" || c.kind === type));
  // a pair that went (dismissed, filtered, a new run) does not open again by itself
  useEffect(() => { if (open !== null && !card) setOpen(null); }, [open, card]);
  // the button that was pressed goes away when a run starts or ends: the focus must not be lost with it
  const was = useRef(running);
  useEffect(() => {
    if (was.current === running) return;
    was.current = running;
    if (document.activeElement && document.activeElement !== document.body) return;
    // after a failed run "Try again" stands where Find links was
    const next = running ? cancel.current : find.current ?? root.current?.querySelector<HTMLElement>(".lk-msg button");
    if (next) focusWithDeferredRing(next);
  }, [running]);

  const title = <h2>{L.page}</h2>;
  // the counts could not be read: say so, with a way to try once more
  if (!counts) {
    return (
      <div className="lk" ref={root}>
        {title}
        {error && <Say alert title={L.unread} action={p.onRetry && <button type="button" className="act quiet" onClick={p.onRetry}>{L.tryAgain}</button>}>{error.reason}</Say>}
      </div>
    );
  }

  const total = counts.memories + counts.notes;
  const few = total < MIN_ITEMS;
  const filtered = filter.bot !== null || filter.scope !== "both";
  const dismissed = new Set(p.dismissed);
  /** suggestions not dismissed, whatever the filters */
  const left = every.filter((l) => isCard(l) && !dismissed.has(l.id)).length;
  const shown = running ? NO_LINKS : links.filter((l) => (l.kind === "related" ? type === "all" && !filtered : type === "all" || l.kind === type));
  const count = shown.filter(isCard).length;
  const retry = !!error && !running && !few && !!p.onRetry;

  const inView = (sel: string) => root.current!.querySelector<HTMLElement>(sel);
  const focus = (el: HTMLElement | null | undefined) => { if (el) focusWithDeferredRing(el); };
  const chip = (link: string) => [...root.current!.querySelectorAll<HTMLElement>(".lk-chip:not([tabindex])")].find((c) => c.dataset.chip === link);
  const tab = () => inView("[role=tab][aria-selected=true]");
  const show = (link: string) => {
    const refs = ends(cards.find((c) => c.id === link)!);
    travel(root.current!, refs, () => {
      flushSync(() => { setOpen(link); setLine(null); });
      const slip = inView(".lk-slip")!;
      focusWithDeferredRing(slip, { preventScroll: true });
      slip.scrollIntoView?.({ block: "nearest" });
    });
  };
  const close = () => {
    if (!card) return;
    travel(root.current!, ends(card), () => {
      flushSync(() => setOpen(null));
      focus(chip(card.id));
    });
  };
  const dismiss = onDismiss && ((link: string) => {
    flushSync(() => { setOpen(null); setLine(link); setSaid(""); onDismiss(link); });
    focus(inView(".lk-done button") ?? tab());
  });
  const undo = onUndo && ((link: string) => {
    flushSync(() => { setLine(null); setSaid(L.undone); onUndo(link); });
    focus(chip(link) ?? tab());
  });
  const button = (label: string, onClick: () => void) => <button type="button" className="act quiet" onClick={onClick}>{label}</button>;

  // one message at a time above the map: the run and the read come first, then what is left to see
  let message: ReactNode = null, heading = "";
  const say = (head: string, how?: string, action?: ReactNode) => { heading = head; message = <Say title={head} action={action}>{how}</Say>; };
  if (running) message = null;
  else if (error) {
    message = (
      <Say alert title={error.title ?? L.failed(engine)} action={retry && button(L.tryAgain, () => { setLine(null); p.onRetry!(); })}>
        {error.reason}{error.title !== L.notStarted && ` ${last && left ? L.kept : L.unchanged}`}
      </Say>
    );
  } else if (p.reread) {
    message = <Say alert title={L.reread} action={p.onReread && button(L.tryAgain, () => { find.current?.focus(); p.onReread!(); })}>{L.rereadHow}</Say>;
  } else if (few && !left) say(L.few, L.fewHow);
  else if (!last) say(L.never, L.neverHow(engine));
  else if (!left) {
    if (gone > 0) say(L.changed, L.changedHow);
    else if (dismissed.size) say(L.allDismissed, L.allDismissedHow);
    else say(every.length ? L.nothingToReview : L.none, L.noneHow(last.items ?? total));
  } else if (!count) {
    say(L.noMatch, undefined, onFilter && button(L.clearFilters, () => {
      flushSync(() => { setType("all"); onFilter(NO_FILTER); });
      focus(tab());
    }));
  }

  const lastLine = few ? L.have(counts.memories, counts.notes) : error ? L.lastFailed(error.when, last?.when.replace(/^today /, "")) : last && L.lastRun(last.when, { items: last.items, read: last.read, of: last.of });
  const related = shown.filter((l) => l.kind === "related").length;
  const notes = running ? [] : [
    type === "all" && related > 0 && L.relatedNote(related),
    gone > 0 && left > 0 && L.dropped(gone),
  ].filter(Boolean);

  return (
    <div className="lk" ref={root} onKeyDown={(e) => {
      // Escape closes the pair, not yet the page
      if (e.key !== "Escape" || !card || e.nativeEvent.isComposing) return;
      e.stopPropagation();
      close();
    }} onClick={(e) => {
      const at = e.target as Element;
      if (card && !at.closest(".lk-slip, .lk-chip, .lk-hit, button, select, label")) close();
      // a press on a linked item lights its links and keeps them lit; a second one, or one anywhere else, puts them out
      const item = at.closest<HTMLElement>(".lk-it");
      const ref = item?.querySelector("button") ? item.dataset.ref! : null;
      setHeld((old) => (old === ref ? null : ref));
    }}>
      <div className="lk-head" inert={(!!card && phone()) || undefined}>
        <div className="lk-top">
          {title}
          {p.onFind && (
            <div className="lk-run">
              <div className="lk-meta">
                {running ? <><p>{L.finding} {L.reading(engine, counts.reads)}</p><p>{L.wait}</p></> : (
                  <>
                    <p>{few ? L.tooFew : L.cost(engine, counts.reads)}</p>
                    {lastLine && <p>{lastLine}</p>}
                    {!few && (p.leftOut ?? 0) > 0 && <p>{L.leftOut(p.leftOut!, engine)}</p>}
                  </>
                )}
              </div>
              {running
                ? p.onCancel && <button ref={cancel} type="button" className="act quiet" onClick={() => { setSaid(L.stopped); p.onCancel!(); }}>{L.cancel}</button>
                : !retry && (
                  <button ref={find} type="button" className="act quiet lk-find" disabled={few} onClick={() => { setSaid(""); setLine(null); p.onFind!(); }}>
                    <Glyph name="links" />{L.find}
                  </button>
                )}
            </div>
          )}
        </div>
        {!running && last && (
          <div className="lk-bar">
            <Tabs label={L.type} value={type} panel={`${id}map`} onPick={(t) => { setType(t); setOpen(null); setSaid(""); }}
              tabs={(["all", ...TYPES] as const).map((t) => ({ key: t, label: L.tabs[t], line: t === "all" ? undefined : t, count: t === "all" ? cards.length : cards.filter((c) => c.kind === t).length }))} />
            {onFilter && (
              <div className="lk-filters">
                <Menu label={L.bot} value={filter.bot ?? ""} options={[["", L.allBots], ...(p.bots ?? []).map((b): [string, string] => [b.id, b.name])]} onPick={(v) => { setOpen(null); setSaid(""); onFilter({ ...filter, bot: v || null }); }} />
                <Menu label={L.scope} value={filter.scope} options={Object.entries(L.scopes)} onPick={(v) => { setOpen(null); setSaid(""); onFilter({ ...filter, scope: v as LinkFilter["scope"] }); }} />
              </div>
            )}
          </div>
        )}
        {message}
      </div>
      <p className="sr" role="status">{running ? L.reading(engine, counts.reads) : said || (last && !error ? (count ? L.found(count) : heading) : "")}</p>
      <LinkMap id={`${id}map`} items={items} every={running ? NO_LINKS : every} shown={shown} out={(ref) => dismissed.has(ref)}
        bots={(p.bots ?? []).map((b) => b.id)} running={running} open={!!card} held={held} onOpen={show}>
        {card && (
          <Pair key={card.id} link={card} items={card.refs.flatMap((r) => items[r] ?? [])} engine={engine} onBack={close}
            onDismiss={dismiss && (() => dismiss(card.id))} onOpenNote={p.onOpenNote} />
        )}
      </LinkMap>
      {notes.length > 0 && <div className="lk-notes" inert={!!card || undefined}>{notes.map((n) => <p key={String(n)}>{n}</p>)}</div>}
      {line && dismissed.has(line) && !running && (
        <div className="lk-done" role="status">
          <span>{every.find((l) => l.id === line)?.kind === "idea" ? L.dismissedIdea : L.dismissedBoth}</span>
          {undo && button(L.undo, () => undo(line))}
        </div>
      )}
    </div>
  );
}
