// What the screen needs from Tauri (S3 commands and events) and the copy for each error kind (spec.md 5; words in copy.ts).
import { type GroupKey, T } from "../../copy/strings.ts";
import { B } from "../../copy/bots.ts";
import { refusedWhy } from "../folder/folder.ts";
import type { ActivityPayload } from "../folder/folder.ts";

/** `chat_*` commands reject with this (S3 `ErrorPayload`); `message` is English for logs and never shown.
 *  `turn` is set when it ended a `chat_send`. */
export type ErrorPayload = { kind: string; message: string; turn?: number; chat?: string; path?: string; why?: string; note?: string };
/** Each `chat_send` gets the next turn number from Rust (1, 2, …); its result and all its events carry it */
export type PiecePayload = { turn: number; item: string; text: string };
/** What `chat_send` resolves with: `parts` are the turn's agent messages in order (S7: more than one after a
 *  steer); `text` is the last one */
export type Answer = { turn: number; text: string; parts?: string[] };

/** A turn's content in order: one answer part per Codex agent message (`item`), and your steers where you sent them;
 *  S19: `compact` is where Codex compacted the context (live only, never saved) */
export type Seg = { kind: "answer"; item: string; text: string } | { kind: "steer"; key: number; text: string; pending: boolean; after?: number } | { kind: "compact"; key: number; text: "" };
export const COMPACTED = "chat://compacted";
/** S36: the chat was told nothing of its bot's rules, as they can't be read; `{ chat }` */
export const RULES_UNREAD = "chat://rules-unread";

/** S29: the answer part being streamed ends here (a row or a line came): the text that follows starts a new part, below it */
export function endPart(segs: Seg[]): Seg[] {
  const last = segs.at(-1);
  return last?.kind === "answer" && last.text !== "" ? [...segs.slice(0, -1), { ...last, item: `${last.item}|` }] : segs;
}

/** A piece is a delta of its item; a new item starts a new part */
export function addPiece(segs: Seg[], item: string, text: string): Seg[] {
  for (let i = segs.length - 1; i >= 0; i--) {
    const s = segs[i];
    if (s.kind === "answer" && s.item === item) return segs.map((x, j) => (j === i ? { ...s, text: s.text + text } : x));
  }
  return [...segs, { kind: "answer", item, text }];
}

/** At `done`: the answer becomes Rust's parts, in Rust's order (pieces may have come late, or not at all).
 *  A steer goes before part `after` (Rust's count of messages before it); a steer Rust has not placed yet keeps
 *  its place among the shown text. */
export function applyParts(segs: Seg[], parts: string[]): Seg[] {
  // S29: Claude gives one text for the turn (its `result`: the whole text, or only the last message), while the screen split it
  // where a step came: when those are the same words, or the end of what was shown, the split stays
  const was = answerParts(segs);
  const seen = was.join("").trimEnd();
  const ended = parts.join("").trimEnd();
  if (was.length > parts.length && ended !== "" && seen.endsWith(ended)) return segs;
  const steers: { s: Seg; at: number }[] = [];
  let shown = 0;
  for (const s of segs) {
    if (s.kind === "answer") shown += s.text === "" ? 0 : 1;
    else steers.push({ s, at: Math.min(s.kind === "steer" ? (s.after ?? shown) : shown, parts.length) });
  }
  const out: Seg[] = [];
  for (let i = 0; i <= parts.length; i++) {
    for (const x of steers) if (x.at === i) out.push(x.s);
    if (i < parts.length) {
      const old = segs.find((s) => s.kind === "answer" && s.item === `part-${i}` && s.text === parts[i]);
      out.push(old ?? { kind: "answer", item: `part-${i}`, text: parts[i] });
    }
  }
  return out;
}

/** The answer texts of a turn, in order (after `done`: Rust's parts) */
export const answerParts = (segs: Seg[]) => segs.flatMap((s) => (s.kind === "answer" && s.text !== "" ? [s.text] : []));

