// S34 PR 6: the two views of a change of notes, the field of "Edit…" and the question before anything goes. Markup only:
// Rust says who reads what, and every change goes out through a callback (docs/stories/S34-links.md, "Changing notes").
import { type ReactNode, type RefObject, useEffect, useId, useRef, useState } from "react";
import { L } from "../../copy/links.ts";
import { T } from "../../copy/strings.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";
import { copyText } from "../chat/chat.ts";
import type { ItemLink, Refused } from "./LinksLook.tsx";
import { Mark } from "./LinksPair.tsx";

/** A bot on one engine that may read a note: `notes/change.rs` `Reader` */
export type Reader = { agent: string; name: string; engine: string; level: "relevant" | "always" | null };
/** One note with its whole text as it is on disk now. `more`: its header has lines besides title and tags */
export type Shown = { id: string; title: string; folder: string; tags: string[]; more: boolean; text: string; seenBy: Reader[] };
/** What the second press will do. Only the view with this `ticket` can be applied */
export type Confirm = {
  ticket: number; gone: Shown; kept: Shown; links: number | null; lost: Reader[]; after: Reader[]; gained: Reader[]; unshare: boolean; text: string | null;
};
/** What "Edit…" starts from. `widens`: "Not shared" is preselected */
export type Start = { kept: string; widens: boolean; into: Shown; from: Shown; gained: Reader[] };
export type NoteAsk = { do: "keep"; keep: string } | { do: "edit"; kept: string; text: string; keepAccess?: boolean };
/** What Rust answered for the opened card. `ask`: what `confirm` answers; `moved`: it is a new one, the first did not hold */
export type NotePanel = { card: string; start?: Start; confirm?: Confirm; ask?: NoteAsk; moved?: boolean };
export interface NoteActions {
  start: (link: ItemLink) => void;
  view: (link: ItemLink, ask: NoteAsk) => void;
  apply: (link: ItemLink, ticket: number) => void;
  /** out of the question: to the field of "Edit…" if it came from there */
  back: () => void;
  close: () => void;
}

// what shows nothing on screen but is in the file. An emoji's own joiners and selectors stay as they are
const HIDDEN = /(\p{Extended_Pictographic}(?:\ufe0f|\p{Emoji_Modifier}|\u200d\p{Extended_Pictographic})*)|([^\P{Cc}\t\n\r]|[\p{Cf}\u034f\u115f\u1160\u17b4\u17b5\u180b-\u180f\u2028\u2029\u2800\u3164\ufe00-\ufe0f\uffa0\u{e0000}-\u{e0fff}])/gu;
/** A note's text with every hidden character written out, as ⟨U+202E⟩ */
export const visible = (text: string) =>
  text.replace(HIDDEN, (all, emoji: string | undefined) => (emoji ? all : `⟨U+${all.codePointAt(0)!.toString(16).toUpperCase().padStart(4, "0")}⟩`));

function Note({ note, seenBy = note.seenBy, text = note.text, more }: { note: Shown; seenBy?: Reader[]; text?: string; more?: string }) {
  return (
    <div className="lk-item">
      <div className="lk-kind"><Mark is="note" />{L.note}<span aria-hidden="true">·</span><span>{L.inNotes(note.folder || L.noCategory)}</span></div>
      <p className="lk-title">{visible(note.title)}</p>
      {note.tags.length > 0 && <p className="lk-len">{L.notes.tags(note.tags.map(visible))}</p>}
      <p className="lk-len">{L.notes.seen(seenBy)}</p>
      {more && <p className="lk-len">{more}</p>}
      {text ? <p className="lk-full lk-plain">{visible(text)}</p> : <p className="lk-len">{L.notes.empty}</p>}
    </div>
  );
}

/** The yes. A quick second press of what opened the question does not reach it */
function Yes({ children, onYes }: { children: ReactNode; onYes: () => void }) {
  const [shown] = useState(() => performance.now());
  return (
    <button type="button" className="act danger" onKeyDown={(e) => { if (e.repeat) e.preventDefault(); }}
      onClick={(e) => { if (e.detail <= 1 && performance.now() - shown >= 400) onYes(); }}>{children}</button>
  );
}

interface Props {
  link: ItemLink; engine: string; panel: NotePanel; notes: NoteActions; name: string;
  refused?: Refused; escape: RefObject<(() => void) | null>; tie: ReactNode;
}

const Warn = ({ text }: { text?: string }) => (text ? <p className="lk-warn" role="alert">{text}</p> : null);

