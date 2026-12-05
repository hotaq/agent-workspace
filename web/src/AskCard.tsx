// S10 mock A: the Allow / Decline card in the chat. The raw request first; Codex's reason only as a quote.
// Decline is the default: first, focused when the card comes (unless you are typing in the box), and Esc (App.tsx).
// Split with UX/UI: props, ARIA, labels, button order, focus and data-* are the logic's; the look and `.ico` are UX/UI's.
import { useEffect, useId, useRef } from "react";
import { T } from "./copy.ts";
import { Glyph } from "./icons.tsx";
import { type CardView, diffLines } from "./folder.ts";

export type CardAnswer = "once" | "chat" | "declined";

export function AskCard({ view, more, focus, onAnswer }: { view: CardView; more: number; focus: boolean; onAnswer: (a: CardAnswer) => void }) {
  const id = useId();
  const decline = useRef<HTMLButtonElement>(null);
  useEffect(() => {
    const btn = decline.current;
    if (!focus || !btn) return;
    // Owner (#76): Decline gets focus when the card comes, but its ring shows only once you use the keyboard. WebKit
    // draws :focus-visible for a focus set by code after a key (Enter sent the message), so the ring is marked
    // `data-ring="off"` (app.css hides it) until the first key press anywhere, then "on" (app.css draws it on :focus,
    // whatever the engine decides); leaving the button drops the mark (the usual :focus-visible again).
    btn.dataset.ring = "off";
    btn.focus({ preventScroll: true });
    const key = () => {
      if (btn.dataset.ring === "off") btn.dataset.ring = "on";
    };
    const left = () => {
      delete btn.dataset.ring;
      document.removeEventListener("keydown", key, true);
    };
    document.addEventListener("keydown", key, true);
    btn.addEventListener("blur", left, { once: true });
    return () => {
      document.removeEventListener("keydown", key, true);
      btn.removeEventListener("blur", left);
    };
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
        {(view.diff || view.args) && (
          <div className="ask-raw">
            {view.diff ? (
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
        <button className="act quiet" type="button" onClick={() => onAnswer("chat")}>{T.ask.chat}</button>
      </div>
      <p className="ask-note">{T.ask.note(view.scope)}</p>
      {more > 0 && <p className="ask-more">{T.ask.more(more)}</p>}
    </div>
  );
}
