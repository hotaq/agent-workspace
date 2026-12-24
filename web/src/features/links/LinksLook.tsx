// S34: how the Links page looks, design A "the map" (docs/stories/S34-links.md). Markup only: everything comes in as
// props and every change goes out through a callback. A button shows only when its callback is given, so nothing here
// does nothing. The few states kept here are about looking: the open tab and the opened pair.
import "./links.css";
import { type ReactNode, useEffect, useId, useLayoutEffect, useRef, useState } from "react";
import { flushSync } from "react-dom";
import { L } from "../../copy/links.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { Chevron, Glyph } from "../../ui/icons.tsx";
import { BotAvatar, type BotColour } from "../bots/BotAvatar.tsx";
import { type Anchor, columns, slipAt, type Thread, threads } from "./layout.ts";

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
  /** what is on the map */
  items?: Record<string, LinkItem>;
  /** already filtered, surest first */
  links?: ItemLink[];
  /** no suggestion is left because items changed or were deleted since the run */
  changed?: boolean;
  /** suggestions dismissed since the last run */
  dismissed?: number;
  bots?: LinkBot[];
  filter?: LinkFilter;
  onFilter?: (filter: LinkFilter) => void;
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
const Line = ({ type }: { type: LinkKind }) => <svg className="lk-line" viewBox="0 0 20 8" aria-hidden="true"><path data-type={type} d="M1 4H19" /></svg>;
type MarkKind = "memory" | "note" | "draft";
const Mark = ({ is, outside, label }: { is: MarkKind; outside?: boolean; label?: string }) => (
  <i className="lk-mk" data-is={is} data-outside={outside || undefined} role={label ? "img" : undefined} aria-label={label} title={label} aria-hidden={label ? undefined : true} />
);
const words = (item: LinkItem) => item.title ?? item.text;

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
    <div className="lk-item">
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

function Pair({ link, items, engine, onDismiss, onOpenNote }: {
  link: ItemLink & { kind: CardKind }; items: LinkItem[]; engine: Engine; onDismiss?: () => void; onOpenNote?: (id: string) => void;
}) {
  const { kind } = link;
  const name = useId();
  const full = (i: LinkItem) => <Full key={i.ref} item={i} engine={engine} onOpen={i.kind === "note" && onOpenNote ? () => onOpenNote(i.ref) : undefined} />;
  return (
    <div className="lk-slip" role="group" aria-labelledby={name} tabIndex={-1}>
      <div className="lk-hd">
        <h3 id={name} data-type={kind}><Line type={kind} />{L.types[kind]}</h3>
        <span>{kind === "idea" ? draftFrom(items) : L.by(engine)}</span>
        {onDismiss && <button type="button" className="icon lk-x" aria-label={L.dismiss[kind]} title={L.dismiss[kind]} onClick={onDismiss}>{X}</button>}
      </div>
      <div className="lk-pair">
        <div className="lk-half">{(kind === "idea" ? items : items.slice(0, 1)).map(full)}</div>
        <svg className="lk-tie" viewBox="0 0 60 20" preserveAspectRatio="none" aria-hidden="true"><path data-type={kind} d="M0 10C20 -2 40 22 60 10" /></svg>
        <div className="lk-half">
          {kind === "idea"
            ? <div className="lk-item"><div className="lk-kind"><Mark is="draft" />{L.newMemory}<span aria-hidden="true">·</span><span>{L.notSaved}</span></div><p className="lk-full">{link.draft}</p></div>
            : items.slice(1).map(full)}
        </div>
      </div>
      {(link.why || kind === "stale") && <p className="lk-why">{[link.why, kind === "stale" && L.mayBeOld].filter(Boolean).join(" ")}</p>}
    </div>
  );
}

/** The columns, the threads behind them and their labels. The browser lays the words out; after that the threads are
 * drawn between the boxes it made. */
