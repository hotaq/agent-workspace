// S15: how Claude chats and engine switching look (docs/design/S15-claude-ui/spec.md). Display only: every piece takes
// props and calls back; no state, no invoke, no timers. Dev wires the logic; the look is app.css (tokens only).
import { T } from "../../copy/strings.ts";
import { type Engine, EngineIcon, ErrGlyph } from "../../ui/icons.tsx";

/** The engine's name as the screen says it */
export const engineName = (e: Engine) => T.engine[e];

/** §5a: where a chat changed engine, saved with the chat, just before the first message to the new engine */
export const SwitchLine = ({ engine, model }: { engine: Engine; model: string }) => (
  <div className="switch" role="separator">
    <EngineIcon engine={engine} />
    <span>{T.switch.line(engineName(engine), model)}</span>
  </div>
);

/** §3: a closed Claude chat went on: Claude started again with the chat's text */
export const RestartLine = () => (
  <div className="switch" role="separator">
    <EngineIcon engine="claude" />
    <span>{T.switch.restarted}</span>
  </div>
);

/** §5c: who answered, above each reply, only in a chat that has used both engines */
export const ReplyBy = ({ engine, model }: { engine: Engine; model: string }) => (
  <div className="by">
    <EngineIcon engine={engine} />
    <span>{T.switch.by(engineName(engine), model)}</span>
  </div>
);

/** §5b: the one-time usage note under the box (the first switch or restart in this app, until that send) */
export const UsageNote = ({ engine }: { engine: Engine }) => (
  <p className="hint" aria-live="polite">{T.switch.usage(engineName(engine))}</p>
);

export type ClosedWhy = keyof typeof T.claude.closed;
/** §3: why Claude closed, or why it can't open (3 already open). No button: the chat goes on with the next message */
export const ClosedCard = ({ why }: { why: ClosedWhy }) => {
  const c = T.claude.closed[why];
  const calm = why === "idle"; // nothing failed
  return (
    <div className={calm ? "err calm" : "err"} role={calm ? "status" : "alert"} data-closed={why}>
      <h2>{!calm && <ErrGlyph />}{c.title}</h2>
      <p>{c.body}</p>
    </div>
  );
};

export type SignInPhase = "ready" | "waiting" | "failed";
/** §2: the sign-in card. In a new chat it replaces the empty text; in a chat with messages (`inChat`) it comes after
 *  the last reply, the chat stays on Codex and "Not now" removes it. */
export const SignInCard = ({ phase, inChat, onSignIn, onCancel, onNotNow }: {
  phase: SignInPhase;
  inChat: boolean;
  onSignIn: () => void;
  onCancel: () => void;
  onNotNow: () => void;
}) => {
  const S = T.claude.signIn;
  const waiting = phase === "waiting";
  return (
    <div className="err calm" role="status" data-sign-in={phase}>
      <h2>{S.title}</h2>
      <p>{waiting ? S.waitingBody : inChat ? `${S.body} ${S.bodyInChat}` : S.body}</p>
      {phase === "failed" && <p className="sign-err">{S.failed}</p>}
      <div className="err-acts">
        {waiting
          ? <button className="act label" type="button" aria-disabled="true">{S.waiting}</button>
          : <button className="act label" type="button" onClick={onSignIn}>{S.button}</button>}
        {waiting && <button className="act quiet label" type="button" onClick={onCancel}>{S.cancel}</button>}
        {!waiting && inChat && <button className="act quiet label" type="button" onClick={onNotNow}>{S.notNow}</button>}
      </div>
    </div>
  );
};

/** §1: a group heading in the model picker ("Codex", "Claude"); not focusable, the arrow keys skip it */
export const GroupLabel = ({ engine }: { engine: Engine }) => (
  <div className="menu-label" aria-hidden="true">{engineName(engine)}</div>
);

export type ClaudeRowState = keyof typeof T.claude.row;
/** §1: the Claude group's one row when its models can't be listed. "out" and "failed" act (sign in, download again);
 *  "downloading" and "folder" are disabled and still read. */
export const ClaudeStateRow = ({ state, onAct }: { state: ClaudeRowState; onAct: () => void }) => {
  const r = T.claude.row[state];
  const off = state === "downloading" || state === "folder";
  return (
    <button className={state === "failed" ? "mi two bad" : "mi two"} type="button" role="menuitem" tabIndex={-1} disabled={off} onClick={onAct} data-claude={state}>
      <span className="txt">
        {r.title}
        <small>{r.note}</small>
      </span>
    </button>
  );
};