/** The question: everything that changes, then the two buttons, with the focus on Cancel */
function Question({ link, engine, panel, confirm, notes, name, refused, escape, tie }: Props & { confirm: Confirm }) {
  const { gone, kept, lost, after, gained, unshare, text, ticket, links } = confirm;
  const cancel = useRef<HTMLButtonElement>(null);
  useEffect(() => { escape.current = notes.back; return () => { escape.current = null; }; });
  // also after an answer that brought a new question: a second quick press of the same key must not delete
  useEffect(() => { focusWithDeferredRing(cancel.current!); }, [ticket, refused]);
  const edit = text !== null;
  const lostKept = kept.seenBy.filter((r) => !after.some((a) => a.agent === r.agent && a.engine === r.engine));
  return (
    <>
      <div className="lk-ttl"><h3 id={name}>{edit ? L.notes.saveTitle(visible(gone.title)) : L.notes.deleteTitle(visible(gone.title))}</h3></div>
      <Warn text={refused?.text ?? (panel.moved ? L.notes.moved : undefined)} />
      <div className="lk-says">
        <p>{edit ? L.notes.gets(visible(kept.title)) : L.notes.stays(visible(kept.title))}</p>
        {lost.length > 0 && <p><b>{L.notes.lostText(lost)}</b></p>}
        {lostKept.length > 0 && <p><b>{L.notes.lostKept(visible(kept.title), lostKept)}</b></p>}
        {unshare && <p>{L.notes.unshared(visible(kept.title))}</p>}
        {gained.length > 0 && <p><b>{L.notes.gained(visible(gone.title), gained)}</b></p>}
        {links !== 0 && <p>{L.notes.links(links)}</p>}
        <p>{L.notes.fromStart(engine)}</p>
      </div>
      <div className="lk-pair">
        <div className="lk-half"><b className="lk-will" data-del>{L.willDelete}</b><Note note={gone} more={gone.more ? L.notes.moreGone : undefined} /></div>
        {tie}
        <div className="lk-half"><b className="lk-will">{edit ? L.willSave : L.willKeep}</b>
          {edit ? <Note note={kept} text={text} seenBy={after} more={kept.more ? L.notes.moreKept : undefined} /> : <Note note={kept} />}</div>
      </div>
      <div className="lk-foot">
        <span>{L.canUndo}</span>
        <div className="lk-pick">
          <button ref={cancel} type="button" className="act quiet" onClick={notes.back}>{L.cancel}</button>
          <Yes key={ticket} onYes={() => notes.apply(link, ticket)}>{edit ? L.notes.saveDelete : L.notes.delete}</Yes>
        </div>
      </div>
    </>
  );
}

type Typed = { text: string; keep: boolean };

