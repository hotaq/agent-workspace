// S34: how the Links page looks, design A "the map" (docs/design/S34-links-v2/spec.md, part 1). Markup only: everything
// comes in as props and every change goes out through a callback. A button shows only when its callback is given, so
// nothing here does nothing. The few states kept here are about looking: the open tab, the opened pair, what is lit.
import "./links.css";
import { type CSSProperties, type FocusEvent, type ReactNode, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { L } from "../../copy/links.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import type { BotColour } from "../bots/BotAvatar.tsx";
import type { NoteActions, NotePanel } from "./LinksNote.tsx";
import { Line, Mark, Pair, type Step } from "./LinksPair.tsx";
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
/** Who reads the card's one memory and not the note beside it. Both empty: it could not be checked */
export interface Loses { bots: string[]; limited: boolean }
/** What a card's buttons may do, by ref: Rust's answer (`links/mod.rs` `Offers`). The page adds none */
export interface Offers {
  keep?: string[]; delete?: string[]; edit?: boolean; add?: boolean; open?: string | null;
  note?: "reads" | "keeps" | "newer" | "tagged" | null;
  /** the keeps and deletes that ask first, and why when a note is beside */
  confirm?: string[]; loses?: Loses | null;
}
/** `refs`: its two items, a stale one's old memory first; an idea has the 2 to 5 its `draft` came from. `tagged`: an
 * unchanged draft is saved "from file or web" */
export interface ItemLink extends Offers { id: string; kind: LinkKind; refs: string[]; why?: string; draft?: string | null; tagged?: boolean }
export type LinkAct =
  | { do: "keep"; item: string; confirmed?: boolean }
  /** `loses`: what the owner was shown when they said yes */
  | { do: "delete"; item: string; confirmed?: boolean; loses?: Loses }
  | { do: "add" }
  /** `bot`: who reads it; null: All chats */
  | { do: "save"; bot: string | null; text: string };
/** The last change, while it can be undone */
export interface UndoLine { did: "deleted" | "added" | "edited" | "merged"; note?: boolean; stale: boolean; text: string; pinLeft: boolean }
/** Why the last press on a card wrote nothing. `gone`: what it was built on changed, so no button changes anything any
 * more. `ask`: that delete needs a new yes */
export interface Refused { card: string; text: string; gone?: boolean; ask?: Extract<LinkAct, { do: "keep" | "delete" }> }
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
  onOpenMemory?: (id: string) => void;
  /** one press on a card's button: it writes, or says why not */
  onChange?: (link: ItemLink, act: LinkAct) => void;
  onUndoChange?: () => void;
  /** a change of two notes, on the opened card: what can be asked, and what was answered */
  notes?: NoteActions;
  note?: NotePanel;
  /** files of notes still set aside */
  waiting?: number;
  /** the run on screen: a new one starts the map again */
  run?: number;
  /** every bot that can be given a memory */
  readers?: LinkBot[];
  refused?: Refused;
  /** the panel of a refused press was closed */
  onSeen?: () => void;
  undo?: UndoLine | null;
  /** why the last Undo wrote nothing. `again`: it can be pressed again */
  undoError?: { text: string; again: boolean };
  /** counts the changes and undos written */
  done?: number;
  /** a card was acted on since the last run */
  acted?: boolean;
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

const words = (item: LinkItem) => item.title ?? item.text.slice(0, HEAD);
/** the start of an item's words, for a label that has to say which one. Counted in whole characters: a Thai vowel or
 * tone mark stays with its letter, and a vowel written before its letter (เ แ โ ใ ไ) is never left at the end */
const start = (item: LinkItem) => {
  const all = [...new Intl.Segmenter("th", { granularity: "grapheme" }).segment(words(item))].map((s) => s.segment);
  return `“${all.length > 28 ? `${all.slice(0, 28).join("").replace(/[เ-ไ]+$/, "").trimEnd()}…` : all.join("")}”`;
};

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
  paths: Thread[];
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
function LinkMap({ id, items, every, shown, out, off, bots, running, open, held, onOpen, children }: {
  id: string; items: Record<string, LinkItem>; every: ItemLink[]; shown: ItemLink[];
  /** dismissed ideas and what a change took away: they leave an empty place */
  out: (ref: string) => boolean;
  /** a suggestion dismissed or acted on: an item with no other is not a button */
  off: (link: string) => boolean;
  bots: string[]; running: boolean;
  /** the card whose panel is open */
  open: string | null;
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
  // with a panel open only its own pair stays lit
  const lit = new Set(open ? [open] : [hover, focus, held && `r:${held}`].map(linksOf).find((ids) => ids.length) ?? []);
  const litRefs = new Set(shown.filter((l) => lit.has(l.id)).flatMap(ends));

  // a window that changed size moved what was under the pointer: nothing stays lit until the pointer moves again
  useEffect(() => {
    const rest = () => setHover(null);
    window.addEventListener("resize", rest);
    return () => window.removeEventListener("resize", rest);
  }, []);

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
  // a word the panel or its soft edge would cut in two is not painted at all; no list: the panel changes its height
  useLayoutEffect(() => {
    const slip = phone() ? null : box.current!.querySelector(".lk-slip")?.getBoundingClientRect();
    for (const el of box.current!.querySelectorAll<HTMLElement>(".lk-back :is(.lk-w, .lk-col h3 > span, .lk-dust small, .lk-chip)")) {
      const r = slip && el.getBoundingClientRect();
      el.toggleAttribute("data-cut", !!r && r.right > slip.left - 28 && r.left < slip.right + 28 && r.bottom > slip.top - 28 && r.top < slip.bottom + 28);
    }
  });

  const name = (l: ItemLink) => L.named(L.types[l.kind], l.kind === "idea" ? [(l.draft ?? "").slice(0, HEAD)] : l.refs.flatMap((r) => (items[r] ? words(items[r]) : [])));
  /** the words of a label at one end: its type, then where the other end is, or which item it is when both ends are
   * under the same heading. A "·" stays with the words beside it */
  const tip = (l: ItemLink, ref: string) => {
    const end = (where: string, said?: string) => <><b>{L.types[l.kind]}</b> <span>{where.replaceAll(" · ", "\u00a0·\u00a0")}{said && <> <span className="lk-said">{said}</span></>}</span></>;
    if (l.kind === "idea") return end(ref === l.id ? L.end.from(l.refs.length) : L.end.inDraft);
    const other = l.refs.find((r) => r !== ref)!, place = home.get(other) ?? "";
    const way = l.kind !== "stale" ? "with" : ref === l.refs[0] ? "newer" : "older";
    return place === home.get(ref) && items[other] ? end(L.end.same[way], start(items[other])) : end(L.end[way](place));
  };

  const item = ({ g, ref }: Cell, i: number) => {
    const draft = drafts.get(ref), it = items[ref];
    const label = it && [it.kind === "note" ? L.note : L.memory, it.pinned && L.pinned, it.outside && L.outside].filter(Boolean).join(", ");
    const mine = linked.has(ref) ? every.filter((l) => ends(l).includes(ref)) : [];
    const open = mine.filter((l) => !off(l.id));
    const text = <span className="lk-w">{draft !== undefined ? draft : words(it)}</span>;
    // keeps the room for the label, which is drawn above it with the others: dismissing moves nothing
    const slots = mine.filter((l) => isCard(l) && far.has(l.id)).map((l) => <span key={l.id} className="lk-slot" data-e={l.id} aria-hidden="true">{tip(l, ref)}</span>);
    return (
      <li key={ref} className="lk-it" data-ref={ref} data-g={g} data-off={(i % 2 === 1 && k === 3) || undefined}
        data-lone={!on.has(ref) || undefined} data-out={out(ref) || undefined} data-on={litRefs.has(ref) || undefined}>
        {draft !== undefined ? <Mark is="draft" label={L.ideas} /> : <Mark is={it.kind} outside={it.outside} label={label} />}
        {open.length ? (
          <button type="button" className="lk-tx" aria-pressed={held === ref} aria-description={[...new Set(open.map((l) => L.types[l.kind]))].join(", ")}>
            {text}
            {slots}
          </button>
        ) : <span className="lk-tx">{text}{slots}</span>}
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
    <div ref={box} id={id} className="lk-map" role="tabpanel" aria-label={L.mapName} data-k={k} data-open={!!open || undefined}
      data-big={list.length > WORDS || undefined} data-running={running || undefined} style={{ "--k": Math.max(1, cols.length) } as CSSProperties}>
      <div className="lk-back" inert={!!open || undefined} data-lit={lit.size > 0 || undefined}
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
  const { engine = "Codex", counts, running = false, last, error, items = NO_ITEMS, links = NO_LINKS, filter = NO_FILTER, onFilter, onDismiss, onUndo, onChange, onUndoChange, refused, undo: change, undoError } = p;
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
  /** what the panel shows in place of the card */
  const [ownStep, setStep] = useState<Step>(null);
  const escape = useRef<(() => void) | null>(null);

  // what a change took off the map keeps its place, unseen, until the page is opened again or there is a new run
  const kept = useRef<{ run?: number; items: Record<string, LinkItem>; every: ItemLink[] }>({ items: {}, every: [] });
  const map = useMemo(() => {
    const old = running || kept.current.run !== p.run ? { items: NO_ITEMS, every: NO_LINKS } : kept.current;
    const now = new Map(every.map((l) => [l.id, l]));
    const all = [...old.every.map((l) => now.get(l.id) ?? l), ...every.filter((l) => !old.every.some((o) => o.id === l.id))];
    kept.current = { run: p.run, items: { ...old.items, ...items }, every: all };
    return { ...kept.current, live: now };
  }, [items, p.every ?? p.links, running, p.run]); // eslint-disable-line react-hooks/exhaustive-deps

  const cards = links.filter(isCard);
  const card = running ? undefined : cards.find((c) => c.id === open && (type === "all" || c.kind === type));
  // a change of notes is held by the screen, which asked for it
  const panel = card && p.note?.card === card.id ? p.note : undefined;
  const step: Step = panel ? "note" : ownStep;
  // a pair that went (dismissed, filtered, changed, a new run) does not open again by itself
  useEffect(() => { if (open !== null && !card) setOpen(null); if (!card && ownStep) setStep(null); if (!card && p.note) p.notes?.close(); }, [open, card, ownStep, p.note]); // eslint-disable-line react-hooks/exhaustive-deps
  // out of a change of notes: back to the card, on the button that led away from it
  const asked = useRef(panel);
  useLayoutEffect(() => {
    const before = asked.current;
    asked.current = panel;
    if (!before || panel || !card) return;
    const from = !before.start && before.ask?.do === "keep" ? `keep:${before.ask.keep}` : "edit";
    focus(inView(`.lk-slip [data-go="${from}"]`) ?? inView(".lk-slip"));
  });
  // on a phone the card covers the page: Tab does not reach what is dimmed behind it, also not the page's own header
  const covers = !!card && phone();
  useEffect(() => {
    const head = covers && root.current?.closest(".links")?.querySelector<HTMLElement>(":scope > header");
    if (!head) return;
    head.inert = true;
    return () => { head.inert = false; };
  }, [covers]);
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

  const inView = (sel: string) => root.current!.querySelector<HTMLElement>(sel);
  const focus = (el: HTMLElement | null | undefined) => { if (el) focusWithDeferredRing(el); };
  const chip = (link: string) => [...root.current!.querySelectorAll<HTMLElement>(".lk-chip:not([tabindex])")].find((c) => c.dataset.chip === link);
  const tab = () => inView("[role=tab][aria-selected=true]");
  // also with the focus on nothing (a press beside the panel), where the page's own Escape would hear it
  const latest = useRef(() => {});
  const opened = !!card;
  useEffect(() => {
    if (!opened) return;
    const key = (e: KeyboardEvent) => { if (e.key === "Escape" && !e.isComposing && e.target === document.body) { e.stopPropagation(); latest.current(); } };
    document.addEventListener("keydown", key, true);
    return () => document.removeEventListener("keydown", key, true);
  }, [opened]);
  // a press wrote nothing: a delete that needs a new yes asks, a card that no longer holds keeps the focus
  useEffect(() => {
    if (!refused || refused.card !== card?.id) return;
    if (refused.ask) setStep(card.confirm?.includes(refused.ask.item) ? { ask: refused.ask } : null);
    else if (refused.gone && (!document.activeElement || document.activeElement === document.body)) focus(inView(".lk-slip"));
    // the reason stands at the top of the card, the button pressed may be far under it. The title goes last: when the
    // reason is taller than the card, its start is shown, not its end
    inView(".lk-slip .lk-warn")?.scrollIntoView?.({ block: "nearest" });
    inView(".lk-slip .lk-ttl")?.scrollIntoView?.({ block: "nearest" });
  }, [refused]); // eslint-disable-line react-hooks/exhaustive-deps

  /** what was pressed last, and the suggestions there were when Undo was */
  const pressed = useRef<{ undo?: Set<string> }>({});
  const press = onChange && ((link: ItemLink, act: LinkAct) => { pressed.current = {}; onChange(link, act); });
  const undoChange = onUndoChange && (() => { pressed.current = { undo: new Set(every.map((l) => l.id)) }; setLine(null); onUndoChange(); });
  const noteActs = onChange && p.notes && { ...p.notes, apply: (link: ItemLink, ticket: number) => { pressed.current = {}; p.notes!.apply(link, ticket); } };
  const done = useRef(p.done);
  // the bar is inert while a confirm page is open: the focus moves in the render after the page has closed
  const land = useRef(false);
  useLayoutEffect(() => {
    if (done.current === p.done) return;
    done.current = p.done;
    const before = pressed.current.undo;
    if (before) {
      const back = every.find((l) => !before.has(l.id));
      setSaid(L.undone);
      focus((back && chip(back.id)) ?? inView(".lk-done button") ?? tab());
    } else {
      setOpen(null); setStep(null); setLine(null); setSaid(change ? L.did(change) : "");
      land.current = true;
    }
  }, [p.done]); // eslint-disable-line react-hooks/exhaustive-deps
  useLayoutEffect(() => {
    if (!land.current || open !== null || step) return;
    land.current = false;
    focus(inView(".lk-done button") ?? tab());
  });
  // The control with the focus can go with a render: an answer or a read takes it away, or shuts it. The focus then
  // goes to what is nearest, never to the page. A focus the owner moved away is left alone.
  const focused = useRef<HTMLElement | null>(null);
  const lost = (el: HTMLElement) => !el.isConnected || el.matches(":disabled");
  const keeps = {
    onFocus: (e: FocusEvent) => { focused.current = e.target as HTMLElement; },
    onBlur: (e: FocusEvent) => {
      const el = e.target as HTMLElement;
      // asked a moment later: a blur can also be the control going away. A window left keeps its focus
      queueMicrotask(() => { if (focused.current === el && document.activeElement !== el && !lost(el)) focused.current = null; });
    },
  };
  useEffect(() => {
    // a moment later too: what the same press focuses by itself comes first
    queueMicrotask(() => {
      const el = focused.current, now = document.activeElement;
      if (!root.current || !el || !lost(el) || (now && now !== document.body && now !== el)) return;
      focused.current = null;
      focus(inView(".lk-slip") ?? inView(".lk-done button") ?? inView(".lk-done") ?? tab()
        ?? (find.current && !find.current.disabled ? find.current : inView("h2")));
    });
  });

  const title = <h2 tabIndex={-1}>{L.page}</h2>;
  // the counts could not be read: say so, with a way to try once more
  if (!counts) {
    return (
      <div className="lk" ref={root} {...keeps}>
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
    // also while an answer is on its way: it is not wanted any more
    p.notes?.close();
    travel(root.current!, ends(card), () => {
      flushSync(() => { setOpen(null); setStep(null); if (refused) p.onSeen?.(); });
      focus(chip(card.id));
    });
  };
  /** back to the card, on the button that led away from it */
  const toStep = (next: Step) => {
    const from = step === "edit" ? "edit" : step && step !== "note" && `${step.ask.do}:${step.ask.item}`;
    flushSync(() => setStep(next));
    if (!next && from) focus(inView(`.lk-slip [data-go="${from}"]`) ?? inView(".lk-slip"));
    inView(".lk-slip")?.scrollIntoView?.({ block: "nearest" });
  };
  // Escape closes what is on top, not yet the page
  const esc = () => (step && !(typeof step === "object" && refused?.gone) ? escape.current?.() : close());
  latest.current = esc;
  const dismiss = onDismiss && ((link: string) => {
    flushSync(() => { setOpen(null); setStep(null); setLine(link); setSaid(""); onDismiss(link); });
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
    else if (p.acted) say(L.allDone, L.allDoneHow);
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
    <div className="lk" ref={root} {...keeps} onKeyDown={(e) => {
      if (e.key !== "Escape" || !card || e.nativeEvent.isComposing) return;
      e.stopPropagation();
      esc();
    }} onClick={(e) => {
      const at = e.target as Element;
      // a question or a field is not left by a press beside it
      if (card && !step && at.isConnected && !at.closest(".lk-slip, .lk-chip, .lk-hit, button, select, label")) close();
      // a press on a linked item lights its links and keeps them lit; a second one, or one anywhere else, puts them out
      const item = at.closest<HTMLElement>(".lk-it");
      const ref = item?.querySelector("button") ? item.dataset.ref! : null;
      setHeld((old) => (old === ref ? null : ref));
    }}>
      <div className="lk-head" inert={(!!card && (phone() || !!step)) || undefined}>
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
        {!!p.waiting && <p className="lk-warn">{L.notes.waiting(p.waiting)}</p>}
        {message}
      </div>
      <p className="sr" role="status">{running ? L.reading(engine, counts.reads) : said || (last && !error ? (count ? L.found(count) : heading) : "")}</p>
      <LinkMap id={`${id}map`} items={map.items} every={running ? NO_LINKS : map.every} shown={shown}
        out={(ref) => dismissed.has(ref) || (!items[ref] && !map.live.has(ref))} off={(link) => dismissed.has(link) || !map.live.has(link)}
        bots={(p.bots ?? []).map((b) => b.id)} running={running} open={card?.id ?? null} held={held} onOpen={show}>
        {card && (
          <Pair key={card.id} link={card} items={card.refs.flatMap((r) => items[r] ?? [])} engine={engine} step={step} onStep={toStep} escape={escape} onBack={close}
            onDismiss={dismiss && (() => dismiss(card.id))} onOpenNote={p.onOpenNote} onOpenMemory={p.onOpenMemory} onChange={press} readers={p.readers}
            refused={refused?.card === card.id ? refused : undefined} notes={noteActs || undefined} note={panel} />
        )}
      </LinkMap>
      {notes.length > 0 && <div className="lk-notes" inert={!!card || undefined}>{notes.map((n) => <p key={String(n)}>{n}</p>)}</div>}
      {/* one line that stays in view: what was dismissed last, else the last change that can be undone */}
      {running ? null : line && dismissed.has(line) ? (
        <div className="lk-done" role="status">
          <span>{every.find((l) => l.id === line)?.kind === "idea" ? L.dismissedIdea : L.dismissedBoth}</span>
          {undo && button(L.undo, () => undo(line))}
        </div>
      ) : (change || undoError) && (
        <div className="lk-done" role="status" tabIndex={-1} inert={!!step || covers || undefined}>
          <div>
            {undoError && <p role="alert">{undoError.text}</p>}
            {change && !undoError?.again && <p className="lk-did">{undoError ? L.before(L.did(change)) : L.did(change)}</p>}
          </div>
          {change && undoChange && button(L.undo, undoChange)}
        </div>
      )}
    </div>
  );
}
