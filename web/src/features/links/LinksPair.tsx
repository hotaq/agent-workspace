// S34: the opened suggestion (docs/design/S34-links-v2/spec.md, sections 3 and 6 to 9). Markup only, like LinksLook:
// which buttons a card has is Rust's answer (`ItemLink`), and every change goes out through a callback.
import { type ReactNode, type RefObject, useEffect, useId, useRef, useState } from "react";
import { L } from "../../copy/links.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { BotAvatar } from "../bots/BotAvatar.tsx";
import type { Engine, ItemLink, LinkAct, LinkBot, LinkItem, LinkKind, Refused } from "./LinksLook.tsx";
import { type NoteActions, type NotePanel, NoteViews } from "./LinksNote.tsx";

const BackIcon = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M11 4l-5 5 5 5" fill="none" stroke="currentColor" strokeWidth="1.6" strokeLinecap="round" /></svg>;
const Pin = <svg className="lk-pin" viewBox="0 0 18 18" aria-hidden="true"><path d="M6.5 2.5h5l-.7 4.3 2.7 2.7v1.5H4.5V9.5l2.7-2.7z" fill="currentColor" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round" /><path d="M9 11v4.5" stroke="currentColor" strokeWidth="1.5" strokeLinecap="round" /></svg>;
/** A sample of the type's line on the map: types differ by pattern and word, not by colour alone */
export const Line = ({ type }: { type: LinkKind }) => <svg className="lk-line" viewBox="0 0 20 8" aria-hidden="true"><path data-type={type} d="M1 4H19" /></svg>;
type MarkKind = "memory" | "note" | "draft";
export const Mark = ({ is, outside, label }: { is: MarkKind; outside?: boolean; label?: string }) => (
  <i className="lk-mk" data-is={is} data-outside={outside || undefined} role={label ? "img" : undefined} aria-label={label} title={label} aria-hidden={label ? undefined : true} />
);
/** what names an item in a button or a sentence */
const words = (item: LinkItem) => item.title ?? item.text;

type CardLink = ItemLink & { kind: Exclude<LinkKind, "related"> };
/** The panel shows the card, the question before a delete (its second press), the field of "Edit…", or a change of notes */
export type Step = { ask: Extract<LinkAct, { do: "keep" | "delete" }> } | "edit" | "note" | null;

/** One item: always the full text */
function Full({ item, engine, children }: { item: LinkItem; engine: Engine; children?: ReactNode }) {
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
      {children}
    </div>
  );
}

const draftFrom = (from: LinkItem[]) => {
  const kind = from.every((i) => i.kind === "note") ? "note" : from.every((i) => i.kind === "memory") ? "memory" : "item";
  const folders = new Set(from.map((i) => (typeof i.where === "object" && "folder" in i.where ? i.where.folder : "")));
  return L.draftFrom(from.length, kind, folders.size === 1 ? [...folders][0] : undefined);
};

const botOf = (i: LinkItem) => (typeof i.where === "object" && "bot" in i.where ? i.where.bot : null);
/** the memories a saved "Edit…" takes away: `links/mod.rs` `save` */
const replaced = (link: CardLink, items: LinkItem[]) =>
  (link.kind === "idea" ? [] : link.kind === "stale" ? items.slice(0, 1) : items).filter((i) => i.kind === "memory");

export interface PairProps {
  link: CardLink; items: LinkItem[]; engine: Engine; step: Step; onStep: (step: Step) => void;
  /** what Escape does while the question or the field is open */
  escape: RefObject<(() => void) | null>;
  onBack: () => void; onDismiss?: () => void; onOpenNote?: (ref: string) => void; onOpenMemory?: (ref: string) => void;
  onChange?: (link: ItemLink, act: LinkAct) => void;
  /** every bot that can be given a memory */
  readers?: LinkBot[];
  /** why the last press on this card wrote nothing */
  refused?: Refused;
  /** a change of notes: what can be asked, and what was answered */
  notes?: NoteActions;
  note?: NotePanel;
}

/** The opened suggestion: both full texts with the line still between them */
export function Pair(p: PairProps) {
  const { link, step, refused } = p;
  const name = useId();
  return (
    <div className="lk-slip" role="group" aria-labelledby={name} tabIndex={-1} data-link={link.id}>
      {step === "note" ? <NoteViews link={link} engine={p.engine} panel={p.note!} notes={p.notes!} name={name} refused={refused} escape={p.escape} tie={<Tie type={link.kind} under />} />
        : step === "edit" ? <Edit {...p} name={name} />
        : step && !refused?.gone ? <Ask {...p} act={step.ask} name={name} />
        : <Card {...p} name={name} />}
    </div>
  );
}

