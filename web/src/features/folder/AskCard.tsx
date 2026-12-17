// S10 mock A: the Allow / Decline card in the chat. The raw request first; Codex's reason only as a quote.
// Decline is the default: first, focused when the card comes (unless you are typing in the box), and Esc (ChatPane.tsx).
// Split with UX/UI: props, ARIA, labels, button order, focus and data-* are the logic's; the look and `.ico` are UX/UI's.
import { useEffect, useId, useRef, useState } from "react";
import { T } from "../../copy/strings.ts";
import { Glyph } from "../../ui/icons.tsx";
import { type CardView, diffLines } from "./folder.ts";
import { hiddenLines, shownRows } from "./cardDiff.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";

export type CardAnswer = "once" | "chat" | "declined";

export function AskCard({ view, more: waiting, focus, onAnswer }: { view: CardView; more: number; focus: boolean; onAnswer: (a: CardAnswer) => void }) {
  const id = useId();
  const decline = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const btn = decline.current;
    if (!focus || !btn) return;
    return focusWithDeferredRing(btn);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- once, when the card comes (one card per key)
  const [open, setOpen] = useState(false);
  const rows = view.lines ? (open ? view.lines : view.lines.slice(0, shownRows(view.lines.length))) : [];
  const more = view.lines ? hiddenLines(view.lines) : 0;
  const { add = 0, del = 0 } = view;
  return (
    <div className="ask-card" role="alertdialog" aria-labelledby={`${id}h`} aria-describedby={`${id}d`} data-kind={view.kind} data-testid="ask-card">
      <h2 id={`${id}h`}>
        <Glyph name="shield" />
        {view.file !== undefined ? (
          <>
            <span className="ask-file" title={view.full}>{view.title}</span> <span className="ask-in">{view.where}</span>
            {add + del > 0 && (
              <span className="ask-stat" role="img" aria-label={T.ask.stat(add, del)}>
                {add > 0 && <span className="a">+{add}</span>}
                {add > 0 && del > 0 && " "}
                {del > 0 && <span className="d">−{del}</span>}
              </span>
            )}
          </>
        ) : (
          view.title
        )}
      </h2>
      <div id={`${id}d`}>
        {view.full !== undefined && <span className="sr">{T.ask.fullPath(view.full)}</span>}
        {view.rows.length > 0 && (
        <dl>
          {view.rows.map(([k, v], i) => (
            <div key={i} className="ask-row">
              <dt>{k}</dt>
              <dd>{v}</dd>
            </div>
          ))}
        </dl>
        )}
        {(view.diff || view.args || view.lines) && (
          <div className="ask-raw">
            {view.lines ? (
              <>
                {view.everyPlace && <p className="part">{T.ask.everyPlace}</p>}
                {view.lines.length === 0 ? (
                  <p className="part">{T.ask.empty}</p>
                ) : (
                  <pre id={`${id}l`} tabIndex={0} aria-label={T.ask.changes}>
                    {rows.map((l, k) => <span key={k} className={l.cls}>{l.text === "" ? " " : l.text}{"\n"}</span>)}
                  </pre>
                )}
                {more > 0 && (
                  <button className="lines" type="button" aria-expanded={open} aria-controls={`${id}l`} onClick={() => setOpen((o) => !o)}>
                    {open ? T.ask.showLess : T.ask.showMore(more)}
                  </button>
                )}
                {view.cuts?.map((c, k) => <p key={k} className="ask-cut">{c}</p>)}
              </>
            ) : view.diff ? (
              <pre className="diff">
                {diffLines(view.diff).map((l, j) => (
                  <span key={j} className={l.cls || undefined}>{l.text}{"\n"}</span>
                ))}
              </pre>
            ) : (
              <pre>{view.args}</pre>
            )}
          </div>
        )}
        {view.notes?.map((n, i) => <p key={i} className="ask-seen">{n}</p>)}
        {view.why && (
          <p className="why">
            {T.ask.says}
            <q>{view.why}</q>
          </p>
        )}
      </div>
      <div className="ask-foot">
        <div className="ask-btns">
          <button ref={decline} className="act" type="button" aria-keyshortcuts="Escape" onClick={() => onAnswer("declined")}>{T.ask.decline}<kbd aria-hidden="true">{T.ask.esc}</kbd></button>
          <button className="act quiet" type="button" onClick={() => onAnswer("once")}>{T.ask.once}</button>
          {!view.always && <button className="act quiet" type="button" onClick={() => onAnswer("chat")}>{T.ask.chat}</button>}
        </div>
        <p className="ask-note">{view.always ? T.ask.noteAlways[view.always.why](view.always.name) : T.ask.note(view.scope)}</p>
      </div>
      {waiting > 0 && <p className="ask-more">{T.ask.more(waiting)}</p>}
    </div>
  );
}
