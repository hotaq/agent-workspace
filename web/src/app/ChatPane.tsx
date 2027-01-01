// The chat screen (spec.md, direction "1 thread"). The state machine is in docs/stories/S4-chat-screen.md;
// queue and steer while Codex answers (S7, option B) in docs/stories/S7-queue-steer.md.
// Codex text is always rendered as React text, never as HTML.
import { Fragment, memo, useCallback, useEffect, useId, useLayoutEffect, useMemo, useRef, useState } from "react";
import { T } from "../copy/strings.ts";
import { DRAG, NO_DRAG } from "./titlebar.ts";
import { type Answer, type Api, type ErrorPayload, type PiecePayload, type BoxState, type QueuePart, type Seg, type HistoryTurn, type Opened, type DefaultFolder, type FolderSkipped, type SwitchOptions, type Switched, type Handoff, type SteerModes, STEER_DEFAULT, steerModes, NOT_SAVED, RESTARTED, MAX_TEXT_BYTES, QUEUE_SEQ, edited, emptyBox, putBack, queueLines, addPiece, answerParts, answerText, applyParts, endPart, joinBack, PIECE, COMPACTED, RULES_UNREAD, byteLength, errorCopy, restartingText, startingText, waitingText, STOPPING_HINT, STOPPING_LONG_MS, stoppingLongText } from "../features/chat/chat.ts";
import { ClaudeEmpty, ClosedCard, SignInCard, type SignInPhase, UpdateCard } from "../features/claude/ClaudeLook.tsx";
import { Mark } from "../ui/Brand.tsx";
import { EngineIcon, ErrGlyph } from "../ui/icons.tsx";
import { ReplyActions } from "../ui/Copy.tsx";
import { Markdown, plainText } from "../ui/markdown.tsx";
import { BotNote } from "../features/bots/BotsLook.tsx";
import { B } from "../copy/bots.ts";
import { type ActivityPayload, type Answer as CardAnswerHow, type Card, type ClosedPayload, type Granted, type LogHow, type LogLine, type MemRow, type Row, type TurnEnd, ACTIVITY, APPROVAL, APPROVAL_CLOSED, FOLDER_RESTARTED, addActivity, addCard, baseName, cardView, decisionOf, endSteps, grantedHow, logLine, ownWhy, refusedText, refusedWhy, stepView, tilde, type Step } from "../features/folder/folder.ts";
import { Fold } from "../features/folder/Fold.tsx";
import { Steps } from "../features/folder/Steps.tsx";
import { AskCard } from "../features/folder/AskCard.tsx";
import { ModelPicker } from "../features/model-picker/ModelPicker.tsx";
import { claudeModelId, type ClaudeStatus, claudeModelName, isOlderClaudeModel, providersFor } from "../features/model-picker/providers.ts";
import { useModelPick } from "../features/model-picker/modelpick.ts";
import { type CommandName, type Enter, type NoteWhy, type Where, menuOpen, onEnter, parseSlash, rowOf } from "../features/chat/slash.ts";
import { SlashMenu, slashId, slashListId } from "../features/chat/SlashMenu.tsx";
import { type CompactResult, compactChat } from "../features/chat/compact.ts";
import { CONTEXT, ContextRing, contextOf, type ContextUse } from "../features/chat/ContextRing.tsx";
import { AllChatsLine, type Kept, SUGGESTION, SuggestCard, type Suggestion, type SuggestionEnd } from "../features/memory/SuggestCard.tsx";
import { type Rule, RuleCard, type RuleDone, RuleResult } from "../features/rules/RuleCard.tsx";
import { R } from "../copy/rules.ts";
import { MemoryLine, type UndoResult } from "../features/memory/MemoryLine.tsx";
import { FolderChip, type FolderPick } from "../features/folder/FolderChip.tsx";
import { McpChip, useMcpServers } from "../features/folder/McpChip.tsx";
import { RuleLine } from "../features/rules/RulesLook.tsx";

export type Phase = "starting" | "start_error" | "ready" | "working";
/** `unsaved`: a saved turn opened again that has no answer (stopped, failed, or Codex stopped) */
type TurnState = "waiting" | "stream" | "done" | "stopped" | "error" | "unsaved";
export type Turn = {
  id: number;
  you: string;
  /** The answer so far, one part per Codex agent message (a new `item` starts a new paragraph), and your steers where you sent them */
  segs: Seg[];
  state: TurnState;
  /** Error kind, when `state` is "error" */
  kind?: string;
  /** `folder_refused`: which rule refused the folder */
  why?: string;
  /** The error's action was used (it shows once) */
  used?: boolean;
  sentAt: number;
  /** S36: this chat was told nothing of its bot's rules: the line under this turn says so */
  unruled?: boolean;
  /** S29: when it ended (done, stopped or failed), for the fold line's time */
  doneAt?: number;
  /** Codex was started again just before this turn (S8: it still remembers the chat) */
  restarted?: boolean;
  /** S10, a folder chat: its steps and the lines its cards left, in order */
  rows?: Row[];
  /** S10: its cards that wait for you, oldest first (the first one shows) */
  cards?: Card[];
  /** S10: Rust's number of its `chat_send`, once it ended: a step's end that comes after the turn's still shows */
  rustTurn?: number;
  /** S10: how it ended, for its steps (a step's end that comes later is closed the same way if it is not one) */
  end?: TurnEnd;
  /** S18 L4: the engine that answered it, set once the chat has used two (missing: the engine the chat is on now) */
  engine?: "codex" | "claude";
};

/** S18 L4: the divider the chat shows where it moved from one engine to the other. For Claude it has a link that shows what
 *  Claude got (`load` asks Rust each time it opens, so it is what the chat has now). */
function EngineDivider({ engine, load }: { engine: "codex" | "claude"; load: () => Promise<Handoff> }) {
  const [open, setOpen] = useState(false);
  const [got, setGot] = useState<Handoff | "failed" | null>(null);
  const region = useId();
  const toggle = () => {
    if (open) return setOpen(false);
    setOpen(true);
    setGot(null);
    load().then(setGot, () => setGot("failed"));
  };
  return (
    <>
      <div className="sw-div" role="separator">
        <span className="mid">
          <EngineIcon engine={engine} />
          <span>{T.switched.divider(engine === "claude" ? T.engine.claude : T.engine.codex)}</span>
          {engine === "claude" && <button className="sw-link" type="button" aria-expanded={open} aria-controls={region} onClick={toggle}>{open ? T.switched.hide : T.switched.show}</button>}
        </span>
      </div>
      {open && (
        <div className="sw-got" id={region} role="region" aria-label={T.switched.got}>
          {got === "failed" ? <p role="alert">{T.switched.gotFailed}</p> : got === null ? <p>…</p> : (
            <>
              <h5>{`${T.switched.got} · ${T.switched.gotSize(got.bytes)}`}</h5>
              <pre>{got.text}</pre>
            </>
          )}
        </div>
      )}
    </>
  );
}

/** S29: the turn with `rows`; a row that has just come is marked with how many answer parts came before it (it shows there), and the part
 *  being streamed ends at it, so the text that follows starts a new part */
function place(t: Turn, rows: Row[]): Turn {
  if (rows.every((r) => r.at !== undefined)) return { ...t, rows };
  const at = answerParts(t.segs).length;
  return { ...t, rows: rows.map((r) => (r.at === undefined ? { ...r, at } : r)), segs: endPart(t.segs) };
}

/** S10: a turn that ended: steps still running end as they stand, and its waiting cards close (Rust declined them) */
function wrapUp(t: Turn, how: TurnEnd, folder: string, done: Set<string>): Turn {
  const cards = t.cards ?? [];
  if (cards.length === 0 && !(t.rows ?? []).some((r) => r.row === "step" && r.state === "running")) return { ...t, end: how };
  for (const c of cards) done.add(c.nonce);
  return place({ ...t, end: how, cards: [] }, [...endSteps(t.rows ?? [], how), ...cards.map((c) => logLine(c, how === "stopped" ? "stopped" : "ended", folder))]);
}

/** A saved chat's turns as the screen shows them (S8): steers where they were sent, then the answer */
export function fromHistory(turns: HistoryTurn[]): Turn[] {
  return turns.map((h, i) => {
    let key = 0;
    const segs: Seg[] = h.items.flatMap((it): Seg[] =>
      it.kind === "steer" ? [{ kind: "steer", key: -++key, text: it.text, pending: false }] : it.kind === "answer" ? [{ kind: "answer", item: `h${i}-${key}`, text: it.text }] : [],
    );
    const answered = segs.some((g) => g.kind === "answer");
    // S10: a saved folder chat's steps, read as their live ends were (Tester 7)
    let parts = 0; // S29: each step is marked with the answer parts before it
    const read = h.items.reduce<Row[]>((r, it) => {
      if (it.kind === "answer" && it.text !== "") parts++;
      return it.kind === "step" ? addActivity(r, { ...it.step, turn: i + 1 }).map((x) => (x.at === undefined ? { ...x, at: parts } : x)) : r;
    }, []);
    // a step Codex never ended (its turn was interrupted or failed) ends as the turn did, as it would have live (Tester #80)
    const rows = endSteps(read, h.status === "completed" ? "done" : h.status === "failed" ? "failed" : "stopped");
    return { id: i + 1, you: h.items.find((it) => it.kind === "user")?.text ?? "", segs, state: answered ? "done" : "unsaved", sentAt: 0, ...(rows.length > 0 && { rows }) };
  });
}

/** What the chat list (S8) learns from one chat. Handlers call these; none of them reads which chat is open. */
export type PaneHooks = {
  /** Its folder changed after opening or refoldering. */
  onFolder?: (folder: string | null) => void;
  /** Its phase changed (the list shows ■ Working while `working`) */
  onPhase?: (p: Phase) => void;
  /** A message waits for the chat to be ready (or no longer does): leaving the chat must not drop it */
  onWaiting?: (waiting: boolean) => void;
  /** New chat may replace this draft while it is setting up Claude. */
  onClaudeSetup?: (inProgress: boolean) => void;
  /** Stop was asked and Codex has not confirmed the turn ended yet (the list shows ■ Stopping) */
  onStopping?: (stopping: boolean) => void;
  /** An approval card waits for the owner (the bot's avatar says "Needs you") */
  onAsking?: (asking: boolean) => void;
  /** Idle with nothing about to send (no queue, no steer in flight): Codex may unload it while it is not open */
  onIdle?: (idle: boolean) => void;
  /** A turn, or the queued send after it, ended: `done` or an error (not Stop, not busy) */
  onEnding?: (kind: "done" | "error") => void;
  /** A message was sent */
  onSent?: (text: string) => void;
  /** Codex took a turn of this chat (a piece came, or it ended done, stopped or failed): Codex has saved the chat,
   *  so a new chat gets its row now (Security, #53 final round) */
  onSaved?: () => void;
  /** It goes away (the screen keeps a few chats only): what is in its box */
  onKeep?: (draft: string) => void;
  /** Whether it may go away now with nothing lost but its box text (kept by `onKeep`): idle, no queue, no steer
   *  waiting for its result, no text held to give back, and its last turn did not end in an error */
  onQuiet?: (quiet: boolean) => void;
  /** S18 L4: this chat moved to Claude (the list shows both logos) */
  onEngine?: (engine: "claude") => void;
  /** It could not be opened */
  onOpenError?: (kind: string) => void;
};

/** Follow mode is on within this distance of the end (spec 6) */
const FOLLOW_PX = 48;
/** Height of the stuck question bar before it was ever measured (one line, app.css .ask) */
const ASK_PX = 34;

const STEER_LABEL = T.steer;
const STEER_ICON = (
  <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 3v6.5a2.5 2.5 0 0 0 2.5 2.5H14M10.5 8.5L14 12l-3.5 3.5" fill="none" stroke="currentColor" strokeWidth="2" strokeLinecap="round" strokeLinejoin="round" /></svg>
);
const SEND_ICON = <svg viewBox="0 0 18 18" aria-hidden="true"><path d="M9 15V4M4 8.5L9 3.5l5 5" fill="none" stroke="currentColor" strokeWidth="2" /></svg>;
const STOP_ICON = <svg viewBox="0 0 18 18" aria-hidden="true"><rect x="5" y="5" width="8" height="8" rx="1.5" fill="currentColor" /></svg>;
/** Shown under the box when text came back into it (S7 spec 4) */
const NOTICE = T.notice;
type Notice = keyof typeof NOTICE | null;
/** S19, S25: the line for each way `/compact` ended (Rust kinds, see compact.ts); busy, not open and a folder chat (`unsupported`) leave the text in the box; the rest clear it */
const COMPACT_NOTICE: Record<Exclude<CompactResult, { ok: true }>["kind"], keyof typeof NOTICE> = { busy: "compact_busy", not_open: "compact_not_open", unsupported: "compact_claude", rpc: "compact_failed", turn_failed: "compact_failed", compaction_not_started: "compact_failed", stopped: "compact_stopped", compact_empty: "compact_empty", timeout: "compact_failed", failed: "compact_failed" };
const COMPACT_KEEPS = new Set(["busy", "not_open", "unsupported"]);
/** S25: the line for each reason Claude's Enter sends nothing (slash.ts `NoteWhy`) */
const SLASH_NOTICE: Record<NoteWhy, keyof typeof NOTICE> = { other: "slash_claude", folder: "compact_claude", args: "compact_args" };
const COMPACT_ROLE: Partial<Record<keyof typeof NOTICE, "alert" | "status">> = { compact_failed: "alert", compact_stopped: "alert", compact_busy: "status", compact_not_open: "status", compact_empty: "status", compact_args: "status", claude_signed_out: "alert" };

const STATUS: Record<Phase, string> = T.status;

/**
 * One chat (S4 + S7). `api` is scoped to this chat: `chat_start` opens it (a new chat, or a saved one, whose saved turns
 * come back), and every command and piece is this chat's only. `active`: it is the chat on screen; only focus and keys
 * read it. `opening`: the name of a saved chat while it opens; `draft`: the box text it had when it last went away.
 */
/** `released`: the chat list let this hidden, idle chat go in Codex (chat_release): Rust dropped its suggestions (S11) */
type ClaudeStartError = "full" | "failed" | null;
/** `chat_send` errors after which a saved Claude chat can't go on (any other error: send again in the same chat) */
const CLAUDE_OVER = ["context_lost", "closed", "missing", "not_ours", "bad_model", "unsafe"];
/** After a Stop from the `still_answering` box: how often the open is tried again, and for how long */
const REOPEN_STEP_MS = 250;
const REOPEN_MS = 10_000;
type ClaudeSetupCommand = "claude_download" | "claude_sign_in";
/** S37: Claude's program may not be on this Mac (`failed`: a download that did not finish, or Rust could not tell) */
const NO_CLAUDE: (ClaudeStatus | null)[] = ["not_downloaded", "downloading", "failed"];
const asHome = (a: unknown) => (a && typeof a === "object" ? (a as DefaultFolder) : null);