const Refusal = ({ text }: { text?: string }) => (text ? <p className="lk-warn" role="alert">{text}</p> : null);
/** `under`: each text has a heading above it, so the line is lower */
const Tie = ({ type, under }: { type: LinkKind; under?: boolean }) => <svg className="lk-tie" data-under={under || undefined} viewBox="0 0 60 20" preserveAspectRatio="none" aria-hidden="true"><path data-type={type} d="M0 10C20 -2 40 22 60 10" /></svg>;

/** The card: what was suggested, and under each text what may be done with it */
function Card({ link, items, engine, onStep, onBack, onDismiss, onOpenNote, onOpenMemory, onChange, refused, notes, name }: PairProps & { name: string }) {
  const { kind, keep = [], delete: gone = [], confirm = [] } = link;
  /** the text that stays if the button the pointer or the focus is on is pressed */
  const [lean, setLean] = useState<string | null>(null);
  const may = !refused?.gone && onChange;
  const other = (ref: string) => items.find((i) => i.ref !== ref)?.ref ?? "";
  const takes = replaced(link, items);

  const button = (label: string, onClick: () => void, extra?: { about?: string; go?: string; keeps?: string }) => (
    <button type="button" className="act quiet" data-go={extra?.go} aria-label={extra?.about === undefined ? undefined : L.about(label, extra.about)} onClick={onClick}
      onPointerEnter={() => setLean(extra?.keeps ?? null)} onPointerLeave={() => setLean(null)} onFocus={() => setLean(extra?.keeps ?? null)} onBlur={() => setLean(null)}>{label}</button>
  );
  const press = (act: Extract<LinkAct, { do: "keep" | "delete" }>) => {
    if (confirm.includes(act.item)) onStep({ ask: act });
    else onChange!(link, act);
  };
  const edit = (about?: string, label = L.edit) => (
    <button type="button" className="act quiet" data-go="edit" aria-label={label === L.edit && about !== undefined ? L.about(label, about) : undefined} onClick={() => onStep("edit")}>{label}</button>
  );
  const side = (i: LinkItem) => {
    const buttons = [
      i.kind === "note" && onOpenNote && button(L.openNote, () => onOpenNote(i.ref), { about: i.title }),
      may && i.kind === "memory" && keep.includes(i.ref) && button(L.keepThis, () => press({ do: "keep", item: i.ref }), { about: words(i), go: `keep:${i.ref}`, keeps: i.ref }),
      may && notes && i.kind === "note" && keep.includes(i.ref) && button(L.notes.keepThis, () => notes.view(link, { do: "keep", keep: i.ref }), { about: words(i), go: `keep:${i.ref}`, keeps: i.ref }),
      may && gone.includes(i.ref) && button(L.deleteMemory, () => press({ do: "delete", item: i.ref }), { about: words(i), go: `delete:${i.ref}`, keeps: other(i.ref) }),
      link.open === i.ref && onOpenMemory && button(L.openMemory, () => onOpenMemory(i.ref), { about: words(i) }),
      may && link.edit && takes.length === 1 && takes[0].ref === i.ref && edit(words(i)),
    ].filter(Boolean);
    const fate = !!may && keep.length + gone.length > 0;
    return (
      <div key={i.ref} className="lk-half" data-fate={fate && lean ? (i.ref === lean ? "keep" : "del") : undefined}>
        <Full item={i} engine={engine}>
          {(buttons.length > 0 || fate) && (
            <div className="lk-pick">
              {buttons.map((b, k) => <span key={k}>{b}</span>)}
              {fate && <span className="lk-fate" aria-hidden="true"><span>{L.willKeep}</span><span>{L.willDelete}</span></span>}
            </div>
          )}
        </Full>
      </div>
    );
  };

  const bot = items.map(botOf).find(Boolean)?.name;
  const does = link.note ? (link.note === "keeps" ? L.why.keeps(bot ?? L.unknownBot) : L.why[link.note])
    : keep.length ? `${L.keepingDeletes}${items.some((i) => i.pinned) && !items.some((i) => i.outside) ? ` ${L.pinMoves}` : ""}`
    : kind === "idea" ? L.youChoose : kind === "stale" ? L.mayBeOld : "";

  return (
    <>
      <div className="lk-hd"><button type="button" className="act bare" onClick={onBack}>{BackIcon}{L.back}</button></div>
      <div className="lk-ttl"><h3 id={name} data-type={kind}><Line type={kind} />{L.types[kind]}</h3><span>{L.by(engine)}</span></div>
      <Refusal text={refused?.text} />
      {link.why && <p className="lk-why">{link.why}</p>}
      <div className="lk-pair">
        {kind === "idea" ? (
          <div className="lk-half">
            <div className="lk-item" data-side={link.id}>
              <div className="lk-kind"><Mark is="draft" />{L.newMemory}<span aria-hidden="true">·</span><span>{L.notSaved}</span></div>
              <p className="lk-full">{link.draft}</p>
              {may && link.add && <p className="lk-len">{L.willRead(bot)}</p>}
              {may && (link.add || link.edit) && (
                <div className="lk-pick">
                  {link.add && button(L.addMemory, () => onChange!(link, { do: "add" }))}
                  {link.edit && edit()}
                </div>
              )}
            </div>
          </div>
        ) : items.slice(0, 1).map(side)}
        <Tie type={kind} />
        {kind === "idea" ? (
          <div className="lk-half">
            <p className="lk-from">{draftFrom(items)}</p>
            {items.map((i) => (
              <Full key={i.ref} item={i} engine={engine}>
                {i.kind === "note" && onOpenNote && <div className="lk-pick">{button(L.openNote, () => onOpenNote(i.ref), { about: i.title })}</div>}
              </Full>
            ))}
          </div>
        ) : items.slice(1).map(side)}
      </div>
      <div className="lk-foot">
        <span>{does}</span>
        <div className="lk-pick">
          {may && link.edit && takes.length === 2 && edit(undefined, L.editBoth)}
          {may && notes && link.edit && items.every((i) => i.kind === "note") && <button type="button" className="act quiet" data-go="edit" onClick={() => notes.start(link)}>{L.notes.editBoth}</button>}
          {onDismiss && <button type="button" className="act quiet" onClick={onDismiss}>{L.dismiss[kind]}</button>}
        </div>
      </div>
    </>
  );
}

