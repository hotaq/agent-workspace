// S10 mock A: the Allow / Decline card in the chat. The raw request first; Codex's reason only as a quote.
// Decline is the default: first, focused when the card comes (unless you are typing in the box), and Esc (ChatPane.tsx).
// Split with UX/UI: props, ARIA, labels, button order, focus and data-* are the logic's; the look and `.ico` are UX/UI's.
import { Fragment, useEffect, useId, useRef } from "react";
import { T } from "../../copy/strings.ts";
import { Glyph } from "../../ui/icons.tsx";
import { type CardView, diffLines } from "./folder.ts";
import { focusWithDeferredRing } from "../../ui/focus.ts";

export type CardAnswer = "once" | "chat" | "declined";

export function AskCard({ view, more, focus, onAnswer }: { view: CardView; more: number; focus: boolean; onAnswer: (a: CardAnswer) => void }) {
  const id = useId();
  const decline = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const btn = decline.current;
    if (!focus || !btn) return;
    return focusWithDeferredRing(btn);
  }, []); // eslint-disable-line react-hooks/exhaustive-deps -- once, when the card comes (one card per key)
  return (
    <div className="ask-card" role="alertdialog" aria-labelledby={`${id}h`} aria-describedby={`${id}d`} data-kind={view.kind} data-testid="ask-card">
      <h2 id={`${id}h`}>
        <Glyph name="shield" />
        {view.title}
      </h2>
      <div id={`${id}d`}>
        <dl>
          {view.rows.map(([k, v], i) => (
            <div key={i} className="ask-row">
              <dt>{k}</dt>
              <dd>{v}</dd>
            </div>
          ))}
        </dl>
        {(view.diff || view.args || view.blocks) && (
          <div className="ask-raw">
            {view.blocks ? (
              view.blocks.map((b, j) => (
                <Fragment key={j}>
                  <p className="part">{b.label}</p>
                  <pre tabIndex={0} aria-label={b.label}>{b.text.split("\n").map((l, k) => <span key={k}>{l === "" ? " " : l}</span>)}</pre>
                  {b.hidden && <p className="ask-cut">{b.hidden}</p>}
                  {b.cut && <p className="ask-cut">{b.cut}</p>}
                </Fragment>
              ))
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
      <div className="ask-btns">
        <button ref={decline} className="act" type="button" onClick={() => onAnswer("declined")}>{T.ask.decline}</button>
        <button className="act quiet" type="button" onClick={() => onAnswer("once")}>{T.ask.once}</button>
        {!view.always && <button className="act quiet" type="button" onClick={() => onAnswer("chat")}>{T.ask.chat}</button>}
      </div>
      <p className="ask-note">{view.always ? T.ask.noteAlways[view.always.why](view.always.name) : T.ask.note(view.scope)}</p>
      {more > 0 && <p className="ask-more">{T.ask.more(more)}</p>}
    </div>
  );
}