/** "Edit…": both full texts, one field that starts with the kept note's, and who sees the result */
function Form({ link, start, notes, name, refused, escape, typed, setTyped, back }: Props & {
  start: Start; typed: Typed; setTyped: (t: Typed) => void; back: boolean;
}) {
  const { into, from, widens } = start;
  const [discard, setDiscard] = useState(false);
  const [copied, setCopied] = useState<"done" | "failed">();
  const field = useRef<HTMLTextAreaElement>(null);
  const keep = useRef<HTMLButtonElement>(null);
  const save = useRef<HTMLButtonElement>(null);
  const copy = useRef<HTMLButtonElement>(null);
  const ids = useId();
  const dirty = typed.text !== into.text || typed.keep;
  const over = !!refused?.gone;
  const stay = () => { setDiscard(false); if (!over) field.current?.focus(); };
  const cancel = () => {
    if (discard) return stay();
    // after a refusal that shut Save, the text is safe only once it is copied
    if (over ? typed.text !== into.text && copied !== "done" : dirty) setDiscard(true);
    else notes.close();
  };
  useEffect(() => { escape.current = cancel; return () => { escape.current = null; }; });
  useEffect(() => { if (!over) focusWithDeferredRing(back ? save.current! : field.current!); }, []); // eslint-disable-line react-hooks/exhaustive-deps
  // the question and its two buttons are at the foot, which may be under the window's edge
  useEffect(() => { if (discard) { keep.current!.closest(".lk-foot")!.scrollIntoView?.({ block: "nearest" }); focusWithDeferredRing(keep.current!); } }, [discard]);
  useEffect(() => { if (over && !discard) focusWithDeferredRing(copy.current!); }, [over, discard]);
  const rank = (r: Reader) => (r.level === "always" ? 2 : 1);
  // who reads the kept note and not the other one, or less of it: why it starts as not shared
  const only = into.seenBy.filter((r) => !from.seenBy.some((f) => f.agent === r.agent && f.engine === r.engine && rank(f) >= rank(r)));

  return (
    <>
      <div className="lk-ttl"><h3 id={name}>{L.notes.editBoth}</h3></div>
      <Warn text={refused?.text} />
      <div className="lk-pair" data-edit>
        <div className="lk-half">{!over && <b className="lk-will" data-del>{L.willDelete}</b>}<Note note={from} /></div>
        <div className="lk-half">{!over && <b className="lk-will">{L.notes.now}</b>}<Note note={into} /></div>
      </div>
      <div className="lk-form lk-wide">
        <label className="lk-will" htmlFor={`${ids}t`}>{L.notes.newText(visible(into.title))}</label>
        <textarea ref={field} id={`${ids}t`} rows={Math.min(16, Math.max(5, typed.text.split("\n").length + 1))} value={typed.text}
          readOnly={over} onChange={(e) => { setTyped({ ...typed, text: e.target.value }); setDiscard(false); }} />
        {widens ? (
          <>
            <label className="lk-len" htmlFor={`${ids}w`}>{L.notes.whoLabel}</label>
            <select id={`${ids}w`} value={typed.keep ? "keep" : "not"} disabled={over}
              onChange={(e) => { setTyped({ ...typed, keep: e.target.value === "keep" }); setDiscard(false); }}>
              <option value="not">{L.notes.notShared}</option>
              <option value="keep">{L.notes.asNow}</option>
            </select>
            <div aria-live="polite">
              <p>{typed.keep ? L.notes.gained(visible(from.title), start.gained) : L.notes.only(visible(into.title), visible(from.title), only)}</p>
            </div>
          </>
        ) : <p className="lk-len">{L.notes.seen(into.seenBy)}</p>}
      </div>
      <div className="lk-foot">
        {discard ? <span className="lk-discard" role="alert">{L.discardAsk}</span> : <span>{over ? "" : L.canUndo}</span>}
        <div className="lk-pick">
          {discard ? (
            <>
              <button ref={keep} type="button" className="act quiet" onClick={stay}>{L.keepEditing}</button>
              <button type="button" className="act danger" onClick={notes.close}>{L.discard}</button>
            </>
          ) : over ? (
            <>
              <button ref={copy} type="button" className="act quiet" onClick={() => void copyText(typed.text).then(() => setCopied("done"), () => setCopied("failed"))}>{copied === "done" ? L.notes.copied : copied ? T.copy.failed : L.notes.copy}</button>
              <button type="button" className="act quiet" onClick={cancel}>{L.notes.close}</button>
            </>
          ) : (
            <>
              <button type="button" className="act quiet" onClick={cancel}>{L.cancel}</button>
              <button ref={save} type="button" className="act quiet" disabled={!typed.text.trim()}
                onClick={() => notes.view(link, { do: "edit", kept: start.kept, text: typed.text, ...(widens && { keepAccess: typed.keep }) })}>{L.notes.save}</button>
            </>
          )}
        </div>
      </div>
    </>
  );
}

/** What is typed stays while the question is on screen, and comes back with Cancel */
export function NoteViews(p: Props) {
  const { start, confirm } = p.panel;
  const [typed, setTyped] = useState<Typed>(() => ({ text: start?.into.text ?? "", keep: false }));
  const asked = useRef(false);
  if (confirm) asked.current = true;
  // a taller or shorter view can end under the window's edge; and it is read from its start, or at the reason it was
  // refused, not from where the last view was left (a phone's sheet keeps its place)
  const top = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    const slip = top.current?.closest(".lk-slip");
    if (!slip) return;
    slip.scrollIntoView?.({ block: "nearest" });
    // back from the question the focus is on Save…, down where it was
    const read = (!confirm && (slip.querySelector(".lk-warn") || (asked.current && document.activeElement))) || null;
    if (!read) slip.scrollTop = 0;
    (read || slip.querySelector(".lk-ttl"))?.scrollIntoView?.({ block: "nearest" });
  }, [confirm?.ticket, !confirm, p.refused]); // eslint-disable-line react-hooks/exhaustive-deps
  return (
    <>
      <span ref={top} hidden />
      {confirm ? <Question {...p} confirm={confirm} /> : start ? <Form {...p} start={start} typed={typed} setTyped={setTyped} back={asked.current} /> : null}
    </>
  );
}