/** The second press: both full texts, and focus on Cancel */
function Ask({ link, items, engine, act, onStep, onChange, refused, escape, name }: PairProps & { act: Extract<LinkAct, { do: "keep" | "delete" }>; name: string }) {
  const cancel = useRef<HTMLButtonElement>(null);
  const back = () => onStep(null);
  useEffect(() => { escape.current = back; return () => { escape.current = null; }; });
  // also after an answer that brought a new list: a second quick press of the same key must not delete
  useEffect(() => { focusWithDeferredRing(cancel.current!); }, [refused, link.loses]);

  const gone = items.find((i) => (act.do === "delete" ? i.ref === act.item : i.ref !== act.item))!;
  const kept = items.find((i) => i !== gone)!;
  const { loses } = link;
  const beside = items.some((i) => i.kind === "note");
  const who = loses && [loses.bots.length ? L.ask.bots(loses.bots) : "", loses.limited ? L.ask.limited : ""].filter(Boolean).join(" ");
  return (
    <>
      <div className="lk-ttl"><h3 id={name}>{beside ? L.ask.beside : L.ask.tagged}</h3></div>
      <Refusal text={refused?.text} />
      <p className="lk-says">{beside ? who || L.ask.unknown : `${L.ask.taggedWhy}${gone.pinned ? ` ${L.ask.pinStays}` : ""}`}</p>
      <div className="lk-pair">
        <div className="lk-half"><b className="lk-will" data-del>{L.willDelete}</b><Full item={gone} engine={engine} /></div>
        <Tie type={link.kind} under />
        <div className="lk-half"><b className="lk-will">{L.willKeep}</b><Full item={kept} engine={engine} /></div>
      </div>
      <div className="lk-foot">
        <span>{L.canUndo}</span>
        <div className="lk-pick">
          <button ref={cancel} type="button" className="act quiet" onClick={back}>{L.cancel}</button>
          {/* what the owner was shown goes back with the yes: Rust deletes only if it still holds */}
          <button type="button" className="act danger" onClick={() => onChange?.(link, { ...act, confirmed: true, ...(act.do === "delete" && loses ? { loses } : {}) })}>{L.deleteMemory}</button>
        </div>
      </div>
    </>
  );
}

/** as `memory::clean` keeps it: one line, no space around */
const saved = (text: string) => text.replace(/[\n\r\t\u0085\u2028\u2029]/g, " ").trim();