function LinkMap({ id, items, links, bots, open, onOpen, onClose, children }: {
  id: string; items: Record<string, LinkItem>; links: ItemLink[]; bots: string[]; open: boolean;
  onOpen: (id: string) => void; onClose: () => void; children?: ReactNode;
}) {
  const box = useRef<HTMLDivElement>(null);
  const [drawn, setDrawn] = useState<Thread[]>([]);
  const cols = columns(Object.values(items), bots);
  const drafts = links.filter((l) => l.kind === "idea");
  const linked = new Set(links.flatMap((l) => (l.kind === "idea" ? [...l.refs, l.id] : l.refs)));

  useLayoutEffect(() => {
    const map = box.current!;
    const draw = () => {
      const o = map.getBoundingClientRect();
      const at: Record<string, Anchor> = {};
      for (const el of map.querySelectorAll<HTMLElement>("[data-ref]")) {
        const mark = el.firstElementChild!.getBoundingClientRect(), text = el.lastElementChild!.getBoundingClientRect();
        at[el.dataset.ref!] = { l: mark.left - o.left - 5, r: text.right - o.left + 7, y: mark.top + mark.height / 2 - o.top, col: Number(el.dataset.col) };
      }
      const next = threads(links, at, map.clientWidth, getComputedStyle(map).getPropertyValue("--narrow").trim() === "1");
      setDrawn((old) => (JSON.stringify(old) === JSON.stringify(next) ? old : next));
    };
    draw();
    void document.fonts?.ready.then(() => map.isConnected && draw());
    if (typeof ResizeObserver === "undefined") return;
    const watch = new ResizeObserver(draw);
    watch.observe(map);
    return () => watch.disconnect();
  }, [items, links]);

  // an opened pair sits on its thread; on a narrow page the style sheet puts it at the bottom
  useLayoutEffect(() => {
    const map = box.current!, slip = map.querySelector<HTMLElement>(".lk-slip");
    const chip = drawn.find((t) => t.id === slip?.dataset.link && t.chip)?.chip;
    if (!slip || !chip) return;
    const spot = slipAt(chip, { width: slip.offsetWidth, height: slip.offsetHeight }, { width: map.clientWidth, height: map.clientHeight });
    slip.style.left = `${spot.left}px`;
    slip.style.top = `${spot.top}px`;
  });

  const item = (ref: string, col: number, mark: ReactNode, text: string) => (
    <li key={ref} className="lk-it" data-ref={ref} data-col={col} data-lone={!linked.has(ref) || undefined} title={text}>{mark}<span>{text}</span></li>
  );
  const name = (l: ItemLink) => `${L.types[l.kind]}: ${l.refs.slice(0, 2).flatMap((r) => (items[r] ? words(items[r]) : [])).join(" · ")}`;

  return (
    <div ref={box} id={id} className="lk-map" role="tabpanel" aria-label={L.mapName} data-open={open || undefined} onClick={(e) => {
      if (open && !(e.target as Element).closest(".lk-slip, .lk-chip")) onClose();
    }}>
      <svg className="lk-threads" aria-hidden="true">{drawn.map((t) => <path key={t.key} data-type={t.kind} data-link={t.id} d={t.d} />)}</svg>
      <div className="lk-cols">
        {cols.map((groups, col) => (
          <div key={col} className="lk-col">
            {groups.map((g) => (
              <section key={g.id}>
                <h3>{g.name}</h3>
                <ul>{g.refs.map((ref) => {
                  const i = items[ref];
                  const label = [i.kind === "note" ? L.note : L.memory, i.pinned && L.pinned, i.outside && L.outside].filter(Boolean).join(", ");
                  return item(ref, col, <Mark is={i.kind} outside={i.outside} label={label} />, words(i));
                })}</ul>
              </section>
            ))}
            {col === 1 && drafts.length > 0 && (
              <section>
                <h3>{L.draft}</h3>
                <ul>{drafts.map((d) => item(d.id, col, <Mark is="draft" label={L.draft} />, d.draft ?? ""))}</ul>
              </section>
            )}
          </div>
        ))}
      </div>
      {!open && drawn.map((t) => {
        // the threads are one render behind a change of links: a link that just went has no label
        const link = links.find((l) => l.id === t.id);
        return link && t.chip && (
          <button key={t.id} type="button" className="lk-chip" data-type={t.kind} data-chip={t.id} style={{ left: t.chip[0], top: t.chip[1] }}
            aria-label={name(link)} onClick={() => onOpen(t.id)}>{L.types[t.kind]}</button>
        );
      })}
      {children}
    </div>
  );
}