/** Codex's text of a turn (no steers): what Copy copies */
export const answerText = (segs: Seg[]) =>
  segs.flatMap((s) => (s.kind === "answer" && s.text !== "" ? [s.text] : [])).join("\n\n");

/** `front` then `rest`, with `sep` between when both have text */
export const joinBack = (front: string, rest: string, sep: string) => (front === "" ? rest : rest === "" ? front : `${front}${sep}${rest}`);

/** The two Tauri calls the screen uses; tests pass a fake. */
export type Api = {
  invoke<T>(cmd: string, args?: Record<string, unknown>): Promise<T>;
  listen<T>(event: string, handler: (event: { payload: T }) => void): Promise<() => void>;
};

export const PIECE = "chat://piece";
/** S3 `MAX_TEXT_BYTES` */
export const MAX_TEXT_BYTES = 64 * 1024;

export const byteLength = (text: string) => new TextEncoder().encode(text).length;

export type ErrorAction = "start" | "resend" | "none";
export type ErrorCopy = { title: string; body: string; code?: string; action: ErrorAction; label?: string; inPath?: boolean };

const E = T.error;
const COPY: Record<string, ErrorCopy> = {
  not_installed: { ...E.not_installed, action: "start", label: E.retryStart },
  not_signed_in: { ...E.not_signed_in, code: "codex login", action: "start", label: E.retryStart },
  wrong_version: { ...E.wrong_version, action: "start", label: E.retryStart },
  // S8 (decision 4): the next send starts Codex again and resumes the chat, so there is nothing to press
  process_died: { ...E.process_died, action: "none" },
  unsafe_folder: { ...E.unsafe_folder, action: "start", label: E.retry },
  timeout: { ...E.timeout, action: "resend", label: E.resend },
  turn_failed: { ...E.turn_failed, action: "resend", label: E.resend },
  text_too_long: { ...E.text_too_long, action: "none" },
};
/** S33 M1: a bot's chat was not made */
COPY.bot_unsafe = { title: B.cantStart, body: B.unsafe, action: "start", label: E.retry };
COPY.bots_unavailable = { title: B.cantStart, body: B.listFailed, action: "start", label: E.retry };
const OTHER: ErrorCopy = { ...E.other, action: "start", label: E.restart };

export const OPEN_AGAIN = E.openAgain;
/** S8: opening a saved chat failed for one of these. No button where trying again gives the same answer (UX/UI, #53) */
const OPEN: Record<string, ErrorCopy> = {
  missing: { title: E.openTitle, body: E.missing, action: "none" },
  not_ours: { title: E.openTitle, body: E.notOurs, action: "none" },
  bad_id: { title: E.openTitle, body: E.notOurs, action: "none" },
  unsafe: { title: E.openTitle, body: E.unsafe, action: "none" },
  // the page loaded again while this chat was answering: it opens, with all its turns, once the reply has ended
  still_answering: { title: E.openTitle, body: E.stillAnswering, action: "start", label: E.retry },
};

/**
 * The copy for an error kind (copy.ts); `closed` that the app did not cause reads as `process_died`; unknown kinds
 * get the general copy. `opening`: the error came from opening a saved chat.
 */