export function ChatPane({ api, claude: claudePane = false, active = true, opening, draft = "", toolbar, hooks, onMemory, keepListFocus = false, released = false, allowClaude = false, claudeStatus: propClaudeStatus, onClaudeStatus, onRefreshClaude, head, bot, defaultHome, onOpenRules }: { /** S35: this is a Default chat; `path`: Default's own folder, when the bot list has it */ defaultHome?: { path?: string }; /** S33: a bot chat's title row, in the app name's place */ head?: React.ReactNode; /** S33: the chat's bot, when it is not Default */ bot?: { name: string; folder?: string; ownFolder?: string }; allowClaude?: boolean; claudeStatus?: ClaudeStatus | null; onClaudeStatus?: (s: ClaudeStatus) => void; onRefreshClaude?: (force?: boolean) => void; claude?: boolean; api: Api; active?: boolean; opening?: string; draft?: string; toolbar?: React.ReactNode; hooks?: PaneHooks; onMemory?: (folder: string | null) => void; /** S36: the bot's rules (its settings page) */ onOpenRules?: () => void; keepListFocus?: boolean; released?: boolean }) {
  const [claudeModel, setClaudeModel] = useState<string | null>(null);
  /** A Claude chat. The list says so (`claudePane`) before `chat_open` names a saved one's model */
  const claude = claudePane || claudeModel !== null;
  const [claudeClosed, setClaudeClosed] = useState(false);
  const [localClaudeStatus, setLocalClaudeStatus] = useState<ClaudeStatus | null>(null);
  const claudeStatus = propClaudeStatus !== undefined ? propClaudeStatus : localClaudeStatus;
  const setClaudeStatus = (s: ClaudeStatus) => {
    if (onClaudeStatus) onClaudeStatus(s);
    else setLocalClaudeStatus(s);
  };
  /** For a reply that comes after the render that sent it */
  const claudeStatusNow = useRef(claudeStatus);
  claudeStatusNow.current = claudeStatus;
  const [claudeStartError, setClaudeStartError] = useState<ClaudeStartError>(null);
  /** Going back to Codex failed (the empty Claude chat stays): what to say */
  const [backError, setBackError] = useState<string | null>(null);
  /** S18 L4: what Rust says about moving this Codex chat to Claude, and why a move failed (shown under the turns) */
  const [switchInfo, setSwitchInfo] = useState<SwitchOptions | null>(null);
  const [switchError, setSwitchError] = useState<string | null>(null);
  /** S24: what Rust says a message sent while a turn runs does, per engine; a chat reads its own engine's (never "is it Claude") */
  const [steerOf, setSteerOf] = useState<SteerModes>(STEER_DEFAULT);
  useEffect(() => {
    let off = false;
    api.invoke<SteerModes>("chat_capabilities").then((m) => { const ok = steerModes(m); if (!off && ok) setSteerOf(ok); }, () => {});
    return () => { off = true; };
  }, [api]);
  const steerMode = steerOf[claude ? "claude" : "codex"];
  const canQueue = steerMode !== "unavailable";
  const canSteer = steerMode === "midturn";
  const STOP_ONLY = [T.hint.working[0], ""]; // until Rust has said what this engine can do: only Esc is promised
  /** A move to Claude picked while Codex answers: it runs when the reply ends */
  const switchWait = useRef<{ id: string; name: string } | null>(null);
  /** The card in an unready Claude chat: the sign-in card, or (S37, "update") the download card in its place */
  const [signIn, setSignInPhase] = useState<SignInPhase | "update" | null>(null);
  const claudeSetup = useRef<ClaudeSetupCommand | "canceling" | null>(null);
  const cancelClaudeSignIn = () => {
    if (claudeSetup.current !== "claude_sign_in") return;
    claudeSetup.current = "canceling";
    void api.invoke("claude_cancel_sign_in").catch(() => {});
  };
  const [phase, setPhaseState] = useState<Phase>("starting");
  const [startKind, setStartKind] = useState("internal");
  const [startPath, setStartPath] = useState<string | undefined>();
  /** S10: why a saved folder chat's folder was refused when it opened */
  const [startWhy, setStartWhy] = useState<string | undefined>();
  const [slowOpen, setSlowOpen] = useState(false);
  const [turns, setTurns] = useState<Turn[]>([]);
  const [text, setText] = useState(draft);
  /** The one message sent while Codex still starts (or the chat opens): shown as your message, waiting; it goes to Codex
   *  once the chat is ready, or comes back to the box if starting failed. Never in `turns` until it is sent, so the
   *  saved turns of an opening chat still load. Per pane (and `api` is scoped to its chat), so it can't reach another chat. */
  const [pending, setPendingState] = useState<{ text: string; at: number } | null>(null);
  const pendingRef = useRef<{ text: string; at: number } | null>(null);
  const setPending = (p: { text: string; at: number } | null) => {
    pendingRef.current = p;
    setPendingState(p);
    hooksRef.current?.onWaiting?.(p !== null);
  };
  const uid = useId(); // the window keeps several chats: ids must differ
  const [busy, setBusy] = useState(false);
  const [follow, setFollow] = useState(true);
  const [now, setNow] = useState(() => Date.now());
  const [startedAt, setStartedAt] = useState(() => Date.now());
  /** When Stop was asked for the running turn; null when none waits for Codex to confirm */
  const [stopAt, setStopAt] = useState<number | null>(null);
  /** The turn whose question scrolled out of view above the text you read (it sticks under the header) */
  const [reading, setReading] = useState<number | null>(null);
  /** The one queued message (S7): sent by itself after `done`; back in the box after any other ending */
  const [queue, setQueueState] = useState<string | null>(null);
  const [notice, setNotice] = useState<Notice>(null);
  /** S19: Esc closed the "/" menu for this text (it opens again once the box is empty); the row the arrow keys are on */
  const [slashOff, setSlashOff] = useState(false);
  const [slashAt, setSlashAt] = useState(0);
  const compacting = useRef(false);
  /** S19 spec 4: from Enter on /compact until Rust answers. `running` shows "Compacting the context…"; `marked` = Codex already said it compacted (the divider is drawn), the command still runs */
  const [compactState, setCompactState] = useState<null | "running" | "marked">(null);
  /** Said by the status line to screen readers ("Queued") */
  const [said, setSaid] = useState("");
  /** S10: the chat's folder (its real path; null: text only), known once the chat started or opened */
  const [folder, setFolder] = useState<string | null>(null);
  const [folderKnown, setFolderKnown] = useState(false);
  /** The folder the chip's menu offers: the chat's, or the last one it had */
  const [knownFolder, setKnownFolder] = useState<string | null>(null);
  const [folderErr, setFolderErr] = useState<string | null>(null);
  /** S33: the bot's folder was refused when the chat was made, and why: the chat has none */
  const [skipped, setSkippedState] = useState<FolderSkipped | null>(null);
  const skippedRef = useRef(skipped);
  const setSkipped = (why: FolderSkipped | null) => {
    skippedRef.current = why;
    setSkippedState(why);
  };
  /** S35: the bot's own folder, as a new chat of this pane named it */
  const [madeOwn, setMadeOwn] = useState<string | null>(null);
  /** S35: what Rust says of Default's own folder; undefined: not asked yet; null: it has none here */
  const [dflt, setDfltState] = useState<DefaultFolder | null | undefined>(undefined);
  const dfltRef = useRef(dflt);
  const setDflt = (a: DefaultFolder | null) => {
    dfltRef.current = a;
    setDfltState(a);
  };
  /** S35: the owner chose "No folder" in this new Default chat */
  const [noHome, setNoHomeState] = useState(false);
  const noHomeRef = useRef(false);
  const setNoHome = (no: boolean) => {
    noHomeRef.current = no;
    setNoHomeState(no);
  };
  const [refolding, setRefolding] = useState(false);
  /** Changes when the folder process restarts, a turn ends, or an MCP card closes. */
  const [mcpTick, setMcpTick] = useState(0);
  const refoldingRef = useRef(false);
  // while Codex starts again for this chat (Send again after a timeout) the chip stays as it was until the new status comes
  const mcp = useMcpServers(api, folder !== null && (phase === "ready" || phase === "working") && !refolding ? folder : null, mcpTick, folder !== null && phase === "starting" && !refolding);
  // S35: the bot's own folder, and Default before its first message
  const newChat = opening === undefined && turns.length === 0;
  const ownPath = (defaultHome ? defaultHome.path ?? dflt?.path : bot?.ownFolder) ?? madeOwn;
  const isOwn = (f: string | null) => f !== null && (f === ownPath || f === madeOwn);
  // S35: a Default chat in a folder of Thoth/Bots that is not its own gets no servers (`owners_servers`), so no line says it does
  const serversLine = !!defaultHome && (isOwn(folder) || folder === null || !/\/thoth\/bots(\/|$)/i.test(folder));
  const askHome = !!defaultHome && newChat && folderKnown && folder === null && !noHome && !skipped && phase === "ready" && !refolding;
  useEffect(() => {
    if (!askHome) return;
    let gone = false;
    api.invoke("default_folder", { engine: claude ? "claude" : "codex" }).then(
      (a) => !gone && setDflt(asHome(a)),
      () => !gone && setDflt(null),
    );
    return () => { gone = true; };
  }, [api, askHome, claude]); // eslint-disable-line react-hooks/exhaustive-deps -- setDflt only writes
  /** The chat has no folder yet and its first message will take Default's own */
  const waitsHome = !!defaultHome && newChat && folderKnown && folder === null && !noHome && !skipped && !!dflt && !dflt.skipped;
  const notUsed = folder !== null ? null : skipped ?? (defaultHome && newChat && !noHome ? dflt?.skipped : null) ?? null;
  /** Default's new chat before `default_folder` answers: the screen does not call it text only, nor offer a chip that says No folder */
  const homeUnknown = !!defaultHome && newChat && folder === null && !noHome && !skipped && dflt === undefined && (phase === "starting" || phase === "ready");
  /** How the empty chat names where it works */
  const workIn = folder !== null ? (isOwn(folder) ? tilde(folder) : baseName(folder)) : !waitsHome ? null : dflt?.path ? tilde(dflt.path) : T.folder.own.place;
  const later = waitsHome && !dflt?.path ? T.folder.own.later : undefined;
  /** S10: the folder dialog is open (Rust's; one at a time) */
  const choosing = useRef(false);
  const openingRef = useRef(opening);
  openingRef.current = opening;

  // Refs hold what event handlers must read right away (before React renders again)
  const phaseRef = useRef<Phase>("starting");
  const currentRef = useRef<number | null>(null); // the running turn
  const nextId = useRef(0);
  const stopping = useRef(false);
  const starting = useRef(false);
  const startSeq = useRef(0);
  const closing = useRef(false);
  /** The pane went away (unmounted): a folder dialog that comes back after it changes nothing (S10 PR 4) */
  const unmounted = useRef(false);
  const lastEnded = useRef(0); // Rust turn number of the last chat_send that ended: its late pieces (and older) are dropped
  const gotPiece = useRef(false); // the running turn has shown text
  const resendAfterStart = useRef<string | null>(null);
  const retryText = useRef<string | null>(null); // the running turn's text, when an error's "send again" sent it
  const followRef = useRef(true);
  const box = useRef<HTMLTextAreaElement>(null);
  const main = useRef<HTMLElement>(null);
  const startAction = useRef<HTMLButtonElement>(null);
  const askHeight = useRef(ASK_PX);
  const queueRef = useRef<string | null>(null);
  /** The queued text by the turn each line came from (the strip shows them joined): each goes back under its turn */
  const queueParts = useRef<QueuePart[]>([]);
  /** Steers sent and not settled yet, by key: the turn they joined and their text */
  const steers = useRef(new Map<number, { id: number; text: string }>());
  const nextSteer = useRef(0);
  /** How the last turn ended: a queued message waits for `done` and for that turn's steers to settle */
  const ended = useRef<{ id: number; done: boolean } | null>(null);
  const queuedSend = useRef<number | null>(null); // the turn the queue sent
  const queuedFrom = useRef<QueuePart[]>([]); // what the queue sent, by turn
  /** Rust's turn number of each chat_send: Rust counts every chat_send, so does the screen (synced from results) */
  const rustTurns = useRef(0);
  const currentRust = useRef(0);
  /** Steers refused with `stopping` while their turn still runs: they go back with the queue when the turn ends */
  const held = useRef<{ id: number; texts: Map<number, string> } | null>(null);
  /** Turns that ended without `done` (or after Stop), by turn: each one's queue and steers go back in the box once
   *  all of its steers settled, in a fixed order (steers in the order sent, then the queue), whatever order results
   *  came. Kept per turn, so a later turn that ends first never overwrites an earlier one's text. */
  const back = useRef(new Map<number, { texts: Map<number, string>; queue: QueuePart[] }>());

  const hooksRef = useRef(hooks);
  hooksRef.current = hooks;
  const activeRef = useRef(active);
  activeRef.current = active;
  /** The next send follows a Codex that stopped: Rust starts it again and resumes the chat first */
  const restartNext = useRef(false);
  /** S10: cards answered or closed, by nonce (one-shot: never shown again) */
  const cardsDone = useRef(new Set<string>());
  /** Cards you answered that Rust had closed first: why it closed them */
  const closedWhy = useRef(new Map<string, ClosedPayload["reason"]>());
  /** Focus was in a card you answered, or that Rust closed: it goes to the next card, or the box */
  const refocus = useRef(false);
  /** S11: notes Codex suggested that wait for you, in the order they came, and the lines answered ones left */
  const [sugs, setSugs] = useState<Suggestion[]>([]);
  const sugsRef = useRef(sugs);
  sugsRef.current = sugs;
  const [sugLines, setSugLines] = useState<SugLine[]>([]);
  /** S13: how much of the model's context the chat has used, once Codex has said (none: no ring) */
  const [context, setContext] = useState<ContextUse | null>(null);
  /** S13: the lowest turn whose report is still taken: an older turn's report that comes late, or one from before the
   *  chat was let go, never replaces what a newer turn said (Tester, #97) */
  const contextFrom = useRef(0);
  /** S25: the ring is Claude's too (Rust sends `chat://context` for both engines); a chat that moves to the other engine starts with none, so one engine's number never sits on the other's */
  useEffect(() => { setContext(null); }, [claude]);
  /** S14: the model and thinking effort: the list Codex gave, this chat's pick, and what its thread runs on */
  const modelPick = useModelPick(api, pending === null && (phase === "ready" || phase === "working"), phase === "working", active, folder, claude ? "claude" : "codex", claude ? claudeModelId(claudeModel) ?? claudeModel : null);
  /** S11: suggestion ids answered or gone (one-shot: never shown again) */
  const sugsDone = useRef(new Set<string>());
  const releasedRef = useRef(released);
  releasedRef.current = released;
  /** S11: the last Rust turn when the chat was let go: a suggestion from it or before is stale (Rust dropped it) */
  const staleUpTo = useRef(0);
  /** The running turn showed a step (Codex took the turn) */
  const tookTurn = useRef(false);
  const folderRef = useRef<string | null>(null);
  const showFolder = (f: string | null) => {
    folderRef.current = f;
    setFolder(f);
    hooksRef.current?.onFolder?.(f);
    setFolderKnown(true);
    if (f !== null) setKnownFolder(f);
  };
  const setPhase = (p: Phase) => {
    if (phaseRef.current !== p) hooksRef.current?.onPhase?.(p);
    phaseRef.current = p;
    setPhaseState(p);
  };
  const setQueueParts = (parts: QueuePart[]) => {
    queueParts.current = parts;
    queueRef.current = parts.length === 0 ? null : parts.map((x) => x.text).join("\n");
    setQueueState(queueRef.current);
  };
  const clearQueue = () => setQueueParts([]);
  /** Text joins the queue, in front or at the end, marked with the turn it came from */
  const addToQueue = (add: QueuePart[], front = false) =>
    setQueueParts(front ? queueLines(add, queueParts.current) : queueLines(queueParts.current, add));
  /** The box and the text put back into it, read right away by handlers (results can come before React renders) */
  const boxState = useRef<BoxState>(draft === "" ? emptyBox : { ...emptyBox, text: draft });
  const backSeq = useRef(0);
  const setBoxState = (b: BoxState) => {
    boxState.current = b;
    setText(b.text);
  };
  /** The box was sent, steered or queued: empty, and nothing counts as put back any more */
  const clearBox = () => setBoxState(emptyBox);
  /** The only way text comes back into the box: by (turn, `seq`) (spec 4, `putBack` in chat.ts). Within a turn: its
   *  own message (`seq` 0), then its steers by the order you sent them (`seq` = the steer key), then its queue lines. */
  const backToBox = (back: string, turn: number, seq: number) => setBoxState(putBack(boxState.current, back, turn, seq));
  const queueToBox = (parts: QueuePart[]) => {
    for (const x of parts) backToBox(x.text, x.turn, QUEUE_SEQ + ++backSeq.current); // each under the turn it came from
  };
  const updateTurn = (id: number, change: (t: Turn) => Turn | null) =>
    setTurns((ts) =>
      ts.flatMap((t) => {
        if (t.id !== id) return [t];
        const n = change(t);
        // S29: the time a turn ended, for the fold line ("5 steps · 12s")
        return n === null ? [] : [n.state !== t.state && (n.state === "done" || n.state === "stopped" || n.state === "error") ? { ...n, doneAt: n.doneAt ?? Date.now() } : n];
      }),
    );

  const inFlight = (id: number) => [...steers.current.values()].some((s) => s.id === id);
  /** Puts ended turns' steers and queues back in the box. A turn waits while one of its steers is in flight; the
   *  others go back at once. `backToBox` places each turn's text by turn number, so the box reads oldest turn
   *  first, then what you typed, whatever order the results came in. */
  const flushBack = () => {
    let queued = false;
    for (const id of [...back.current.keys()]) {
      if (inFlight(id)) continue;
      const b = back.current.get(id)!;
      back.current.delete(id);
      for (const [key, t] of b.texts) backToBox(t, id, key); // each steer by the order you sent it
      queueToBox(b.queue); // after this turn's steers, or under an older turn
      queued ||= b.queue.length > 0;
    }
    if (queued) setNotice("queue_back");
  };

  /** After `done`, once no steer of that turn is in flight: send the queued message as the next turn */
  const flushQueue = () => {
    const q = queueRef.current;
    const last = ended.current;
    if (q === null || !last?.done || phaseRef.current !== "ready" || switchWait.current !== null) return; // a move to Claude waits: the queue goes back in the box then
    if (inFlight(last.id)) return;
    const parts = queueParts.current;
    clearQueue();
    if (send(q, false, false, true)) queuedFrom.current = parts;
    else queueToBox(parts);
  };

  const accountCheck = useRef(0);
  const signedOutDuringSend = useRef<number | null>(null);
  const showStartError = (e: Pick<ErrorPayload, "kind" | "path" | "why">) => {
    if (closing.current || unmounted.current) return;
    setStartKind(e?.kind ?? "internal");
    setStartPath(e?.path);
    setStartWhy(typeof e?.why === "string" ? e.why : undefined);
    setPhase("start_error");
    hooksRef.current?.onOpenError?.(e?.kind ?? "internal");
  };

  const checkAccount = () => {
    const check = ++accountCheck.current;
    api.invoke("chat_check_account").catch((e: ErrorPayload) => {
      if (check !== accountCheck.current || releasedRef.current) return;
      if (phaseRef.current === "ready") showStartError(e);
      // Stop can return not_sent after this reply. Keep the sign-in result for that send.
      else if (phaseRef.current === "working" && e?.kind === "not_signed_in") signedOutDuringSend.current = currentRef.current;
    });
  };

  /** Until then, after a Stop from the `still_answering` box, a refused open is tried again: the stopped turn takes a moment to end */
  const reopenUntil = useRef(0);
  /** The page loaded again while this chat was answering, so its Stop is gone (Security L1): stop it, then open it */
  const stopThenOpen = () => {
    if (starting.current) return;
    starting.current = true;
    const mine = ++startSeq.current;
    api.invoke("chat_stop").then(
      () => {
        if (mine !== startSeq.current || unmounted.current || closing.current) return;
        starting.current = false;
        reopenUntil.current = Date.now() + REOPEN_MS;
        latest.current.start();
      },
      (e: ErrorPayload) => {
        if (mine !== startSeq.current || unmounted.current) return;
        starting.current = false;
        showStartError(e);
      },
    );
  };

  const start = () => {
    if (starting.current) return;
    starting.current = true;
    const mine = ++startSeq.current;
    ++accountCheck.current;
    const retrySignIn = phaseRef.current === "start_error" && startKind === "not_signed_in";
    setPhase("starting");
    setStartedAt(Date.now());
    setNow(Date.now());
    api.invoke<Opened | null>("chat_start", retrySignIn ? { retrySignIn: true } : undefined).then(
      (opened) => {
        if (mine !== startSeq.current || unmounted.current) return;
        const earlier = Array.isArray(opened?.earlier) ? opened!.earlier : [];
        if (opened && Array.isArray(opened.turns) && opened.turns.length + earlier.length > 0) {
          // S18 L4: a chat that moved shows its earlier talk first, each turn marked with the engine that answered it
          const saved = earlier.length === 0
            ? fromHistory(opened.turns)
            : [...earlier.map((e) => [e.engine, fromHistory(e.turns)] as const), [opened.engine ?? "codex", fromHistory(opened.turns)] as const]
              .flatMap(([engine, part]) => part.map((t) => ({ ...t, engine })))
              .map((t, i) => ({ ...t, id: i + 1 }));
          // the saved turns, unless this chat already shows turns (Codex was started again for it)
          setTurns((ts) => (ts.length > 0 ? ts : saved));
          nextId.current = Math.max(nextId.current, saved.length);
        }
        if (opened && typeof opened.lastTurn === "number" && opened.lastTurn > rustTurns.current) {
          rustTurns.current = lastEnded.current = opened.lastTurn; // Rust numbers this chat's sends on from here
        }
        showFolder(typeof opened?.folder === "string" ? opened.folder : null); // S10: a folder chat's folder
        if (opened?.folderSkipped) setSkipped(opened.folderSkipped);
        if (opened?.ownFolder && typeof opened.folder === "string") setMadeOwn(opened.folder);
        const isClaude = opened?.engine === "claude";
        if (isClaude) setClaudeModel((opened.model && claudeModelName(opened.model)) || opened.model || T.engine.claude);
        setPhase("ready");
        if (opened?.chat && !isClaude) checkAccount(); // Claude checks its sign-in at the first send
        const again = resendAfterStart.current;
        resendAfterStart.current = null;
        if (again !== null) send(again, false, true);
      },
      (e: ErrorPayload) => {
        if (mine !== startSeq.current || unmounted.current) return;
        if (e?.kind === "still_answering" && Date.now() < reopenUntil.current) {
          window.setTimeout(() => mine === startSeq.current && !unmounted.current && !closing.current && latest.current.start(), REOPEN_STEP_MS);
          return;
        }
        resendAfterStart.current = null;
        showStartError(e);
      },
    ).finally(() => {
      if (mine === startSeq.current) starting.current = false;
    });
  };

  const finish = (id: number, you: string, outcome: { parts: string[] } | { error: ErrorPayload }, turn: number | undefined) => {
    if (turn !== undefined) {
      lastEnded.current = Math.max(lastEnded.current, turn);
      rustTurns.current = Math.max(rustTurns.current, turn);
    }
    if (currentRef.current !== id) return;
    currentRef.current = null;
    const stopAsked = stopping.current;
    const failed = "error" in outcome && outcome.error?.kind !== "stopped";
    const how: TurnEnd = stopAsked || ("error" in outcome && !failed) ? "stopped" : failed ? "failed" : "done";
    const rustTurn = turn ?? currentRust.current;
    updateTurn(id, (t) => ({ ...wrapUp(t, how, baseName(folderRef.current ?? ""), cardsDone.current), rustTurn }));
    // the MCP servers are asked again after each turn: Codex may have been started again for it, and its cards closed
    // (Tester #80: the chip stayed as it was)
    setMcpTick((n) => n + 1);
    stopping.current = false;
    setStopAt(null);
    const update = (change: (t: Turn) => Turn | null) => updateTurn(id, change);
    const fromQueue = queuedSend.current === id;
    queuedSend.current = null;
    const heldTexts = held.current?.id === id ? held.current.texts : new Map<number, string>();
    held.current = null;
    /** Stop, timeout, a failed turn or a closed Codex: the queue is never sent by itself; it goes back in the box */
    const giveBack = () => {
      back.current.set(id, { texts: heldTexts, queue: queueParts.current });
      clearQueue();
      flushBack();
    };
    if ("parts" in outcome) {
      // S7: one part per agent message, in Rust's order; steers sit where Rust saw them, so the whole answer stays
      update((t) => ({ ...t, state: "done", segs: applyParts(t.segs, outcome.parts) }));
      hooksRef.current?.onSaved?.();
      hooksRef.current?.onEnding?.("done");
      // Stop was pressed but the answer finished first: the answer shows, but the Stop still holds the queue
      ended.current = { id, done: !stopAsked };
      setPhase("ready");
      if (stopAsked || heldTexts.size > 0) giveBack();
      else flushQueue();
      return;
    } else {
      const kind = outcome.error?.kind ?? "internal";
      if (kind === "closed" && closing.current) return; // we closed it ourselves
      ended.current = { id, done: false };
      if (kind === "stopped" || kind === "turn_failed") hooksRef.current?.onSaved?.(); // Codex had the turn
      if (kind !== "stopped" && kind !== "not_sent" && kind !== "busy") hooksRef.current?.onEnding?.("error");
      if (kind !== "busy") giveBack();
      else if (heldTexts.size > 0) {
        back.current.set(id, { texts: heldTexts, queue: [] }); // held steers go back; the queue keeps waiting
        flushBack();
      }
      if (claude && (kind === "claude_not_ready" || kind === "claude_max_chats" || kind === "claude_signed_out")) {
        // not sent: the message is back in the box, and the card says what to do first
        update(() => null);
        backToBox(you, id, 0);
        if (kind === "claude_max_chats") setClaudeStartError("full");
        else {
          signedOutByServer.current = kind === "claude_signed_out";
          // S37: an app update pins a new Claude, so a saved chat may lack only the program: download it, no sign-in
          // not known yet (null) or a failed download count as missing: "ready" or "signed_out" moves the card on by itself
          const missing = claudeStatusNow.current === null || NO_CLAUDE.includes(claudeStatusNow.current);
          showSignIn(kind === "claude_not_ready" && opening !== undefined && missing ? "update" : "ready");
        }
        // the sign-in stopped being good while the app said Ready: Rust now says signed out too, so the picker agrees, and the box says why
        if (kind === "claude_signed_out") {
          setClaudeStatus("signed_out");
          setNotice("claude_signed_out");
        }
        setPhase("ready");
        return;
      }
      // Claude had the message (it is in the saved chat). A failure after Stop: Claude was too slow, so Thoth closed it.
      // Any other error is Claude's too, never shown in Codex's words. `claude_start_failed`: Claude never got the message (it did not start)
      // I93: `folder_refused` is about the folder, not Claude: the card below says so
      if (claude && !["stopped", "not_sent", "busy", "text_too_long", "folder_refused"].includes(kind)) {
        const over = CLAUDE_OVER.includes(kind);
        if (over) setClaudeClosed(true);
        hooksRef.current?.onSaved?.();
        update((t) => ({ ...t, state: "error", kind: over ? "context_lost" : stopAsked ? "claude_stop_failed" : ["claude_start_failed", "claude_model_failed", "claude_refused"].includes(kind) ? kind : "claude_answer_failed", used: false }));
        setPhase("ready");
        return;
      }
      if (kind === "closed" && retryText.current !== null && !stopAsked && !gotPiece.current) {
        // "Send again" after a timeout, but Rust had closed Codex: start it again, then send the same text once.
        // Not after Stop, not once text came (the turn ends as usual), and the send after the start is a plain one.
        resendAfterStart.current = retryText.current;
        retryText.current = null;
        update(() => null);
        setPhase("ready");
        start();
        return;
      }
      // S8 table: a queued send that fails (any error but Stop and busy) gives its text back to this chat's box with
      // the S7 notice; the turn shows the error with no action (the text is already in the box)
      if (kind === "not_signed_in" && !fromQueue) {
        update(() => null);
        backToBox(you, id, 0);
        showStartError(outcome.error);
        return;
      }
      if (kind === "not_sent") {
        // Stop came before Codex got the message: nothing was sent and nothing is saved, so the turn goes and its
        // text goes back in the box (oldest first), never only on screen (Security and Tester, #53 round 2)
        update(() => null);
        if (fromQueue) {
          queueToBox(queuedFrom.current);
          setNotice("queue_back");
        } else backToBox(you, id, 0);
        if (signedOutDuringSend.current === id) showStartError({ kind: "not_signed_in" });
        else setPhase("ready");
        return;
      }
      const queuedBack = fromQueue && kind !== "stopped" && kind !== "busy";
      if (queuedBack) {
        queueToBox(queuedFrom.current);
        setNotice("queue_back");
      }
      if (kind === "process_died" || kind === "closed") {
        // S8 (decision 4): the message goes back in the box; the next send starts Codex again and resumes this chat
        if (!queuedBack) backToBox(you, id, 0);
        restartNext.current = true;
        update((t) => ({ ...t, state: "error", kind: "process_died", used: queuedBack }));
      } else if (kind === "stopped") update((t) => ({ ...t, state: "stopped" }));
      else if (kind === "busy") {
        update(() => null);
        if (fromQueue) addToQueue(queuedFrom.current, true); // the strip keeps waiting
        else {
          backToBox(you, id, 0); // your message is older than anything else of its turn
          setBusy(true);
        }
      } else {
        if (kind === "text_too_long" && boxState.current.text === "" && !queuedBack) backToBox(you, id, 0);
        update((t) => ({ ...t, state: "error", kind, why: outcome.error?.why, used: queuedBack }));
      }
    }
    setPhase("ready");
  };

  const send = (message: string, retry = false, restarted = false, queued = false) => {
    if (claudeClosed || refoldingRef.current || phaseRef.current !== "ready" || message.trim() === "" || byteLength(message) > MAX_TEXT_BYTES) return false;
    // S35: Default's first message goes into its own folder, which is made now
    if (defaultHome && openingRef.current === undefined && turnsRef.current.length === 0 && folderRef.current === null && !noHomeRef.current && !skippedRef.current && dfltRef.current !== null) {
      if (!dfltRef.current?.skipped) {
        void goHome(message);
        return true;
      }
      setSkipped(dfltRef.current.skipped); // it goes with no folder: this chat keeps saying why
    }
    const id = ++nextId.current;
    restarted ||= restartNext.current;
    restartNext.current = false;
    currentRef.current = id;
    currentRust.current = ++rustTurns.current;
    queuedSend.current = queued ? id : null;
    ended.current = null;
    stopping.current = false;
    setStopAt(null);
    setPhase("working");
    setBusy(false);
    setNotice(null);
    setSaid("");
    setClaudeStartError(null);
    gotPiece.current = false;
    tookTurn.current = false;
    retryText.current = retry ? message : null;
    setTurns((ts) => [...ts, { id, you: message, segs: [], state: "waiting", sentAt: Date.now(), restarted }]);
    setNow(Date.now());
    followRef.current = true;
    setFollow(true);
    if (activeRef.current && document.activeElement !== box.current) box.current?.focus(); // never left on Stop (spec 7)
    hooksRef.current?.onSent?.(message);
    api.invoke<Answer>("chat_send", { text: message }).then(
      (answer) => finish(id, message, { parts: answer.parts ?? [answer.text] }, answer.turn),
      (error: ErrorPayload) => finish(id, message, { error }, error?.turn),
    );
    return true;
  };

  /** S7 steer: adds the message to the running turn (Codex `turn/steer`); the block shows where the answer was */
  const steer = (message: string) => {
    const id = currentRef.current;
    if (phaseRef.current !== "working" || id === null || stopping.current) return false;
    if (message.trim() === "" || byteLength(message) > MAX_TEXT_BYTES) return false;
    const key = ++nextSteer.current;
    steers.current.set(key, { id, text: message });
    setNotice(null);
    setSaid("");
    updateTurn(id, (t) => ({ ...t, segs: [...t.segs, { kind: "steer", key, text: message, pending: true }] }));
    followRef.current = true;
    setFollow(true);
    // the turn it means: Rust refuses it (not_running) if another turn runs by the time it gets there
    api.invoke<{ turn: number; after: number }>("chat_steer", { text: message, turn: currentRust.current }).then(
      (r) => steered(key, null, r?.after),
      (e: ErrorPayload) => steered(key, e?.kind ?? "internal"),
    );
    return true;
  };

  const steered = (key: number, kind: string | null, after?: number) => {
    const s = steers.current.get(key);
    if (!s) return;
    steers.current.delete(key);
    if (kind === null) {
      updateTurn(s.id, (t) => {
        const segs = t.segs.map((g) => (g.kind === "steer" && g.key === key ? { ...g, pending: false, after } : g));
        // the turn already ended: put the block where Rust saw it among the final parts
        return { ...t, segs: t.state === "done" ? applyParts(segs, answerParts(segs)) : segs };
      });
    } else {
      updateTurn(s.id, (t) => ({ ...t, segs: t.segs.filter((g) => !(g.kind === "steer" && g.key === key)) }));
      const running = currentRef.current === s.id;
      const done = ended.current?.id === s.id && ended.current.done;
      const waiting = back.current.get(s.id);
      if (waiting) {
        waiting.texts.set(key, s.text); // goes back with that turn's queue, in order
      } else if (running && (kind === "stopping" || stopping.current)) {
        if (held.current?.id !== s.id) held.current = { id: s.id, texts: new Map() };
        held.current.texts.set(key, s.text); // Stop won; it goes back when the turn ends, before the queue
      } else if (kind === "not_running" && (running || done)) {
        // the turn was ending: the steer goes first in the queue and is sent as the next turn after `done`
        addToQueue([{ turn: s.id, text: s.text }], true);
      } else {
        // Stop won, the turn failed, or Codex refused it: back in the box, never dropped
        backToBox(s.text, s.id, key);
        if (kind !== "not_running" && kind !== "stopping" && (running || done)) setNotice(kind === "folder_refused" ? "steer_folder" : "steer_back");
      }
    }
    flushBack();
    flushQueue();
  };

  const stop = () => {
    if (phaseRef.current !== "working" || stopping.current) return; // one chat_stop per turn
    stopping.current = true;
    const at = Date.now();
    setStopAt(at);
    setNow(at);
    // names the turn: Rust keeps a Stop that comes in before its send (the two commands run on different threads)
    api.invoke("chat_stop", { turn: currentRust.current }).catch(() => {});
    endAllSuggestions("dismissed"); // S11: Rust drops them on Stop
  };

  /** S13: Codex's report of the context a turn uses, when it comes (Rust sends it with the turn's number) */
  const onContext = (p: unknown) => {
    const turn = (p as { turn?: unknown } | null)?.turn;
    if (typeof turn !== "number" || !Number.isSafeInteger(turn) || turn < contextFrom.current) return;
    contextFrom.current = turn; // the same turn may report again; an older one never takes over
    setContext(contextOf(p)); // numbers that are not counts, or no window: no ring
  };

  /** S19: Codex compacted the context: a line where it happened (the running turn, else the turn it came after) and no
   *  ring until Codex reports the new count. Live only: nothing is kept, so a chat opened again shows none. */
  const compactKey = useRef(0);
  const onCompacted = (p: unknown) => {
    const turn = (p as { turn?: unknown } | null)?.turn;
    if (typeof turn !== "number" || !Number.isSafeInteger(turn) || turn < contextFrom.current) return;
    const seg: Seg = { kind: "compact", key: ++compactKey.current, text: "" };
    const id = runningFor(turn);
    setTurns((ts) => {
      const at = id !== null ? ts.findIndex((t) => t.id === id) : ts.some((t) => t.rustTurn === turn) ? ts.findIndex((t) => t.rustTurn === turn) : ts.length - 1;
      return ts.map((t, i) => (i === at ? { ...t, segs: [...t.segs, seg] } : t));
    });
    setContext(null);
    setCompactState((c) => (c === "running" ? "marked" : c)); // the divider takes the pending line's place
  };

  /** S11: a note Codex suggested (after its turn's answer): a card once its turn has ended here */
  const onSuggestion = (p: Suggestion) => {
    if (typeof p?.suggestionId !== "string" || typeof p.text !== "string" || typeof p.turn !== "number") return;
    if (sugsDone.current.has(p.suggestionId) || sugsRef.current.some((x) => x.suggestionId === p.suggestionId)) return;
    // the chat was let go in Codex, or it is from a turn before that: Rust dropped it already (Tester #94, 5; FLOW 6)
    if (releasedRef.current || p.turn <= staleUpTo.current) return;
    setSugs((xs) => [...xs, p]);
  };
  /** S11: a card ended: it leaves its line; focus goes to the next card's Dismiss, or the box, if it was in the card */
  const endSuggestion = (p: Suggestion, how: SuggestionEnd, kept?: Kept, rule?: RuleDone) => {
    // S36: a screen reader hears the saved rule from the status that is always there; focus does not move for it
    if (how === "saved" && rule && "text" in rule.view) setSaid(`${R.chat.done[rule.view.kind as "added" | "replaced"]} “${rule.view.text}”`);
    if (sugsDone.current.has(p.suggestionId)) {
      // a save that was in flight when the card went (Stop, the chat let go) won: the line says what really happened
      if (how === "saved" && rule) setSugLines((ls) => ls.map((l) => (l.id === p.suggestionId ? { ...l, how, rule } : l)));
      else if (how === "saved") setSugLines((ls) => ls.map((l) => (l.id === p.suggestionId ? { ...l, how, ...(p.model ? { memId: kept?.id, text: kept?.text ?? p.text } : {}) } : l)));
      return;
    }
    sugsDone.current.add(p.suggestionId);
    if (how === "dismissed") api.invoke("memory_suggestion_dismiss", { suggestionId: p.suggestionId }).catch(() => {});
    const at = document.activeElement;
    if (at instanceof HTMLElement && at.closest(".ask-card, .rule-line.ask-line") !== null) refocus.current = true;
    setSugs((xs) => xs.filter((x) => x.suggestionId !== p.suggestionId));
    setSugLines((ls) => [...ls, { id: p.suggestionId, turn: p.turn, how, ...(p.rule ? { rule: rule ?? null } : p.model ? { model: true, text: kept?.text ?? p.text, memId: kept?.id } : {}) }]);
  };
  /** S28: Undo of a saved line (a tool call's or an All-chats card's): Thoth takes the memory out of its own store; nothing goes to the model (Security I61).
   *  `gone`: removed (or it was already gone). `edited`: you changed it since it was saved, so the line asks first. */
  const undoMemory = async (row: MemRow, confirmed: boolean): Promise<UndoResult> => {
    if (row.memId === undefined) return "failed";
    const markGone = () => {
      setTurns((ts) => ts.map((t) => (t.rows?.some((r) => r.row === "mem" && r.id === row.id) ? { ...t, rows: t.rows.map((r) => (r.row === "mem" && r.id === row.id ? { ...r, gone: true } : r)) } : t)));
      setSugLines((ls) => ls.map((l) => (`sug-${l.id}` === row.id ? { ...l, gone: true } : l)));
    };
    try {
      const done = await api.invoke<boolean>("memory_undo", { folder: row.scope === "all" ? null : folderRef.current, id: row.memId, confirmed });
      if (!done) return "edited";
      markGone();
      return "gone";
    } catch (e) {
      if ((e as ErrorPayload | undefined)?.kind !== "memory_not_found") return "failed";
      markGone();
      return "gone";
    }
  };
  const endAllSuggestions = (how: SuggestionEnd) => {
    const waiting = sugsRef.current.filter((x) => !sugsDone.current.has(x.suggestionId));
    if (waiting.length === 0) return;
    for (const x of waiting) sugsDone.current.add(x.suggestionId);
    setSugs([]);
    setSugLines((ls) => [...ls, ...waiting.map((x) => ({ id: x.suggestionId, turn: x.turn, how, ...(x.rule ? { rule: null } : {}) }))]);
  };
  // S11: let go in Codex (hidden and idle): its cards closed there, so they close here too and never come back
  useEffect(() => {
    if (!released) return;
    staleUpTo.current = Math.max(staleUpTo.current, ...turnsRef.current.map((t) => t.rustTurn ?? 0));
    // S13: the ring goes too; the chat shows none until a new turn of it reports, and reports of the turns so far are dropped
    contextFrom.current = Math.max(contextFrom.current, staleUpTo.current + 1, rustTurns.current + 1); // the same on every release until a turn runs (Tester, #97 round 2)
    setContext(null);
    endAllSuggestions("gone");
  }, [released]); // eslint-disable-line react-hooks/exhaustive-deps -- once each time it is let go

  const onPiece = (p: PiecePayload) => {
    const id = currentRef.current;
    if (id === null || p.turn <= lastEnded.current) return; // late pieces after their turn ended
    if (!gotPiece.current) hooksRef.current?.onSaved?.();
    gotPiece.current = true;
    if (p.turn > currentRust.current) currentRust.current = rustTurns.current = p.turn; // Rust's number wins
    setTurns((ts) =>
      ts.map((t) => {
        if (t.id !== id || (t.state !== "waiting" && t.state !== "stream")) return t;
        return { ...t, state: "stream", segs: addPiece(t.segs, p.item, p.text) };
      }),
    );
  };

  /** The running turn's screen id for an event of Rust turn `turn` (as `onPiece`), or null: late, after its end */
  const runningFor = (turn: number) => {
    const id = currentRef.current;
    if (id === null || typeof turn !== "number" || turn <= lastEnded.current) return null;
    if (turn > currentRust.current) currentRust.current = rustTurns.current = turn;
    if (!gotPiece.current && !tookTurn.current) hooksRef.current?.onSaved?.(); // Codex has the turn
    tookTurn.current = true;
    return id;
  };

  /** S10: a step of the running turn started, printed or ended */
  const onActivity = (a: ActivityPayload) => {
    const id = runningFor(a.turn);
    if (id !== null) return updateTurn(id, (t) => place(t, addActivity(t.rows ?? [], a)));
    // a step's end that came after its turn's end (the two take different paths from Rust): it still shows, as it
    // ended (exit code, output) (Tester, #76). Only ends: a start or output after the turn's end adds nothing.
    if (typeof a?.turn !== "number" || a.phase !== "completed") return;
    setTurns((ts) => ts.map((t) => (t.rustTurn === a.turn && t.end ? place(t, endSteps(addActivity(t.rows ?? [], a), t.end)) : t)));
  };

  /** S10: Codex asks to go outside the folder: a card in the running turn */
  const onCard = (c: Card) => {
    const id = runningFor(c?.turn);
    if (id !== null) updateTurn(id, (t) => ({ ...t, cards: addCard(t.cards ?? [], c, cardsDone.current) }));
  };

  /** S10: Rust closed a card (timeout, Stop, the turn ended, the chat or app closed): it leaves its line */
  const onCardClosed = (p: ClosedPayload) => {
    if (typeof p?.nonce !== "string") return;
    if (cardsDone.current.has(p.nonce)) {
      closedWhy.current.set(p.nonce, p.reason); // you answered it, but Rust had closed it first
      // an MCP card whose close came after its turn ended: ask for the servers again (Tester #80)
      if (turnsRef.current.some((t) => t.rows?.some((r) => r.row === "log" && r.id === `card-${p.nonce}` && r.kind === "mcp"))) setMcpTick((n) => n + 1);
      // its line said "Codex went on" before Rust said why (its turn ended first, or Rust said it no longer waited):
      // the reason wins (Lead's ruling, #76)
      const id = `card-${p.nonce}`;
      const late = (r: Row): r is LogLine => r.row === "log" && r.id === id && r.how === "ended" && !r.pending;
      setTurns((ts) => ts.map((t) => (t.rows?.some(late) ? { ...t, rows: t.rows.map((r) => (late(r) ? { ...r, how: p.reason } : r)) } : t)));
      return;
    }
    cardsDone.current.add(p.nonce);
    if (turnsRef.current.some((t) => t.cards?.some((x) => x.nonce === p.nonce && x.kind === "mcp"))) setMcpTick((n) => n + 1);
    // focus was in the card that waits (the one shown): it goes to the next card, or the box (Tester, #76)
    const at = document.activeElement;
    // only when it is the card shown: one waiting behind it closing leaves focus where it is (Tester #76 follow-up)
    const shown = waitingCard()?.card.nonce === p.nonce;
    if (shown && at instanceof HTMLElement && main.current?.contains(at) && at.closest(".ask-card") !== null) refocus.current = true;
    const name = baseName(folderRef.current ?? "");
    setTurns((ts) =>
      ts.map((t) => {
        const c = t.cards?.find((x) => x.nonce === p.nonce);
        return c ? place({ ...t, cards: t.cards!.filter((x) => x !== c) }, [...(t.rows ?? []), logLine(c, p.reason, name)]) : t;
      }),
    );
  };

  /** S10: your answer to a card, taken once; the card turns into its line at once, which says what came of it once
   *  Rust answers (Lead's ruling, #76). If Rust had closed it already (not_waiting), the line says why instead. */
  const answerCard = (turnId: number, c: Card, how: CardAnswerHow) => {
    if (cardsDone.current.has(c.nonce)) return;
    cardsDone.current.add(c.nonce);
    const at = document.activeElement;
    refocus.current = at instanceof HTMLElement && at.closest(".ask-card") !== null;
    const name = baseName(folderRef.current ?? "");
    const line = logLine(c, how, name, true);
    updateTurn(turnId, (t) => place({ ...t, cards: (t.cards ?? []).filter((x) => x.nonce !== c.nonce) }, [...(t.rows ?? []), line]));
    api.invoke<{ granted?: Granted | null } | null>("chat_approve", { turn: c.turn, nonce: c.nonce, decision: decisionOf(how) }).then(
      // Rust checks the files again before it grants them: the line says what it granted (Tester, #76)
      (r) => setLine(turnId, line.id, grantedHow(how, r?.granted)),
      () => setLine(turnId, line.id, closedWhy.current.get(c.nonce) ?? "ended"), // why may come after: onCardClosed
    ).finally(() => c.kind === "mcp" && setMcpTick((n) => n + 1));
  };
  /** The line a card left in turn `turnId` says `how` now (no longer pending) */
  const setLine = (turnId: number, id: string, how: LogHow) =>
    updateTurn(turnId, (t) => ({ ...t, rows: (t.rows ?? []).map((r) => (r.row === "log" && r.id === id ? { ...r, how, pending: false } : r)) }));

  /** The card that waits in the running turn (the first one), with its turn */
  const waitingCard = (): { id: number; card: Card } | null => {
    const id = currentRef.current;
    const t = id === null ? undefined : turnsRef.current.find((x) => x.id === id);
    const card = t?.cards?.[0];
    return card && id !== null ? { id, card } : null;
  };

  /** S10, owner pick: a message sent while a card waits declines it and goes to Codex as the reason (a steer) */
  const replyDecline = (message: string) => {
    const w = waitingCard();
    if (!w || stopping.current || message.trim() === "" || byteLength(message) > MAX_TEXT_BYTES) return false;
    answerCard(w.id, w.card, "reply");
    return steer(message);
  };

  /** Esc in the chat: declines the waiting card; else dismisses the suggestion card, through its own Dismiss (which
   *  does nothing while a save is in flight; the box keeps its text); else Stop. Whether it did anything. */
  const escape = () => {
    const w = phaseRef.current === "working" ? waitingCard() : undefined;
    if (w) answerCard(w.id, w.card, "declined");
    else if (main.current?.querySelector(".ask-card[data-kind=memo]")) main.current.querySelector<HTMLButtonElement>(".ask-card[data-kind=memo] .ask-btns button")?.click();
    else if (phaseRef.current === "working") stop();
    else return false;
    return true;
  };

  /** S35: a chat in Default's own folder takes the place of this one, then the waiting message goes. When the folder
   *  cannot be made or used nothing is sent: the message is back in the box, with the reason. */
  const goHome = async (message: string) => {
    refoldingRef.current = true;
    setRefolding(true);
    setFolderErr(null);
    setPending({ text: message, at: Date.now() });
    setNow(Date.now());
    const giveBack = () => {
      setPending(null);
      backToBox(message, nextId.current + 1, 0);
    };
    try {
      const home = dfltRef.current ?? asHome(await api.invoke("default_folder", { engine: claude ? "claude" : "codex" }).catch(() => null));
      if (unmounted.current || closing.current) return;
      setDflt(home);
      if (!home) return; // no folder of its own here: the message goes as it is
      if (home.skipped) {
        giveBack();
        return setSkipped(home.skipped);
      }
      const model = claude ? claudeModelId(claudeModel) : undefined;
      const r = await api.invoke<{ folder: string | null }>("chat_refolder", { own: true, ...(model ? { model } : {}) });
      if (unmounted.current) return;
      ++accountCheck.current;
      setMadeOwn(r?.folder ?? null);
      showFolder(r?.folder ?? null);
      if (!model) checkAccount();
    } catch (e) {
      if (unmounted.current || closing.current) return;
      giveBack();
      const error = e as ErrorPayload;
      if (error?.kind === "bot_folder" || error?.kind === "folder_refused") setSkipped(error);
      else setFolderErr(errorCopy(error?.kind ?? "internal").title);
    } finally {
      refoldingRef.current = false;
      setRefolding(false);
    }
  };

  /** S10: the chip's pick in a new chat with no message yet: a new chat in that folder (Rust checks it, rule 3);
   *  the old one is let go only once the new one is made, so a refused folder changes nothing */
  const pickFolder = (pick: Exclude<FolderPick, "own">) => {
    if (!canRefold()) return;
    const go = (path: string | null) => {
      if (!canRefold()) return; // again after the dialog: a message, another pick or an open may have come meanwhile (Security, #76)
      if (folderKnown && path === folderRef.current && phaseRef.current === "ready") return setFolderErr(null);
      refoldingRef.current = true;
      setRefolding(true);
      setFolderErr(null);
      const before = phaseRef.current;
      setPhase("starting");
      // S17: a Claude chat moves the same way (Rust lets the empty one go and makes a Claude chat in the folder)
      const model = claude ? claudeModelId(claudeModel) : undefined;
      api.invoke<{ folder: string | null }>("chat_refolder", { folder: path, ...(model ? { model } : {}) }).then(
        (r) => {
          ++accountCheck.current;
          showFolder(r?.folder ?? null);
          setSkipped(null);
          setPhase("ready");
          if (!model) checkAccount();
        },
        (e: ErrorPayload) => {
          if (closing.current) return;
          setFolderErr(path === null ? errorCopy(e?.kind ?? "internal").title : refusedText(path, e, model ? "claude" : "codex", folderRef.current));
          setPhase(before);
          if (before === "ready" && !model) checkAccount();
        },
      ).finally(() => {
        refoldingRef.current = false;
        setRefolding(false);
      });
    };
    if (pick === null || typeof pick === "object") return go(pick === null ? null : pick.path);
    // Rust shows the native dialog and checks the pick (rule 3) before it comes back; cancelled: null. One dialog at
    // a time; no other pick while it is open (Security, #76)
    choosing.current = true;
    api.invoke<string | null>("chat_choose_folder").then(
      (path) => {
        choosing.current = false;
        // the pane went away while the dialog was open: no new chat for it (it would be made and never let go)
        if (typeof path === "string" && !unmounted.current && !closing.current) go(path);
      },
      (e: ErrorPayload) => {
        choosing.current = false;
        if (!closing.current && !unmounted.current) setFolderErr(e?.path ? refusedText(e.path, e, "codex", folderRef.current) : errorCopy(e?.kind ?? "internal").title);
      },
    );
  };
  /** S35: Default's chip also offers its own folder ("own"): the chat then has none until its first message */
  const onPick = (pick: FolderPick) => {
    if (defaultHome && pick !== "choose") {
      if (!canRefold()) return;
      setSkipped(null);
      setNoHome(pick === null);
    }
    if (pick !== "own") pickFolder(pick);
    else if (folderRef.current !== null) pickFolder(null);
  };
  /** The chip may move the chat now: a new chat with no message, not opening, no move or dialog under way, and ready
   *  (or Codex failed to start). Read from refs: it is checked again when the dialog comes back. */
  const canRefold = () =>
    !refoldingRef.current && !choosing.current && openingRef.current === undefined && turnsRef.current.length === 0 && pendingRef.current === null && (phaseRef.current === "ready" || phaseRef.current === "start_error");

  // The handlers above change with each render; the listeners below call the latest one
  const latest = useRef({ onPiece, onActivity, onCard, onCardClosed, onSuggestion, onContext, onCompacted, endSuggestion, undoMemory, start, stop, escape, answer: answerCard, pin: () => {} });
  latest.current = { onPiece, onActivity, onCard, onCardClosed, onSuggestion, onContext, onCompacted, endSuggestion, undoMemory, start, stop, escape, answer: answerCard, pin: () => {} };
  const turnsRef = useRef(turns);
  turnsRef.current = turns;

  useEffect(() => {
    let unlisten: (() => void) | undefined;
    let gone = false;
    unmounted.current = false;
    const begin = () => !gone && latest.current.start();
    api.listen<PiecePayload>(PIECE, (e) => latest.current.onPiece(e.payload)).then(
      (off) => (gone ? off() : ((unlisten = off), begin())),
      begin, // without pieces the answer still shows when the turn ends
    );
    // S10: a folder chat's steps and cards (a text-only chat gets none)
    const offs: (() => void)[] = [];
    const on = <P,>(event: string, f: (p: P) => void) =>
      api.listen<P>(event, (e) => f(e.payload)).then((off) => (gone ? off() : offs.push(off)), () => {});
    on<ActivityPayload>(ACTIVITY, (p) => latest.current.onActivity(p));
    on<Card>(APPROVAL, (p) => latest.current.onCard(p));
    on<ClosedPayload>(APPROVAL_CLOSED, (p) => latest.current.onCardClosed(p));
    on<{ chat: string }>(FOLDER_RESTARTED, () => {
      setMcpTick((n) => n + 1);
      modelPick.retry(); // Codex started again: a model list that failed is asked again (S14)
    });
    on<Suggestion>(SUGGESTION, (p) => latest.current.onSuggestion(p)); // S11
    on<unknown>(CONTEXT, (p) => latest.current.onContext(p)); // S13: as Codex reports it during a turn
    on<unknown>(COMPACTED, (p) => latest.current.onCompacted(p)); // S19
    // S36: it comes while a message or a Compact runs, so it belongs under the last turn (live only, like the compact line)
    on(RULES_UNREAD, () => setTurns((ts) => ts.map((t, i) => (i === ts.length - 1 ? { ...t, unruled: true } : t))));
    const keep = boxState;
    const onHide = () => {
      closing.current = true;
      api.invoke("chat_close").catch(() => {});
    };
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape" && !e.isComposing && !e.defaultPrevented && activeRef.current && latest.current.escape()) {
        e.preventDefault(); // a waiting card is declined; else a suggestion dismissed; else Stop
      }
    };
    window.addEventListener("pagehide", onHide);
    window.addEventListener("keydown", onKey);
    return () => {
      gone = true;
      unmounted.current = true;
      cancelClaudeSignIn();
      unlisten?.();
      offs.forEach((off) => off());
      hooksRef.current?.onKeep?.(joinBack(pendingRef.current?.text ?? "", keep.current.text, "\n")); // a message still waiting is kept too
      window.removeEventListener("pagehide", onHide);
      window.removeEventListener("keydown", onKey);
    };
  }, [api]);

  // Focus moves (spec 7)
  const prevPhase = useRef<Phase>("starting");
  useEffect(() => {
    const before = prevPhase.current;
    prevPhase.current = phase;
    if (!activeRef.current) return; // focus moves only in the chat on screen
    // never out of another text field, such as the list's search field while the chat starts (Tester, #61)
    const at = document.activeElement;
    if (keepListFocus && at?.closest("nav.chats, .chats-of")) return; // .chats-of: the header's Chats panel (S33)
    const elsewhere = at instanceof HTMLInputElement || (at instanceof HTMLTextAreaElement && at !== box.current);
    if (elsewhere && (phase === "start_error" || before === "starting")) return;
    // a new start error in the same box (a Stop that failed) takes the focused button with it: back to Try again
    if (phase === "start_error" && (before !== "start_error" || at === document.body)) startAction.current?.focus();
    else if (phase === "ready" && before === "starting") box.current?.focus();
    else if (phase === "ready" && before === "working") {
      const at = document.activeElement;
      if (!at || at === document.body) box.current?.focus(); // it was on Stop, which is gone now
    }
  }, [phase, startKind]);

  // Tell the list whether this chat may be dropped (after every render: steers and held text live in refs, and
  // every change to them also changes what is drawn)
  const quietSaid = useRef<boolean | null>(null);
  const idleSaid = useRef<boolean | null>(null);
  const stoppingSaid = useRef(false);
  useEffect(() => {
    // `pending` of this render: a message that waited is still unsent in the render that turns ready
    // a Claude chat is also kept while its box holds a draft or its sign-in card is up
    const idle = ((phase === "ready" && pending === null) || phase === "start_error") && !(claude && (boxState.current.text !== "" || signIn !== null));
    const quiet = idle && queueRef.current === null && steers.current.size === 0 && back.current.size === 0 && held.current === null && turns.at(-1)?.state !== "error";
    if (quiet !== quietSaid.current) {
      quietSaid.current = quiet;
      hooksRef.current?.onQuiet?.(quiet);
    }
    const free = idle && queueRef.current === null && steers.current.size === 0;
    if (free !== idleSaid.current) {
      idleSaid.current = free;
      hooksRef.current?.onIdle?.(free);
    }
    const halting = phase === "working" && stopAt !== null;
    if (halting !== stoppingSaid.current) {
      stoppingSaid.current = halting;
      hooksRef.current?.onStopping?.(halting);
    }
  });

  // Opened (made the chat on screen): focus goes to the box
  const wasActive = useRef(active);
  useEffect(() => {
    const listKeepsFocus = keepListFocus && document.activeElement?.closest("nav.chats, .chats-of");
    if (active && !wasActive.current && !listKeepsFocus && (phaseRef.current === "ready" || phaseRef.current === "working")) box.current?.focus();
    wasActive.current = active;
  }, [active]);

  // "Opening “…”…" shows only when opening takes longer than 300 ms
  useEffect(() => {
    if (phase !== "starting" || !opening) return setSlowOpen(false);
    const timer = setTimeout(() => setSlowOpen(true), 300);
    return () => clearTimeout(timer);
  }, [phase, opening]);

  // The waiting line and the starting line count seconds
  const counting = phase === "starting" || stopAt !== null || turns.some((t) => t.state === "waiting" || (t.state === "stream" && (t.rows?.length ?? 0) > 0));
  useEffect(() => {
    if (!counting) return;
    const timer = setInterval(() => setNow(Date.now()), 1000);
    return () => clearInterval(timer);
  }, [counting]);

  // The turn you read: the last one whose question starts above the top of the view.
  // Its question sticks under the header only while all of the question is out of view, its answer goes on below
  // the bar (so the next question is never under it), and no button (copy, an error's action) is under it.
  const findReading = () => {
    const m = main.current;
    if (!m) return;
    const bar = m.parentElement?.querySelector(".ask")?.getBoundingClientRect().height;
    if (bar) askHeight.current = bar;
    const top = m.getBoundingClientRect().top;
    const under = top + askHeight.current;
    let id: number | null = null;
    for (const q of m.querySelectorAll<HTMLElement>(".you[data-turn]")) {
      const r = q.getBoundingClientRect();
      if (r.top >= top) break;
      const answer = q.nextElementSibling;
      const covers = (e: Element) => {
        const b = e.getBoundingClientRect();
        return b.bottom > top && b.top < under;
      };
      // never over something you need to see whole: a button, or a steer you sent (S7: a question too)
      const free = !!answer && answer.getBoundingClientRect().bottom > under && ![...m.querySelectorAll("button, .steer")].some(covers);
      id = r.bottom <= top && free ? Number(q.dataset.turn) : null;
    }
    setReading(id);
  };

  // Follow mode: pinned to the bottom while on; never pulls you down once you scrolled up (spec 6).
  // New text, a resized window and a taller text box all keep the bottom in view.
  const pin = () => {
    const m = main.current;
    if (m && followRef.current) m.scrollTop = m.scrollHeight;
    findReading();
  };
  latest.current.pin = pin;
  useLayoutEffect(pin, [turns, sugs, sugLines, pending, signIn, claudeStartError]); // S11: a card or its line came under the last answer
  // S10: you answered a card while focus was in it: focus goes to the next card's Decline, or to the box
  useEffect(() => {
    if (!refocus.current) return;
    refocus.current = false;
    const next = main.current?.querySelector<HTMLButtonElement>(".ask-card .ask-btns button, .rule-line.ask-line button");
    (next ?? box.current)?.focus();
  }, [turns, sugs]);
  useEffect(() => {
    const onResize = () => latest.current.pin();
    window.addEventListener("resize", onResize);
    return () => window.removeEventListener("resize", onResize);
  }, []);
  const onScroll = () => {
    const m = main.current!;
    const near = m.scrollHeight - m.scrollTop - m.clientHeight <= FOLLOW_PX;
    followRef.current = near;
    setFollow(near);
    findReading();
  };
  const jump = () => {
    const m = main.current!;
    followRef.current = true;
    setFollow(true);
    m.scrollTop = m.scrollHeight;
  };

  // The text box grows with its text up to its max height, then scrolls. It is fitted again when its width changes
  // (the context ring comes or goes, a button changes, the window is resized): a draft that fitted on one line must
  // not be cut off when the line gets shorter (Tester, #97)
  const fit = useCallback(() => {
    const el = box.current;
    if (!el) return;
    el.style.height = "auto";
    const max = parseFloat(getComputedStyle(el).maxHeight) || Infinity;
    el.style.height = `${Math.min(el.scrollHeight, max)}px`;
    el.style.overflowY = el.scrollHeight > max ? "auto" : "hidden";
    latest.current.pin();
  }, []);
  useLayoutEffect(fit, [text, fit]);
  useEffect(() => {
    const el = box.current;
    if (!el || typeof ResizeObserver === "undefined") return;
    let width = el.clientWidth;
    const watch = new ResizeObserver(() => {
      if (el.clientWidth === width) return; // its own height changing is not a reason to fit again
      width = el.clientWidth;
      fit();
    });
    watch.observe(el);
    return () => watch.disconnect();
  }, [fit]);

  // A checked link from an answer (markdown.tsx) opens in the browser; if that fails nothing else happens (no navigation)
  const openLink = useCallback((url: string) => void api.invoke("plugin:opener|open_url", { url }).catch(() => {}), [api]);

  const act = useCallback((t: Turn) => {
    if (t.used || phaseRef.current !== "ready") return;
    const action = errorCopy(t.kind ?? "internal").action;
    if (action === "none") return;
    setTurns((ts) => ts.map((x) => (x.id === t.id ? { ...x, used: true } : x)));
    if (action === "start") latest.current.start();
    else send(t.you, true); // eslint-disable-line -- send reads refs only
  }, []); // eslint-disable-line react-hooks/exhaustive-deps

  const onAnswer = useCallback((id: number, c: Card, how: CardAnswerHow) => latest.current.answer(id, c, how), []);
  // S11: one card at a time in the whole chat, the oldest first, with how many wait after it (Tester #94, 1); the lines
  // by turn are worked out once per change, so a streamed piece does not give the old turns new lists (Tester #94, perf)
  const top = sugs[0];
  const linesOf = useMemo(() => {
    const m = new Map<number, SugLine[]>();
    for (const l of sugLines) m.set(l.turn, [...(m.get(l.turn) ?? []), l]);
    return m;
  }, [sugLines]);
  const onSaveSuggestion = useCallback((p: Suggestion, text?: string) => api.invoke("memory_suggestion_save", text === undefined ? { suggestionId: p.suggestionId } : { suggestionId: p.suggestionId, text }), [api]);
  const onEndSuggestion = useCallback((p: Suggestion, how: SuggestionEnd, kept?: Kept, rule?: RuleDone) => latest.current.endSuggestion(p, how, kept, rule), []);
  const onSaveRule = useCallback((p: Suggestion, cmd: string, text?: string) => api.invoke<Rule>(cmd, text === undefined ? { suggestionId: p.suggestionId } : { suggestionId: p.suggestionId, text }), [api]);
  const onUndoRule = useCallback((args: { id: string; text: string; old?: string }) => api.invoke("rule_undo", args), [api]);
  const openRules = useRef(onOpenRules);
  openRules.current = onOpenRules;
  const onRules = useCallback(() => openRules.current?.(), []);
  const onUndoMemory = useCallback((row: MemRow, confirmed: boolean) => latest.current.undoMemory(row, confirmed), []);
  const onOpenMemory = useCallback(() => onMemory?.(null), [onMemory]);
  const refreshClaude = () => {
    if (claudeSetup.current) return;
    if (onRefreshClaude) return onRefreshClaude(true);
    api.invoke<ClaudeStatus>("claude_status", { refresh: true }).then(
      (s) => { if (!unmounted.current && !claudeSetup.current) setClaudeStatus(s); },
      () => { if (!unmounted.current && !claudeSetup.current) setClaudeStatus("failed"); },
    );
  };

  const signedOutByServer = useRef(false);
  const showSignIn = (state: SignInPhase | "update" | null) => {
    setSignInPhase(state);
    hooksRef.current?.onClaudeSetup?.(state !== null);
  };
  // S37: Rust can't stop a download: Hide closes the card now, and the download goes on
  const hideClaudeDownload = () => {
    if (claudeSetup.current === "claude_download") claudeSetup.current = "canceling";
    showSignIn(null);
  };
  // S37: the download card goes once Claude is there (from here or another pane); signed out, the sign-in card takes over
  useEffect(() => {
    if (signIn === "update" && (claudeStatus === "ready" || claudeStatus === "signed_out")) showSignIn(claudeStatus === "ready" ? null : "ready");
  }, [signIn, claudeStatus]);

  const setupClaude = async (command: ClaudeSetupCommand) => {
    if (claudeSetup.current) return;
    claudeSetup.current = command;
    const login = command === "claude_sign_in";
    if (login) showSignIn("waiting");
    else setClaudeStatus("downloading");
    try {
      // a saved chat's `claude_not_ready` can also mean Claude isn't downloaded (a new app version pins a new one);
      // downloading it again is a no-op when it is there
      const got = login && opening !== undefined ? await api.invoke<ClaudeStatus>("claude_download") : undefined;
      if (unmounted.current) return;
      // Hide or Cancel pressed while it downloaded (Rust had no sign-in to cancel yet): no browser
      if ((claudeSetup.current as string) === "canceling") return showSignIn(null);
      // only Claude itself was missing and the sign-in is still good: no browser
      const status = got === "ready" && !signedOutByServer.current ? got : await api.invoke<ClaudeStatus>(command);
      if (unmounted.current) return;
      // Hide pressed on the download: it still ends here, and opens no card
      const dropped = !login && (claudeSetup.current as string) === "canceling";
      setClaudeStatus(status);
      if (login && status === "ready") setNotice((n) => (n === "claude_signed_out" ? null : n)); // signed in again: "sign in" is done
      if (login) showSignIn(status === "ready" || status === "signed_out" ? null : "failed");
      else if (status === "signed_out" && !dropped) showSignIn("ready");
    } catch (e) {
      if (unmounted.current) return;
      if (login) showSignIn((e as ErrorPayload)?.kind === "claude_keychain" ? "notKept" : "failed");
      else setClaudeStatus("failed");
    } finally {
      claudeSetup.current = null;
    }
  };

  /** A new chat takes Claude; an empty Claude chat takes another Claude model (`swap`: Rust makes the new chat and lets
   *  the empty one go in one call, so a failure leaves the chat as it was, with its error under the text) */
  const chooseClaude = async (id: string, name: string) => {
    const swap = claude;
    if (swap && (name === claudeModel || openingRef.current !== undefined || phaseRef.current !== "ready")) return;
    if (refoldingRef.current || currentRef.current !== null || pendingRef.current !== null || turnsRef.current.length > 0) return;
    if (!swap && openingRef.current !== undefined) return;
    const cancelledStart = !swap && starting.current;
    if (cancelledStart) {
      ++startSeq.current;
      starting.current = false;
      resendAfterStart.current = null;
    }
    refoldingRef.current = true;
    setRefolding(true);
    hooksRef.current?.onClaudeSetup?.(true);
    setClaudeStartError(null);
    setBackError(null);
    setFolderErr(null);
    try {
      // S35: a bot's own folder, had or refused, is asked for again (the other engine may hold it); Default's waits again
      const home = !!bot && (isOwn(folder) || (folder === null && skipped !== null));
      const waits = !!defaultHome && isOwn(folder);
      const made = await api.invoke<{ folder?: string; folderSkipped?: FolderSkipped } | undefined>("chat_new_claude", { model: id, ...(swap || (home && folder !== null) ? { swap: true } : {}), ...(home ? { ownFolder: true } : folder !== null && !waits ? { folder } : {}) });
      if (unmounted.current) return;
      ++accountCheck.current;
      rustTurns.current = lastEnded.current = 0;
      setClaudeModel(name);
      showFolder(home ? made?.folder ?? null : waits ? null : folder);
      if (home || defaultHome) setSkipped(made?.folderSkipped ?? null);
      setPhase("ready");
      requestAnimationFrame(() => box.current?.focus());
    } catch (e) {
      const kind = (e as ErrorPayload)?.kind;
      if (folder !== null && (kind === "folder_refused" || kind === "folder_in_use")) setFolderErr(refusedText(folder, e as ErrorPayload, "claude", folderRef.current));
      else if (swap) setBackError(errorCopy(kind ?? "internal").title); // the "full" card says "send again", which is not this
      else if (kind === "claude_max_chats") setClaudeStartError("full");
      else setClaudeStartError("failed");
      if (cancelledStart && !unmounted.current && !closing.current) start();
    } finally {
      refoldingRef.current = false;
      setRefolding(false);
      if (!unmounted.current) hooksRef.current?.onClaudeSetup?.(false);
    }
  };

  /** S16: an empty Claude chat goes back to Codex: Rust makes a new Codex chat in this pane and lets the empty Claude
   *  one go (no process, no saved row). A failure leaves the chat as it was, with its error under the text. */
  const chooseCodex = async () => {
    if (!claude || refoldingRef.current || currentRef.current !== null || starting.current || turnsRef.current.length || openingRef.current !== undefined || phaseRef.current !== "ready") return;
    refoldingRef.current = true;
    setRefolding(true);
    setBackError(null);
    try {
      const home = !!bot && (isOwn(folder) || (folder === null && skipped !== null));
      await api.invoke("chat_new_codex");
      if (unmounted.current) return;
      ++accountCheck.current;
      rustTurns.current = lastEnded.current = 0;
      setClaudeModel(null);
      setClaudeStartError(null);
      showSignIn(null);
      showFolder(null);
      if (home) {
        // S35: a second step: the text chat above let the Claude one go, so the bot's folder is free for this one
        try {
          const made = await api.invoke<{ folder?: string; folderSkipped?: FolderSkipped } | undefined>("chat_refolder", { own: true });
          if (unmounted.current) return;
          showFolder(made?.folder ?? null);
          setSkipped(made?.folderSkipped ?? null);
        } catch (e) {
          setFolderErr(errorCopy((e as ErrorPayload)?.kind ?? "internal").title);
        }
      } else if (defaultHome) setSkipped(null);
      setPhase("ready");
      checkAccount(); // the Codex chat checks its sign-in as a new one does
      requestAnimationFrame(() => box.current?.focus());
    } catch (e) {
      if (!unmounted.current) setBackError(errorCopy((e as ErrorPayload)?.kind ?? "internal").title);
    } finally {
      refoldingRef.current = false;
      setRefolding(false);
    }
  };

  /** S18 L4: ask Rust whether this Codex chat can move to Claude (the menu shows the answer before the tap) */
  const refreshSwitch = () => {
    if (claude || !allowClaude || turnsRef.current.length === 0 || (phaseRef.current !== "ready" && phaseRef.current !== "working")) return;
    void api.invoke<SwitchOptions>("chat_engine_options").then(
      (o) => {
        if (unmounted.current) return;
        setSwitchInfo(o);
        if (o.claude && claudeStatus === null) refreshClaude(); // the menu did not ask while Claude was shut: ask now that it is open
      },
      () => {},
    );
  };
  /** S18 L4 PR 3: what Claude was handed when this chat moved to it, for the divider's "Show what it got" */
  const loadHandoff = () => api.invoke<Handoff>("chat_handoff");
  /** S18 L4: this Codex chat takes Claude, once, from the model menu. Rust keeps the chat's id and lists; from the next
   *  message on, Claude answers. While Codex still answers, the move waits for the reply to end. */
  const runSwitch = async (id: string, name: string) => {
    if (refoldingRef.current) return;
    refoldingRef.current = true;
    setRefolding(true);
    setSwitchError(null);
    try {
      await api.invoke<Switched>("chat_engine_switch", { engine: "claude", model: id });
      if (unmounted.current) return;
      ++accountCheck.current;
      setTurns((ts) => ts.map((t) => (t.engine ? t : { ...t, engine: "codex" as const })));
      setClaudeModel(name);
      setSwitchInfo(null);
      hooksRef.current?.onEngine?.("claude");
      requestAnimationFrame(() => box.current?.focus());
    } catch (e) {
      const err = e as ErrorPayload;
      if (err?.kind === "engine_not_allowed") setSwitchInfo({ claude: false, why: err.why === "note_unlisted" ? err.why : "note", ...(err.note !== undefined && { note: err.note }), busy: false });
      setSwitchError(err?.why === "note_unlisted" ? T.model.lock.unlisted("Claude") : err?.kind === "engine_not_allowed" && err.note ? T.switched.note(err.note) : err?.kind === "busy" ? T.switched.busy : err?.kind === "switch_limit" ? T.switched.limit : T.switched.failed);
    } finally {
      refoldingRef.current = false;
      setRefolding(false);
      // what was queued for Codex goes back in the box: Claude has no queue
      if (queueRef.current !== null) {
        const parts = queueParts.current;
        clearQueue();
        queueToBox(parts);
      }
    }
  };
  const switchToClaude = (id: string, name: string) => {
    if (claude || switchWait.current !== null) return;
    if (phaseRef.current === "working") switchWait.current = { id, name };
    else if (phaseRef.current === "ready") void runSwitch(id, name);
  };
  useEffect(() => {
    const w = switchWait.current;
    if (w === null) return;
    if (phase === "ready") {
      switchWait.current = null;
      void runSwitch(w.id, w.name);
    } else if (phase === "start_error") switchWait.current = null;
  }, [phase]); // eslint-disable-line react-hooks/exhaustive-deps -- reads the latest handlers through refs
  // a Codex chat with talk in it asks Rust whether it can move to Claude when it is ready or ends a reply
  useEffect(() => {
    if (phase === "ready") refreshSwitch();
  }, [phase, turns.length, allowClaude, claude]); // eslint-disable-line react-hooks/exhaustive-deps -- reads the latest handlers through refs

  /** Which engines this chat may use, and why not (providers.ts): the picker only draws it */
  // S37: an older model keeps its row until a message goes out on another one (a failed change leaves the chat on it)
  const onModel = claudeModelId(claudeModel);
  const older = useRef<string | null>(null);
  if (isOlderClaudeModel(onModel)) older.current = onModel!;
  else if (claudeModel === null || turns.length > 0) older.current = null;
  const providers = providersFor({
    allowClaude,
    opening: opening !== undefined,
    turns: turns.length,
    folder: folder !== null,
    claude,
    claudeModel,
    claudeOlder: older.current,
    phase,
    pending: pending !== null,
    claudeStatus,
    refolding,
    switchInfo,
    onSwitchClaude: switchToClaude,
    onOpenCodex: refreshSwitch,
    names: { codex: T.engine.codex, claude: T.engine.claude },
    onChooseClaude: (id, name) => void chooseClaude(id, name),
    onChooseCodex: () => void chooseCodex(),
    onDownloadClaude: () => void setupClaude("claude_download"),
    onSignInClaude: () => showSignIn("ready"),
    onOpenClaude: refreshClaude,
  });
  const working = phase === "working";
  /** S37: an older model is a row of a started chat only while the chat is on it: picked, or the last message went out on it */
  const picking = modelPick.view?.kind === "live" ? modelPick.view : null;
  const claudeView = picking && { ...picking, models: picking.models.filter((m) => !isOlderClaudeModel(m.id) || m.id === picking.model.id || m.id === modelPick.inUse?.model) };
  const claudeShown = claudeModelName(modelPick.inUse?.model) ?? claudeModel;
  /** Stop was asked; until Codex confirms, nothing is sent, steered or queued in this chat (S8, Security #53) */
  const halting = working && stopAt !== null;
  const canType = !claudeClosed && !signIn && (phase === "ready" || phase === "starting" || working);
  const setupCard = signIn === "update"
    ? <UpdateCard status={claudeStatus} onDownload={() => void setupClaude("claude_download")} onHide={hideClaudeDownload} />
    : signIn && <SignInCard phase={signIn} onSignIn={() => void setupClaude("claude_sign_in")} onCancel={cancelClaudeSignIn} />;
  // S37: an app update pins a new Claude, so a saved chat says so in its header until it is here, card or no card
  const updateNeeded = signIn === "update" || (!signIn && claude && opening !== undefined && phase === "ready" && NO_CLAUDE.includes(claudeStatus));
  const tooLong = byteLength(text) > MAX_TEXT_BYTES;
  // while Codex starts one message may wait (`pending`); not while moving folders or restarting to resend
  const canSend = canType && !refolding && compactState === null && (phase === "ready" || (phase === "starting" && pending === null && resendAfterStart.current === null)) && text.trim() !== "" && !tooLong;
  const hasText = text.trim() !== "";
  // S19: the box's "/" commands. The menu shows only while the whole box is "/" + the start of a command (see slash.ts)
  const slash = parseSlash(text);
  const slashWhere: Where = { claude, folder: folder !== null, phase: phase === "ready" && !refolding && compactState === null ? "ready" : working || compactState !== null ? "busy" : phase === "starting" ? "starting" : "other" };
  const slashShown = canType && menuOpen(slash, slashOff);
  const slashIndex = Math.min(slashAt, Math.max(slash.matches.length - 1, 0));
  const slashActive = slashShown ? slash.matches[slashIndex] : null;
  useEffect(() => { if (text === "") setSlashOff(false); }, [text]);
  const compact = async () => {
    if (compacting.current) return;
    compacting.current = true;
    const ran = boxState.current.text;
    setNotice(null);
    clearBox(); // the command is used up at once (spec 4); a refusal puts it back below
    setCompactState("running");
    let r: CompactResult;
    try {
      r = await compactChat(api);
    } catch {
      r = { ok: false, kind: "failed" };
    }
    compacting.current = false;
    if (unmounted.current) return;
    setCompactState(null); // the pending line goes on any end; a done compaction keeps its divider
    if (r.ok) return;
    if (COMPACT_KEEPS.has(r.kind)) backToBox(ran, 0, 0); // busy, not open, Claude: nothing happened, the text is back (before what you typed meanwhile)
    setNotice(COMPACT_NOTICE[r.kind]);
  };
  const doSlash = (a: Enter) => {
    if (a.kind === "note") setNotice(SLASH_NOTICE[a.why]); // Claude: nothing is sent, the text stays
    else if (a.kind === "run") void compact();
  };
  /** True when the text is a command and so is NOT sent as a message (Enter, the send button, Tab). `viaMenu`: Enter or a click on the row, which runs the chosen row */
  const slashStop = (viaMenu: boolean) => {
    const a = onEnter(slash, viaMenu ? slashActive : null, slashWhere);
    if (a.kind === "send") return false;
    doSlash(a);
    return true;
  };
  const pickSlash = (name: CommandName) => {
    doSlash(onEnter(slash, name, slashWhere));
    box.current?.focus();
  };
  const sendFromBox = () => {
    if (slashStop(false)) return;
    if (compactState !== null) { // a message waits for the compaction like it waits for a reply: blocked, the text stays
      if (hasText) setNotice("compact_busy");
      return;
    }
    if (!canSend) return;
    if (phaseRef.current === "starting") {
      if (resendAfterStart.current !== null) return;
      setPending({ text, at: Date.now() });
      clearBox();
      setNow(Date.now());
    } else if (send(text)) clearBox();
  };
  // The waiting message goes once the chat is ready (after a folder move too); if starting failed it is back in the box
  useEffect(() => {
    const p = pendingRef.current;
    if (p === null) return;
    if (phase === "start_error") {
      setPending(null);
      backToBox(p.text, nextId.current + 1, 0);
    } else if (phase === "ready" && !refolding) {
      setPending(null);
      if (!send(p.text)) backToBox(p.text, nextId.current + 1, 0);
    }
  }, [phase, pending, refolding]); // eslint-disable-line react-hooks/exhaustive-deps -- reads the latest handlers through refs
  const steerFromBox = () => {
    if (slashStop(false)) return;
    if (!tooLong && steer(text)) clearBox();
  };
  /** Tab while an answer runs (Codex, and Claude when Rust says it can queue) and the box has text: the text joins the one queued message on a new line */
  const queueFromBox = () => {
    if (!canQueue || !working || halting || !hasText) return false;
    if (onEnter(slash, null, slashWhere).kind !== "send") return true; // S19: a command is never queued as a message
    const q = joinBack(queueRef.current ?? "", text, "\n");
    if (byteLength(q) > MAX_TEXT_BYTES) return false;
    addToQueue([{ turn: currentRef.current ?? nextId.current, text }]); // you queued it in the turn that runs
    clearBox();
    setNotice(null);
    setSaid(T.queuedSaid);
    return true;
  };
  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    const composing = e.nativeEvent.isComposing || e.keyCode === 229; // Enter or Tab that confirms Thai IME text
    if (e.key === "Tab") {
      // only while Codex answers and the box has text; otherwise (and Shift+Tab always) focus moves as usual.
      // While stopping it does nothing (as while working: focus stays).
      if (!e.shiftKey && !composing && (halting ? hasText : queueFromBox())) e.preventDefault();
      return;
    }
    if (slashShown && !composing && (e.key === "ArrowDown" || e.key === "ArrowUp")) {
      e.preventDefault();
      const n = slash.matches.length;
      setSlashAt((slashIndex + (e.key === "ArrowDown" ? 1 : n - 1)) % n);
      return;
    }
    if (slashShown && !composing && e.key === "Escape") {
      e.preventDefault(); // closes only the menu: the window's Esc (decline, Stop) skips a handled key; the text stays
      setSlashOff(true);
      return;
    }
    if (e.key !== "Enter" || e.shiftKey || composing) return;
    e.preventDefault();
    if (slashStop(true)) return;
    if (asking) replyFromBox();
    else if (working) { if (canSteer) steerFromBox(); }
    else sendFromBox();
  };
  const editQueue = () => {
    const q = queueRef.current;
    if (q === null) return;
    const parts = queueParts.current;
    clearQueue();
    queueToBox(parts);
    box.current?.focus();
  };
  const steerQueue = () => {
    const q = queueRef.current;
    // S10: while a card waits, the queued message declines it and goes to Codex as the reason, as the box's does (Tester, #76)
    if (q !== null && (waitingCard() ? replyDecline(q) : steer(q))) clearQueue();
  };
  const dropQueue = () => {
    clearQueue();
    box.current?.focus();
  };

  const startError = phase === "start_error" && (
    <ErrorBox kind={startKind} path={startPath} why={startWhy} claude={claude} canAct start opening={opening !== undefined} onAct={() => latest.current.start()} onStop={startKind === "still_answering" ? stopThenOpen : undefined} actionRef={startAction} />
  );
  const engineOf = (t: Turn): "codex" | "claude" => t.engine ?? (claude ? "claude" : "codex");
  const blank = turns.length === 0 && pending === null;
  const shown: Turn[] = pending === null ? turns : [...turns, { id: -1, you: pending.text, segs: [], state: "waiting", sentAt: pending.at }];
  /** S10: a card waits in the running turn */
  const asking = working && !halting && (turns.find((t) => t.id === currentRef.current)?.cards?.length ?? 0) > 0;
  useEffect(() => hooksRef.current?.onAsking?.(asking), [asking]);
  /** The queue strip's send: it declines a waiting card and goes as the reason (Tester #76 follow-up: not "Steer") */
  const queueAct = halting ? T.stopping : asking ? T.ask.sendDecline : STEER_LABEL;
  const replyFromBox = () => {
    if (slashStop(false)) return;
    if (!tooLong && replyDecline(text)) clearBox();
  };
  /** Decline gets focus when a card comes, unless you are typing in the box */
  const focusCard = active && !(typeof document !== "undefined" && document.activeElement === box.current && hasText);
  const folderName = baseName(folder ?? "");
  const modelName = (id: string) => claudeModelName(id) ?? modelPick.models?.find((m) => m.id === id)?.name ?? id;
  const steerHint = canQueue && working && hasText && !tooLong && !asking; // S7 risk 2: the one key hint the gray theme shows
  const asked = reading === null ? undefined : turns.find((t) => t.id === reading);

  return (
    <>
      {/* the window's top row (S9 overlay title bar): pressing it moves the window, a double click zooms it */}
      <header {...DRAG}>
        {toolbar}
        {head ?? <h1><Mark />{T.app}</h1>}
        <p className="status label" role="status" data-phase={updateNeeded ? "update" : asking ? "needs" : phase}>{claude || signIn ? "Claude" : "Codex"} · {updateNeeded ? T.claude.update.status : signIn ? T.claude.signIn.status : halting ? T.status.stopping : asking ? T.ask.status : STATUS[phase]}{said && <span className="sr"> · {said}</span>}</p>
        {asked && <div className="ask" aria-hidden="true" {...NO_DRAG}><p>{asked.you}</p></div>}
      </header>
      {/* the second click of a double click presses nothing on a card that took the first one's place */}
      <main ref={main} onScroll={onScroll} onClickCapture={(e) => { if (e.detail > 1 && (e.target as Element).closest(".ask-card button, .ask-line button")) e.stopPropagation(); }}>
        {blank ? (
          <div className="col blank">
            {phase === "starting" && !opening && (
              <>
                <h2>{T.startingTitle}</h2>
                <p>{startingText(now - startedAt)}</p>
              </>
            )}
            {phase === "starting" && opening !== undefined && slowOpen && <h2 className="opening" role="status">{T.openingChat(opening)}</h2>}
            {setupCard}
            {claudeStartError === "full" && <ClosedCard why="full" />}
            {claudeStartError === "failed" && <p role="alert">{T.claude.startFailed}</p>}
            {backError !== null && <p role="alert">{backError}</p>}
            {compactState === "running" && <p className="compacted" role="status"><span className="spin-s" aria-hidden="true" />{T.compacting}</p>}
            {!signIn && claude && (opening === undefined || phase === "ready") && <ClaudeEmpty folder={workIn} mcp={serversLine && workIn !== null ? T.folder.own.mcpClaude : undefined} later={later} unknown={homeUnknown} />}
            {!signIn && !claude && (phase === "ready" || working) && (
              <>
                <h2>{T.emptyTitle}</h2>
                {!homeUnknown && <p>{workIn !== null ? T.folder.emptyFolder(workIn) : T.emptyTextOnly}</p>}
                {serversLine && workIn !== null && <p>{later ? `${T.folder.own.mcp} ${later}` : T.folder.own.mcp}</p>}
                <p>{T.emptySaved}</p>
              </>
            )}
            {!signIn && startError}
          </div>
        ) : (
          <div className="col">
            {shown.map((t, i) => (
              <Fragment key={t.id}>
              {i > 0 && engineOf(t) !== engineOf(shown[i - 1]!) && <EngineDivider engine={engineOf(t)} load={loadHandoff} />}
              <TurnView claude={engineOf(t) === "claude"} turn={t} latest={i === shown.length - 1} now={t.state === "waiting" || (t.state === "stream" && (t.rows?.length ?? 0) > 0) ? now : 0} canAct={t.state === "error" && phase === "ready"} onAct={act} onOpen={openLink} folder={folderName} folderPath={folder} focusCard={focusCard} onAnswer={onAnswer}
                sug={top !== undefined && t.rustTurn === top.turn ? top : undefined} sugMore={top !== undefined && t.rustTurn === top.turn ? sugs.length - 1 : 0}
                sugFocus={top !== undefined && t.rustTurn === top.turn && focusCard && follow && (!top.rule || !hasText)}
                sugLines={t.rustTurn === undefined ? NONE : linesOf.get(t.rustTurn) ?? NONE} onSaveSuggestion={onSaveSuggestion} onEndSuggestion={onEndSuggestion} onUndoMemory={onUndoMemory} onOpenMemory={onMemory ? onOpenMemory : undefined} noFolder={folder === null} botName={bot?.name ?? "Default"} onSaveRule={onSaveRule} onUndoRule={onUndoRule} onOpenRules={onRules} />
              </Fragment>
            ))}
            {pending === null && turns.length > 0 && engineOf(turns.at(-1)!) !== (claude ? "claude" : "codex") && <EngineDivider engine={claude ? "claude" : "codex"} load={loadHandoff} />}
            {compactState === "running" && <p className="compacted" role="status"><span className="spin-s" aria-hidden="true" />{T.compacting}</p>}
            {switchError !== null && <p role="alert">{switchError}</p>}
            {phase === "starting" && turns.length > 0 && <p className="after starting">{restartingText(now - startedAt)}</p>}
            {startError}
            {setupCard}
            {claudeStartError === "full" && <ClosedCard why="full" />}
          </div>
        )}
      </main>
      <footer>
        {notUsed && (bot?.folder
          ? <BotNote text={B.folderSkipped(baseName(bot.folder), refusedWhy(notUsed, claude ? "claude" : "codex"))} />
          : (bot || defaultHome) && <BotNote text={T.folder.own.skipped(bot?.name ?? "Default", ownWhy(notUsed, claude ? "claude" : "codex"))} />)}
        {bot && modelPick.inUse && (modelPick.bot?.why === "unavailable" || modelPick.bot?.why === "no_list") && <BotNote text={B.modelDiffers(modelName(modelPick.inUse.model), bot.name, modelName(modelPick.bot.wanted))} />}
        {working && !follow && (
          <div className="jump-wrap">
            <button className="jump" type="button" onClick={jump}>{T.jump}</button>
          </div>
        )}
        {queue !== null && (
          <div className="queued" role="group" aria-label={T.queue.group}>
            <button className="q-edit" type="button" title={T.queue.editTitle} aria-label={T.queue.edit(queue)} onClick={editQueue}>
              <span className="q-label">{T.queue.label}</span>{queue}
            </button>
            {canSteer && <button className="q-act" type="button" aria-label={queueAct} title={queueAct} disabled={!working || halting} onClick={steerQueue}>{STEER_ICON}</button>}
            <button className="q-x" type="button" aria-label={T.queue.drop} onClick={dropQueue}>
              <svg viewBox="0 0 14 14" aria-hidden="true"><path d="M3 3l8 8M11 3l-8 8" stroke="currentColor" strokeWidth="1.8" /></svg>
            </button>
          </div>
        )}
        {(folderKnown || (phase === "start_error" && opening === undefined)) && !homeUnknown && (
          <FolderChip provider={claude ? T.engine.claude : T.engine.codex} folder={folder} known={bot?.folder ?? knownFolder ?? ownPath} {...(bot?.folder && { note: B.botFolder(bot.name) })} own={ownPath} home={defaultHome && newChat && dflt && !dflt.skipped && !skipped ? { path: dflt.path ?? null, checked: waitsHome } : null} fixed={opening !== undefined || turns.length > 0 || pending !== null} busy={refolding} error={folderErr} onPick={onPick} onMemory={claude ? undefined : onMemory} after={<McpChip list={mcp} />} />
        )}
        <div className={canType ? "box" : "box off"}>
          <label className="sr" htmlFor={`box${uid}`}>{claude || signIn ? T.claude.boxLabel : T.boxLabel}</label>
          <textarea
            id={`box${uid}`}
            ref={box}
            rows={1}
            value={text}
            disabled={!canType}
            aria-describedby={`hint${uid}`}
            placeholder={halting ? T.placeholder.stopping : signIn === "update" ? T.claude.update.placeholder : signIn ? T.claude.signIn.placeholder : claude ? T.claude.placeholder : asking ? T.ask.placeholder(claude ? T.engine.claude : T.engine.codex) : phase === "start_error" ? (opening !== undefined ? T.placeholder.openFailed : T.placeholder.startFailed) : working ? T.placeholder.working : T.placeholder.ready}
            aria-activedescendant={slashActive ? slashId(uid, slashActive) : undefined}
            aria-controls={slashShown ? slashListId(uid) : undefined}
            onChange={(e) => {
              setBoxState(edited(boxState.current, e.target.value));
              setSlashAt(0);
              if (notice?.startsWith("compact_") || notice === "slash_claude" || notice === "claude_signed_out") setNotice(null);
            }}
            onKeyDown={onKeyDown}
          />
          {slashShown && slash.typed !== null && <SlashMenu uid={uid} typed={slash.typed} matches={slash.matches} active={slashIndex} row={rowOf(slashWhere)} onPick={pickSlash} />}
          {claude
            ? claudeModel && (claudeView || providers.canSwitch
              // S23: a Claude chat has the Thinking slider when Rust gave its list; S37: and picks its model there once it has started
              ? <ModelPicker view={claudeView ?? { kind: "locked", name: claudeShown!, effort: null, loading: false }} running={working} onChoose={modelPick.choose} onDone={() => box.current?.focus()} providers={providers} />
              : <span className="pick-in" data-locked="" data-solo=""><EngineIcon engine="claude" /><span className="pm">{claudeShown}</span></span>)
            : <ModelPicker view={modelPick.view} onChoose={modelPick.choose} onDone={() => box.current?.focus()} providers={providers} />}
          {context && <ContextRing use={context} />}
          {halting ? (
            <>
              <button className={hasText ? "btn stop soft" : "btn stop"} type="button" aria-label={T.stopping} title={T.stopping} disabled>{STOP_ICON}</button>
              {hasText && canSteer && <button className="btn steer-btn" type="button" aria-label={T.stopping} title={T.stopping} disabled>{STEER_ICON}</button>}
            </>
          ) : asking && hasText ? (
            <>
              <button className="btn stop soft" type="button" aria-label={T.stop} title={T.stop} onClick={stop}>{STOP_ICON}</button>
              <button className="btn send" type="button" aria-label={T.ask.sendDecline} title={T.ask.sendDecline} disabled={tooLong} onClick={replyFromBox}>{SEND_ICON}</button>
            </>
          ) : working && hasText && canSteer ? (
            <>
              <button className="btn stop soft" type="button" aria-label={T.stop} title={T.stop} onClick={stop}>{STOP_ICON}</button>
              <button className="btn steer-btn" type="button" aria-label={STEER_LABEL} title={T.steerTitle} disabled={tooLong} onClick={steerFromBox}>{STEER_ICON}</button>
            </>
          ) : working ? (
            <button className="btn stop" type="button" aria-label={T.stop} title={T.stop} onClick={stop}>{STOP_ICON}</button>
          ) : (
            <button className="btn send" type="button" aria-label={T.send} title={T.sendTitle} disabled={!canSend} onClick={sendFromBox}>{SEND_ICON}</button>
          )}
        </div>
        <p className={tooLong || busy || notice || steerHint || halting ? "hint" : "hint sr"} id={`hint${uid}`} role={notice ? COMPACT_ROLE[notice] : undefined}>
          {tooLong ? T.hint.tooLong
            : halting ? (now - (stopAt ?? now) >= STOPPING_LONG_MS ? stoppingLongText(now - (stopAt ?? now)) : STOPPING_HINT)
            : busy ? T.hint.busy
            : notice ? NOTICE[notice]
            : steerHint ? <>{(canSteer ? T.hint.steer : T.hint.queue)[0]}<span className="key">{(canSteer ? T.hint.steer : T.hint.queue)[1]}</span>{(canSteer ? T.hint.steer : T.hint.queue)[2]}</>
            : working ? <>{(canSteer ? T.hint.working : canQueue ? T.hint.workingQueue : STOP_ONLY)[0]}<span>{(canSteer ? T.hint.working : canQueue ? T.hint.workingQueue : STOP_ONLY)[1]}</span></>
            : <>{T.hint.ready[0]}<span>{T.hint.ready[1]}</span></>}
        </p>
      </footer>
    </>
  );
}