const Say = ({ title, children }: { title: string; children: ReactNode }) => <div className="lk-say"><h3>{title}</h3><p>{children}</p></div>;

export function LinksLook(p: LinksLookProps) {
  const { engine = "Codex", counts, running = false, last, error, items = {}, links = [], filter = { bot: null, scope: "both" }, onFilter, onDismiss } = p;
  const id = useId();
  const root = useRef<HTMLDivElement>(null);
  const find = useRef<HTMLButtonElement>(null);
  const [type, setType] = useState<CardKind | "all">("all");
  const [open, setOpen] = useState<string | null>(null);

  const cards = links.filter(isCard);
  const card = running ? undefined : cards.find((c) => c.id === open && (type === "all" || c.kind === type));
  // a pair that went (dismissed, filtered, a new run) does not open again by itself
  useEffect(() => { if (open !== null && !card) setOpen(null); }, [open, card]);

  const title = <h2>{L.page}</h2>;
  const lead = <p className="lk-lead">{L.lead(engine)}</p>;
  // the counts could not be read: say so, with a way to try once more
  if (!counts) {
    return (
      <div className="lk" ref={root}>
        {title}{lead}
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
  const byType = (t: CardKind) => cards.filter((c) => c.kind === t);
  const filtered = filter.bot !== null || filter.scope !== "both";
  const has = links.length > 0 || filtered || (p.dismissed ?? 0) > 0;
  const say = few ? "few" : running ? "running" : has ? "cards" : last ? "none" : error ? "failed" : "never";
  // no card is left: related links are still links, so the page does not say that none was found
  const none = p.changed ? L.changed : links.length > cards.length ? L.nothingToReview : L.none;
  const noneHow = p.changed ? L.changedHow : L.noneHow(last?.items ?? total);
  const found = cards.length > 0 ? L.found(cards.length) : filtered ? L.noMatch : p.dismissed ? L.allDismissed : none;
  const map = say === "running" || say === "cards";
  const shown = running ? [] : links.filter((l) => l.kind === "related" || type === "all" || l.kind === type);

  const back = (then?: () => void) => () => { find.current?.focus(); then?.(); };
  const show = (link: string) => {
    flushSync(() => setOpen(link));
    const slip = root.current!.querySelector<HTMLElement>(".lk-slip")!;
    focusWithDeferredRing(slip, { preventScroll: true });
    slip.scrollIntoView?.({ block: "nearest" });
  };
  const close = () => {
    const was = open;
    flushSync(() => setOpen(null));
    const chip = [...root.current!.querySelectorAll<HTMLElement>(".lk-chip")].find((c) => c.dataset.chip === was);
    if (chip) focusWithDeferredRing(chip);
  };
  const dismiss = onDismiss && ((link: string) => {
    root.current!.querySelector<HTMLElement>("[role=tab][aria-selected=true]")?.focus();
    setOpen(null);
    onDismiss(link);
  });

  const lastLine = few ? L.have(counts.memories, counts.notes) : error ? L.lastFailed(error.when, last?.when.replace(/^today /, "")) : last && L.lastRun(last.when, say === "none" ? last : { read: last.read, of: last.of });
  return (
    <div className="lk" ref={root} onKeyDown={(e) => {
      // Escape closes the pair, not yet the page
      if (e.key !== "Escape" || !card || e.nativeEvent.isComposing) return;
      e.stopPropagation();
      close();
    }}>
      <div className="lk-top">
        {title}
        {p.onFind && (
          <div className="lk-run">
            <div className="lk-meta">
              <p>{running ? L.reading(engine, counts.reads) : few ? L.tooFew : L.cost(engine, counts.reads)}</p>
              {running ? <p>{L.wait}</p> : <>{lastLine && <p>{lastLine}</p>}{!few && (p.leftOut ?? 0) > 0 && <p>{L.leftOut(p.leftOut!, engine)}</p>}</>}
            </div>
            {running && p.onCancel && <button type="button" className="act quiet" onClick={back(p.onCancel)}>{L.cancel}</button>}
            <button ref={find} type="button" className="act quiet lk-find" disabled={few} aria-disabled={running || undefined} onClick={() => { if (!running) p.onFind!(); }}>
              {running ? <span className="lk-busy" aria-hidden="true"><i /><i /><i /></span> : <Glyph name="links" />}{running ? L.finding : L.find}
            </button>
          </div>
        )}
      </div>
      {!map && lead}
      <p className="sr" role="status">{running ? L.reading(engine, counts.reads) : last && !error ? found : ""}</p>
      {error && !running && !few && (
        <div className="lk-err" role="alert">
          <p><b>{error.title ?? L.failed(engine)}</b> {error.reason}<span>{last && has ? L.kept : L.unchanged}</span></p>
          {p.onRetry && <button type="button" className="act quiet" onClick={back(p.onRetry)}>{L.tryAgain}</button>}
        </div>
      )}
      {map && (
        <div className="lk-bar">
          {say === "cards" && (
            <Tabs label={L.type} value={type} panel={`${id}map`} onPick={(t) => { setType(t); setOpen(null); }}
              tabs={(["all", ...TYPES] as const).map((t) => ({ key: t, label: L.tabs[t], line: t === "all" ? undefined : t, count: t === "all" ? cards.length : byType(t).length }))} />
          )}
          {onFilter && (
            <div className="lk-filters">
              <Menu label={L.bot} value={filter.bot ?? ""} options={[["", L.allBots], ...(p.bots ?? []).map((b): [string, string] => [b.id, b.name])]} onPick={(v) => onFilter({ ...filter, bot: v || null })} />
              <Menu label={L.scope} value={filter.scope} options={Object.entries(L.scopes)} onPick={(v) => onFilter({ ...filter, scope: v as LinkFilter["scope"] })} />
            </div>
          )}
        </div>
      )}
      {say === "running" && <p className="lk-note">{L.lookingHow(engine)}</p>}
      {say === "cards" && error && last && <p className="lk-note">{L.fromLast(last.when)}</p>}
      {say === "cards" && !shown.some(isCard) && (filtered || type !== "all" ? <p className="lk-note">{L.noMatch}</p>
        : p.dismissed ? <Say title={L.allDismissed}>{L.allDismissedHow}</Say> : <Say title={none}>{noneHow}</Say>)}
      {map ? (
        <LinkMap id={`${id}map`} items={items} links={shown} bots={(p.bots ?? []).map((b) => b.id)} open={!!card} onOpen={show} onClose={close}>
          {card && (
            <Pair key={card.id} link={card} items={card.refs.flatMap((r) => items[r] ?? [])} engine={engine}
              onDismiss={dismiss && (() => dismiss(card.id))} onOpenNote={p.onOpenNote} />
          )}
        </LinkMap>
      ) : say === "few" ? <Say title={L.few}>{L.fewHow}</Say>
        : say === "none" ? !error && <Say title={none}>{noneHow}</Say>
        : say === "never" && <Say title={L.never}>{L.neverHow(engine)}</Say>}
    </div>
  );
}
