// S15: how Claude chats look (docs/design/S15-claude-ui/spec.md). Display only: every piece takes
// props and calls back; no state, no invoke, no timers. Dev wires the logic; the look is app.css (tokens only).
import { T } from "../../copy/strings.ts";
import { type Engine, ErrGlyph } from "../../ui/icons.tsx";
import type { ClaudeStatus } from "../model-picker/providers.ts";

/** The engine's name as the screen says it */
export const engineName = (e: Engine) => T.engine[e];

export type ClosedWhy = keyof typeof T.claude.closed;
/** §3: why Claude closed (`lost`: New chat is the way on; `stopfail`: the chat goes on, no button), or why it can't
 *  answer now (3 answering: no button) */
export const ClosedCard = ({ why, onNewChat }: { why: ClosedWhy; onNewChat?: () => void }) => {
  const c = T.claude.closed[why];
  return (
    <div className="err" role="alert" data-closed={why}>
      <h2><ErrGlyph />{c.title}</h2>
      <p>{c.body}</p>
      {why === "lost" && onNewChat && <button className="act label" type="button" onClick={onNewChat}>{T.list.newChat}</button>}
    </div>
  );
};

export type SignInPhase = "ready" | "waiting" | "failed" | "notKept";
/** §2: the sign-in card, in an empty Claude chat in place of `ClaudeEmpty`. "failed" and "notKept" can be tried again */
export const SignInCard = ({ phase, onSignIn, onCancel }: { phase: SignInPhase; onSignIn: () => void; onCancel: () => void }) => {
  const S = T.claude.signIn;
  const waiting = phase === "waiting";
  const bad = phase === "failed" || phase === "notKept";
  return (
    <div className="err calm" role="status" data-sign-in={phase}>
      <h2>{S.title}</h2>
      <p>{waiting ? S.waitingBody : S.body}</p>
      {bad && <p className="sign-err">{S[phase]}</p>}
      <div className="err-acts">
        {waiting
          ? <>
              <button className="act label" type="button" aria-disabled="true">{S.waiting}</button>
              <button className="act quiet label" type="button" onClick={onCancel}>{S.cancel}</button>
            </>
          : <button className="act label" type="button" onClick={onSignIn}>{bad ? S.retry : S.button}</button>}
      </div>
    </div>
  );
};

/** S37: the sign-in card's look, in its place when only the Claude program is missing. Cancel closes the card; nothing
 *  can stop the download itself */
export const UpdateCard = ({ status, onDownload, onCancel }: { status: ClaudeStatus | null; onDownload: () => void; onCancel: () => void }) => {
  const S = T.claude.update;
  const busy = status === "downloading";
  return (
    <div className="err calm" role="status" data-sign-in="update">
      <h2>{S.title}</h2>
      <p>{S.body}</p>
      {status === "failed" && <p className="sign-err">{S.failed}</p>}
      <div className="err-acts">
        <button className="act label" type="button" aria-disabled={busy || undefined} onClick={busy ? undefined : onDownload}>{busy ? T.claude.row.downloading.title : T.claude.download}</button>
        {busy && <button className="act quiet label" type="button" onClick={onCancel}>{T.claude.signIn.cancel}</button>}
      </div>
    </div>
  );
};

/** An empty Claude chat's words, inside `.col.blank`: text only, saved on this Mac; in a folder chat the folder line (S21 copy A) */
/** `folder`: how the empty chat names it (`{place}`); `later`: S35, Default's folder is not made yet */
/** `unknown`: S35, where the chat works is not known yet, so nothing is said about it */
export const ClaudeEmpty = ({ folder = null, mcp, later, unknown }: { folder?: string | null; /** S35: a Default chat's line about the owner's servers */ mcp?: string; later?: string; unknown?: boolean }) => (
  <>
    <h2>{T.claude.emptyTitle}</h2>
    {!unknown && <p>{folder === null ? T.claude.emptyTextOnly : T.folder.emptyFolderClaude(folder)}</p>}
    {mcp && <p>{mcp}</p>}
    {later && <p>{later}</p>}
    <p>{T.emptySaved}</p>
  </>
);

/** §1: a group heading in the model picker ("Codex", "Claude"); not focusable, the arrow keys skip it */
export const GroupLabel = ({ engine }: { engine: Engine }) => (
  <div className="menu-label" aria-hidden="true">{engineName(engine)}</div>
);

export type ClaudeRowState = keyof typeof T.claude.row;
/** §1: the Claude group's one row when its models can't be listed. "out" and "failed" act (sign in, download again);
 *  "downloading" is disabled and still reads. */
export const ClaudeStateRow = ({ state, onAct }: { state: ClaudeRowState; onAct: () => void }) => {
  const r = T.claude.row[state];
  const off = state === "downloading";
  return (
    <button className={state === "failed" ? "mi two bad" : "mi two"} type="button" role="menuitem" tabIndex={-1} disabled={off} onClick={onAct} data-claude={state}>
      <span className="txt">
        {r.title}
        <small>{r.note}</small>
      </span>
    </button>
  );
};