/** "Edit…": the full text of all that goes, one field, who reads it. The lines under it follow the typing */
function Edit({ link, items, engine, readers = [], onStep, onChange, refused, escape, name }: PairProps & { name: string }) {
  const takes = replaced(link, items);
  // only a bot on the card is chosen for the owner; with none nothing is
  const [start] = useState(() => ({ text: link.draft ?? takes[0]?.text ?? "", who: items.map(botOf).find(Boolean)?.id ?? "" }));
  const [text, setText] = useState(start.text);
  const [who, setWho] = useState(start.who);
  const [discard, setDiscard] = useState(false);
  const field = useRef<HTMLTextAreaElement>(null);
  const keep = useRef<HTMLButtonElement>(null);
  const ids = useId();
  const dirty = text !== start.text || who !== start.who;
  const stay = () => { setDiscard(false); field.current?.focus(); };
  const cancel = () => {
    if (discard) return stay();
    if (dirty) setDiscard(true);
    else onStep(null);
  };
  useEffect(() => { escape.current = cancel; return () => { escape.current = null; }; });
  useEffect(() => { focusWithDeferredRing(field.current!); }, []);
  // the question and its two buttons are at the foot, which may be under the window's edge
  useEffect(() => { if (discard) { keep.current!.closest(".lk-foot")!.scrollIntoView?.({ block: "nearest" }); focusWithDeferredRing(keep.current!); } }, [discard]);

  const t = saved(text);
  const botName = (id: string) => readers.find((b) => b.id === id)?.name ?? items.map(botOf).find((b) => b?.id === id)?.name ?? L.unknownBot;
  const effect = () => {
    if (!t) return [L.effect.empty];
    const same = takes.find((i) => i.text === t);
    const drafted = !same && link.draft === t;
    const outside = same ? !!same.outside : drafted && !!link.tagged;
    const had = takes.map((i) => botOf(i)?.id ?? "all");
    const lines = [same ? (outside ? L.effect.sameTagged : "") : drafted ? (outside ? L.effect.draftTagged(engine) : L.effect.draft(engine)) : L.effect.yours];
    if (!who) lines.push(L.effect.chooseWho);
    else if (had.length && who === "all" && !had.includes("all")) lines.push(L.effect.more(botName(had[0])));
    else if (who !== "all" && had.includes("all")) lines.push(L.effect.fewer(botName(who)));
    else lines.push(who === "all" ? L.effect.every : L.effect.only(botName(who)));
    if (takes.some((i) => i.pinned)) lines.push(outside ? L.effect.pinStays : L.effect.pinMoves);
    return lines.filter(Boolean);
  };
  const off = !who || !t || !!refused?.gone;

  return (
    <>
      <div className="lk-ttl"><h3 id={name}>{takes.length === 2 ? L.heading.both : link.kind === "idea" ? L.heading.idea : L.heading.one}</h3></div>
      <Refusal text={refused?.text} />
      <div className="lk-pair" data-edit={takes.length ? "" : "solo"}>
        {takes.length > 0 && <div className="lk-half"><b className="lk-will" data-del>{L.willDelete}</b>{takes.map((i) => <Full key={i.ref} item={i} engine={engine} />)}</div>}
        <div className="lk-half lk-form">
          <label className="lk-will" htmlFor={`${ids}t`}>{L.willSave}</label>
          <textarea ref={field} id={`${ids}t`} rows={Math.min(12, Math.max(4, Math.ceil(text.length / 34)))} value={text} onChange={(e) => { setText(e.target.value); setDiscard(false); }} />
          <label className="lk-len" htmlFor={`${ids}w`}>{L.whoReads}</label>
          <select id={`${ids}w`} value={who} onChange={(e) => { setWho(e.target.value); setDiscard(false); }}>
            {!who && <option value="">{L.choose}</option>}
            <option value="all">{L.allChats}</option>
            {readers.map((b) => <option key={b.id} value={b.id}>{b.name}</option>)}
          </select>
          <div className="lk-fx" aria-live="polite">{effect().map((line) => <p key={line}>{line}</p>)}</div>
        </div>
      </div>
      <div className="lk-foot">
        {discard ? <span className="lk-discard" role="alert">{L.discardAsk}</span> : <span>{takes.length ? L.canUndo : ""}</span>}
        <div className="lk-pick">
          {discard ? (
            <>
              <button ref={keep} type="button" className="act quiet" onClick={stay}>{L.keepEditing}</button>
              <button type="button" className="act danger" onClick={() => onStep(null)}>{L.discard}</button>
            </>
          ) : (
            <>
              <button type="button" className="act quiet" onClick={cancel}>{L.cancel}</button>
              <button type="button" className="act quiet" disabled={off} onClick={() => onChange?.(link, { do: "save", bot: who === "all" ? null : who, text })}>{takes.length ? L.saveDeleting(takes.length) : L.save}</button>
            </>
          )}
        </div>
      </div>
    </>
  );
}