/** S11: the line an answered suggestion left under its turn's answer */
/** S28: a model card's line carries what Thoth kept (`text`, the memory's id) so it can offer Undo */
/** S36: a rule card's line (`rule`): `null` leaves nothing (Stop, the card expired) */
type SugLine = { id: string; turn: number; how: SuggestionEnd; model?: boolean; text?: string; memId?: string; gone?: boolean; rule?: RuleDone | null };
/** The mem row of a model card's line: `saved` (Undo) or `cancelled`; an expired card has no mem row */
const sugRow = (l: SugLine): MemRow | null =>
  l.how === "gone" ? null : { row: "mem", id: `sug-${l.id}`, how: l.how === "saved" ? "saved" : "cancelled", text: l.text, memId: l.memId, scope: "all", gone: l.gone };
/** The same empty list for a turn with no lines, so a memoized turn does not draw again */
const NONE: never[] = [];

/** One turn. Memoized: a piece re-renders only the running turn, not the whole list. */

const TurnView = memo(function TurnView({ turn: t, claude = false, latest, now, canAct, onAct, onOpen, folder = "", folderPath = null, focusCard = false, onAnswer, sug, sugMore = 0, sugFocus = false, sugLines = NONE, onSaveSuggestion, onEndSuggestion, onUndoMemory, onOpenMemory, noFolder = false, botName = "Default", onSaveRule, onUndoRule, onOpenRules }: { turn: Turn; claude?: boolean; latest: boolean; now: number; canAct: boolean; onAct: (t: Turn) => void; onOpen: (url: string) => void; folder?: string; folderPath?: string | null; focusCard?: boolean; onAnswer?: (id: number, c: Card, how: CardAnswerHow) => void; sug?: Suggestion; sugMore?: number; sugFocus?: boolean; sugLines?: SugLine[]; onSaveSuggestion?: (p: Suggestion, text?: string) => Promise<unknown>; onEndSuggestion?: (p: Suggestion, how: SuggestionEnd, kept?: Kept, rule?: RuleDone) => void; botName?: string; onSaveRule?: (p: Suggestion, cmd: string, text?: string) => Promise<Rule>; onUndoRule?: (args: { id: string; text: string; old?: string }) => Promise<unknown>; onOpenRules?: () => void; onUndoMemory?: (row: MemRow, confirmed: boolean) => Promise<UndoResult>; onOpenMemory?: () => void; noFolder?: boolean }) {
  const streaming = t.state === "stream";
  const text = answerText(t.segs); // the reply actions copy Codex's text only, not your steers
  const actions = (t.state === "done" || t.state === "stopped") && text !== "";
  const card = t.cards?.[0];
  // S29 (A2): the reply is the last answer part. Its steps and the answer parts before it fold into one line under the reply (`at`: how many
  // parts came before a step); the memory lines, a card, an error, a blocked step and a failed one (exit ≠ 0, an edit or a tool that failed) never fold.
  // A step Stop cut off (`stopped`, or a command with no exit code) is not an error: it folds. Worked out once per change of `t.rows`.
  const { runs, keep, steps } = useMemo(() => {
    const runs: { at: number; rows: Row[] }[] = [];
    const keep: Row[] = [];
    let steps = 0;
    for (const r of t.rows ?? []) {
      if (r.row !== "step" || r.kind === "blocked" || (r.state === "failed" && !r.stopped && !(r.kind === "cmd" && typeof r.exit !== "number"))) {
        keep.push(r);
        continue;
      }
      steps++;
      const last = runs.at(-1);
      if (last && last.at === (r.at ?? 0)) last.rows.push(r);
      else runs.push({ at: r.at ?? 0, rows: [r] });
    }
    return { runs, keep, steps };
  }, [t.rows]);
  const folded = steps > 0;
  const running = streaming || t.state === "waiting";
  const parts = answerParts(t.segs).length;
  const lineOf = (l: SugLine) => {
    if (l.rule !== undefined) return l.rule && <RuleResult key={l.id} done={l.rule} bot={botName} onUndo={onUndoRule!} onOpenRules={onOpenRules!} />;
    const row = l.model ? sugRow(l) : null;
    return row ? <MemoryLine key={l.id} row={row} scopeName={T.memo.allChats} onUndo={onUndoMemory} onOpenMemory={onOpenMemory} /> : <p key={l.id} className="after" role="status">{T.memo[l.how]}</p>;
  };
  const askLine = sug?.model ? <AllChatsLine key={sug.suggestionId} s={sug} noFolder={noFolder} more={sugMore} focus={sugFocus} onSave={() => onSaveSuggestion!(sug)} onEnd={(how, kept) => onEndSuggestion?.(sug, how, kept)} /> : null;
  const keepEl = keep.length > 0 && <Steps rows={keep} folder={folderPath} onUndo={onUndoMemory} onOpenMemory={onOpenMemory} bot={botName} onOpenRules={onOpenRules} />;
  const cardEl = card && <AskCard key={card.nonce} view={cardView(card, folder, folderPath)} more={t.cards!.length - 1} focus={focusCard} onAnswer={(how) => onAnswer?.(t.id, card, how)} />;
  let lead: React.ReactNode = null;
  let body: React.ReactNode;
  let interim: { text: string; from: number }[] = [];
  // S25: a divider at the end of a finished turn belongs after the whole turn, after its reply actions, where the pending line is
  let tail: ReturnType<typeof groups> = [];
  // S10: while a card waits, the card is what waits (the status says Needs you): no waiting line under it
  if (t.state === "waiting" && t.segs.length === 0) { lead = [keepEl, cardEl]; body = card ? null : <p className="wait" role="status">{waitingText(now - t.sentAt)}</p>; }
  else if (t.state === "unsaved" && t.segs.length === 0) { lead = keepEl; body = <p className="after">{NOT_SAVED}</p>; }
  else {
    // folded: each answer part is a block of its own, and only the last one shows here
    const all = groups(t.segs, folded ? Array.from({ length: Math.max(parts - 1, 0) }, (_, i) => i + 1) : []);
    let end = all.length;
    if (t.state === "done" || t.state === "stopped") while (end > 0 && all[end - 1]!.kind === "compact") end--;
    tail = all.slice(end);
    const cut = (b: (typeof all)[number]) => b.kind === "answer" && folded && b.from < parts - 1;
    interim = all.slice(0, end).flatMap((b) => (b.kind === "answer" && cut(b) ? [b] : []));
    const blocks = all.slice(0, end).filter((b) => !cut(b));
    const last = blocks.at(-1);
    body = (
      <>
        {blocks.map((b, i) =>
          b.kind === "compact" ? (
            <p className="compacted" role="status" key={`c${b.key}`}>{T.compacted}</p>
          ) : b.kind === "steer" ? (
            <div className="steer" key={`s${b.key}`} data-pending={b.pending || undefined}>
              <p className="s-label">{T.steerLabel}</p>
              <p className="you"><span className="sr">{T.youSteered}</span>{b.text}</p>
            </div>
          ) : (
            <Markdown key={`a${i}`} text={b.text} streaming={streaming && b === last} onOpen={onOpen} />
          ),
        )}
        {keepEl}
        {cardEl}
        {streaming && last?.kind !== "answer" && <Markdown text="" streaming onOpen={onOpen} />}
        {t.state === "waiting" && !card && <p className="wait" role="status">{waitingText(now - t.sentAt)}</p>}
        {t.state === "stopped" && <p className="after">{text.trim() !== "" ? T.stoppedKept : T.stopped}</p>}
        {t.state === "unsaved" && <p className="after">{NOT_SAVED}</p>}
        {t.state === "error" && <ErrorBox kind={t.kind ?? "internal"} why={t.why} used={t.used} canAct={canAct} onAct={() => onAct(t)} />}
      </>
    );
  }
  // the fold: while it works "Working… · Running npm test · 9s", after "5 steps · 12s"; open, everything in the order it happened
  const doing = running ? (t.rows ?? []).findLast((r): r is Step => r.row === "step" && r.state === "running") : undefined;
  const view = doing && stepView(doing, folderPath);
  const foldEl = folded && (
    <Fold busy={running} label={running ? T.fold.working(view ? `${view.verb} ${view.target}` : "", now - t.sentAt) : T.fold.done(steps, t.doneAt === undefined ? null : t.doneAt - t.sentAt)}>
      {() => {
        const out: React.ReactNode[] = [];
        let r = 0;
        const flush = (to: number) => {
          while (r < runs.length && runs[r]!.at <= to) out.push(<Steps key={`r${r}`} rows={runs[r++]!.rows} folder={folderPath} />);
        };
        for (const b of interim) {
          flush(b.from);
          out.push(<Markdown key={`i${b.from}`} text={b.text} streaming={false} onOpen={onOpen} />);
        }
        flush(Infinity);
        return out;
      }}
    </Fold>
  );
  return (
    <>
      {t.restarted && <p className="after note" role="status">{RESTARTED}</p>}
      <p className="you" data-turn={t.id}><span className="sr">{T.you}</span>{t.you}</p>
      {/* a reply: the answer, then its icons once it is finished (S9; .latest keeps them shown on the last one) */}
      <div className={latest ? "reply latest" : "reply"}>
        <div className="codex">
          <span className="sr">{claude ? T.engine.claude : T.engine.codex}: </span>
          {/* S29 (A2): the reply, then what must stay in view (memory lines, a card, an error, a blocked step), then the fold line */}
          {lead}
          {body}
          {/* S11: after the reply, the lines of answered suggestions, then the one that waits (one at a time in the chat) */}
          {t.unruled && <RuleLine line={{ kind: "problem", why: "startedWithout" }} bot={botName} onAct={() => onOpenRules?.()} />}
          {sugLines.map(lineOf)}
          {askLine}
          {sug?.rule && <RuleCard key={sug.suggestionId} s={sug} bot={botName} focus={sugFocus} onSave={(cmd, text) => onSaveRule!(sug, cmd, text)} onEnd={(how, done) => onEndSuggestion?.(sug, how, undefined, done)} />}
          {sug && !sug.model && !sug.rule && (
            <SuggestCard key={sug.suggestionId} s={sug} engine={claude ? "claude" : "codex"} more={sugMore} focus={sugFocus} onSave={(text) => onSaveSuggestion!(sug, text)} onEnd={(how) => onEndSuggestion?.(sug, how)} />
          )}
          {foldEl}
        </div>
        {actions && <ReplyActions text={() => shownText(t.segs)} markdown={text} />}
      </div>
      {tail.map((b) => <p className="compacted" role="status" key={`c${b.kind === "compact" ? b.key : 0}`}>{T.compacted}</p>)}
    </>
  );
});