export function errorCopy(kind: string, opening = false, why?: string, path?: string, claude = false): ErrorCopy {
  if (claude && opening && kind === "unsafe") return { ...OPEN.unsafe, body: E.unsafeClaude };
  if (opening && Object.hasOwn(OPEN, kind)) return OPEN[kind];
  // S10: a saved folder chat whose folder is refused now says why (Rust `FolderRefusal::code`); the folder can be fixed
  if (opening && kind === "folder_refused") {
    const reason = why !== undefined && Object.hasOwn(T.folder.why, why) ? T.folder.why[why as keyof typeof T.folder.why] : T.folder.why.other;
    // the path is in the sentence (UX/UI): `inPath` tells ErrorBox not to add it again
    return { title: E.openTitle, body: E.folderRefused(reason, path ?? "").replace("  ", " "), action: "start", label: E.retry, inPath: true };
  }
  // other kinds (timeout, Codex stopped, …) while opening: the chat is still on this Mac; try again
  if (opening) return { title: E.openTitle, body: OPEN_AGAIN, action: "start", label: E.retry };
  // I93: the folder is checked before every message; the text was not sent, and it is not Codex that is broken
  if (kind === "folder_refused") return { title: E.folderGoneTitle, body: E.folderGone(refusedWhy({ kind, why })), action: "resend", label: E.resend };
  if (kind === "context_lost") return { ...T.claude.closed.lost, action: "none" };
  if (kind === "claude_stop_failed") return { ...T.claude.closed.stopfail, action: "none" };
  if (kind === "claude_model_failed") return { ...T.claude.modelFailed, action: "resend", label: E.resend };
  if (kind === "claude_start_failed") return { ...T.claude.startFailedCard, action: "resend", label: E.resend };
  if (kind === "claude_refused") return { ...T.claude.refused, action: "none" };
  if (kind === "claude_answer_failed") return { ...T.claude.answerFailed, action: "resend", label: E.resend };
  if (kind === "closed") return COPY.process_died;
  return Object.hasOwn(COPY, kind) ? COPY[kind] : OTHER;
}

/** The waiting line while a turn waits for its first piece */
export const waitingText = T.waiting;

/** Under the box right after Stop, until Codex confirms the turn ended (S8, Security #53; copy UX/UI) */
export const STOPPING_HINT = T.hint.stopping;
/** From 5 s after Stop, while Codex has not confirmed yet */
export const STOPPING_LONG_MS = 5000;
export const stoppingLongText = T.hint.stoppingLong;

/** While Codex starts */
export const startingText = T.starting;
/** In the chat, under the last turn: no starting title there, so the line says it */
export const restartingText = T.restarting;

/** Puts text on the clipboard (web API, no Tauri permission); rejects when the system refuses */
export const copyText = (text: string) => navigator.clipboard.writeText(text);

/** Paragraphs of an answer: split on blank lines; single line breaks stay (pre-wrap). */
export const paragraphs = (text: string) => text.split(/\n[ \t]*\n+/).filter((p) => p !== "");

/** Text put back into the text box for a turn (S7 spec 4). `seq` orders text of the same turn by when it came. */
export type Returned = { turn: number; seq: number; text: string };
/** The text box: put-back text first, in turn order, then what you typed. `returned` always leads `text` as typed. */
export type BoxState = { text: string; returned: Returned[] };
export const emptyBox: BoxState = { text: "", returned: [] };

const BLANK = "\n\n";
const joined = (r: Returned[]) => r.map((x) => x.text).join(BLANK);
const byTurn = (a: Returned, z: Returned) => a.turn - z.turn || a.seq - z.seq;

/** The one way text comes back into the box: placed by turn number among the text already put back, before
 *  what you typed, whatever order results came in. */
export function putBack(box: BoxState, text: string, turn: number, seq: number): BoxState {
  if (text === "") return box;
  const head = joined(box.returned);
  const draft = head === "" ? box.text : box.text.slice(head.length).replace(/^\n\n/, "");
  const returned = [...box.returned, { turn, seq, text }].sort(byTurn);
  return { text: joinBack(joined(returned), draft, BLANK), returned };
}

/** You changed the box: put-back text you edited (and anything after it) is yours now, like what you typed. */
export function edited(box: BoxState, value: string): BoxState {
  const kept: Returned[] = [];
  let head = "";
  for (const r of box.returned) {
    const next = joinBack(head, r.text, BLANK);
    if (!(value === next || value.startsWith(next + BLANK))) break;
    kept.push(r);
    head = next;
  }
  return { text: value, returned: kept };
}

/** `seq` of queue lines: after every steer of their turn (steer keys count up from 1) */
export const QUEUE_SEQ = 2 ** 40;

/** A line block of the one queued message and the turn it came from (the strip shows the blocks joined by "\n") */
export type QueuePart = { turn: number; text: string };