/** An answer as the screen shows it (Copy text): each answer block as its own Markdown, as drawn, your steers left out
 *  (one Markdown over the joined text could read a block differently, e.g. after an unclosed fence; Tester, #61) */
const shownText = (segs: Seg[]) =>
  groups(segs).flatMap((b) => (b.kind === "answer" ? [plainText(b.text)] : [])).join("\n\n");

/** Answer parts next to each other read as one text (a blank line between messages); a steer stands alone */
function groups(segs: Seg[], stops: number[] = []) {
  const out: ({ kind: "answer"; text: string; from: number } | Exclude<Seg, { kind: "answer" }>)[] = [];
  let n = 0; // answer parts so far
  let at = 0; // `stops` (sorted): where a row or a line stands, as parts before it; the text is not joined across one
  for (const s of segs) {
    const prev = out.at(-1);
    if (s.kind !== "answer") out.push(s);
    else if (s.text === "") continue;
    else {
      let cut = false;
      while (at < stops.length && stops[at]! <= n) at++, (cut = true);
      if (prev?.kind === "answer" && !cut) prev.text += `\n\n${s.text}`;
      else out.push({ kind: "answer", text: s.text, from: n });
      n++;
    }
  }
  return out;
}

function ErrorBox({ kind, path, why, claude, used, canAct, start, opening, onAct, onStop, actionRef }: { kind: string; path?: string; why?: string; claude?: boolean; used?: boolean; canAct: boolean; start?: boolean; opening?: boolean; onAct: () => void; onStop?: () => void; actionRef?: React.Ref<HTMLButtonElement> }) {
  const copy = errorCopy(kind, opening, why, path, claude);
  // starting Codex that failed can be tried again (process_died has no button inside a chat: the next send restarts)
  // a saved chat that cannot be opened for good (missing, not ours, unsafe) keeps no button
  const c = start && !opening && copy.action === "none" ? { ...copy, action: "start" as const, label: T.error.retry } : copy;
  return (
    <div className="err" role="alert">
      <h2>
        <ErrGlyph />
        {c.title}
      </h2>
      <p>
        {c.body}
        {c.code && <> <code>{c.code}</code></>}
        {path && !c.inPath && <> <code className="path">{path}</code></>}
      </p>
      {c.action !== "none" && !used && (onStop ? (
        <div className="err-acts">
          <button ref={actionRef} className="act label" type="button" disabled={!canAct} onClick={onAct}>{c.label}</button>
          <button className="act quiet label" type="button" onClick={onStop}>{T.error.stop}</button>
        </div>
      ) : (
        <button ref={actionRef} className="act label" type="button" disabled={!canAct} onClick={onAct}>{c.label}</button>
      ))}
    </div>
  );
}