/** `a` then `b`; blocks of the same turn next to each other become one */
export function queueLines(a: QueuePart[], b: QueuePart[]): QueuePart[] {
  const out: QueuePart[] = [];
  for (const x of [...a, ...b]) {
    if (x.text === "") continue;
    const last = out.at(-1);
    if (last?.turn === x.turn) out[out.length - 1] = { turn: x.turn, text: `${last.text}\n${x.text}` };
    else out.push(x);
  }
  return out;
}

/** Saved chats (S8) */
/** `folder`: a saved folder chat's folder (S10, from `chat_folders`); `engine`: missing means Codex */
export type ChatRow = { chat: string; title: string; createdAt: number; updatedAt: number; folder?: string; engine?: "codex" | "claude"; now?: "codex" | "claude"; bot?: string };
/** S10: a saved folder chat's steps come back as `step` items, each the activity its live end sent */
export type HistoryTurn = { status: string; items: ({ kind: "user" | "steer" | "answer"; text: string } | { kind: "step"; text: string; step: Omit<ActivityPayload, "chat" | "turn"> })[] };
/** `folder`: a folder chat's folder (S10); `engine` and `model`: a saved Claude chat's */
/** Why a chat has no folder of its bot's (S33 F1, S35) */
export type FolderSkipped = { kind?: string; why?: string; path?: string };
/** S35 `default_folder`: Default's own folder, once made, and why this engine will not get it */
export type DefaultFolder = { path?: string; skipped?: FolderSkipped };
export type Opened = { chat: string; loaded: boolean; turns: HistoryTurn[]; lastTurn: number; folder?: string; folderSkipped?: FolderSkipped; /** S35: `folder` is the bot's own */ ownFolder?: boolean; engine?: "codex" | "claude"; model?: string; earlier?: { engine: "codex" | "claude"; turns: HistoryTurn[] }[] };
/** S24 `chat_capabilities`: what a message sent in a running turn does. `midturn`: it joins the answer (Enter) and can also queue (Tab);
 *  `queue`: it waits and goes as the next turn (Tab only); `unavailable`: neither */
export type SteerMode = "midturn" | "queue" | "unavailable";
export type SteerModes = { codex: SteerMode; claude: SteerMode };
/** Until Rust has answered: what the app did before S24 (Codex steers, Claude does neither), so nothing unsupported shows */
export const STEER_DEFAULT: SteerModes = { codex: "midturn", claude: "unavailable" };
const isMode = (m: unknown): m is SteerMode => m === "midturn" || m === "queue" || m === "unavailable";
export const steerModes = (m: Partial<Record<keyof SteerModes, unknown>> | null | undefined): SteerModes | null => (m && isMode(m.codex) && isMode(m.claude) ? { codex: m.codex, claude: m.claude } : null);
/** S18 L4 `chat_engine_options`: may the chat move to Claude now, and if not why (`note`: the title of the note) */
export type SwitchOptions = { claude: boolean; why?: string; note?: string; busy: boolean };
/** S18 L4 `chat_engine_switch` */
export type Switched = { chat: string; engine: "codex" | "claude"; model: string; changed: boolean };
/** S18 L4 `chat_handoff`: what Claude was handed when the chat moved to it, and its size in bytes */
export type Handoff = { text: string; bytes: number };
export const NOT_SAVED = T.notSaved;
export const RESTARTED = T.restarted;

const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/** Which group a chat goes in by its last change (seconds), seen from `now` (ms); its heading is T.list.group[key] */
export function chatGroup(updatedAt: number, now: number): GroupKey {
  const days = Math.round((day(new Date(now)) - day(new Date(updatedAt * 1000))) / 86_400_000);
  return days <= 0 ? "today" : days === 1 ? "yesterday" : "earlier";
}

/** The first line of a question, as a chat's title */
export const titleOf = (text: string) => text.split("\n").map((l) => l.trim()).find((l) => l !== "") ?? "";
