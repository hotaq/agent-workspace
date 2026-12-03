// What the screen needs from Tauri (S3 commands and events) and the Thai copy for each error kind (spec.md 5).

/** `chat_*` commands reject with this (S3 `ErrorPayload`); `message` is English for logs and never shown.
 *  `turn` is set when it ended a `chat_send`. */
export type ErrorPayload = { kind: string; message: string; turn?: number; chat?: string; path?: string };
/** Each `chat_send` gets the next turn number from Rust (1, 2, …); its result and all its events carry it */
export type PiecePayload = { turn: number; item: string; text: string };
/** What `chat_send` resolves with: `parts` are the turn's agent messages in order (S7: more than one after a
 *  steer); `text` is the last one */
export type Answer = { turn: number; text: string; parts?: string[] };

/** A turn's content in order: one answer part per Codex agent message (`item`), and your steers where you sent them */
export type Seg = { kind: "answer"; item: string; text: string } | { kind: "steer"; key: number; text: string; pending: boolean; after?: number };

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
  const steers: { s: Seg; at: number }[] = [];
  let shown = 0;
  for (const s of segs) {
    if (s.kind === "answer") shown += s.text === "" ? 0 : 1;
    else steers.push({ s, at: Math.min(s.after ?? shown, parts.length) });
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
export type ErrorCopy = { title: string; body: string; code?: string; action: ErrorAction; label?: string };

const RETRY_START = "ลองเปิด Codex อีกครั้ง";
const RESTART = "เปิด Codex ใหม่";
const RESEND = "ส่งข้อความเดิมอีกครั้ง";
const RETRY = "ลองอีกครั้ง";

const COPY: Record<string, ErrorCopy> = {
  not_installed: { title: "ไม่พบ Codex ในเครื่องนี้", body: "แอปนี้คุยผ่านโปรแกรม Codex CLI ติดตั้ง Codex แล้วกดลองเปิดอีกครั้ง", action: "start", label: RETRY_START },
  not_signed_in: { title: "Codex ยังไม่ได้ลงชื่อเข้าใช้", body: "เปิด Terminal แล้วรันคำสั่งนี้หนึ่งครั้ง จากนั้นกดลองเปิดอีกครั้ง", code: "codex login", action: "start", label: RETRY_START },
  wrong_version: { title: "แอปยังไม่รองรับ Codex เวอร์ชันที่ติดตั้งอยู่", body: "อัปเดตแอปหรือเปลี่ยน Codex เป็นเวอร์ชันที่แอปรองรับ แล้วกดลองเปิดอีกครั้ง", action: "start", label: RETRY_START },
  // S8 (decision 4): the next send starts Codex again and resumes the chat, so there is nothing to press
  process_died: { title: "Codex ปิดตัวไปก่อนตอบเสร็จ", body: "ข้อความกลับมาอยู่ในกล่องแล้ว ส่งอีกครั้งได้เลย Codex จะเปิดใหม่และยังจำแชตนี้ได้ ยกเว้นคำตอบที่ค้างอยู่", action: "none" },
  unsafe_folder: { title: "โฟลเดอร์แชตต้องว่าง", body: "ย้ายไฟล์ในโฟลเดอร์นี้ไปไว้ที่อื่น แล้วกดลองอีกครั้ง", action: "start", label: RETRY },
  timeout: { title: "Codex ไม่ตอบภายใน 2 นาที", body: "รอบนี้ถูกยกเลิกแล้ว บทสนทนายังคุยต่อได้", action: "resend", label: RESEND },
  turn_failed: { title: "Codex ตอบรอบนี้ไม่สำเร็จ", body: "ลองส่งอีกครั้ง ถ้ายังไม่ได้อาจถึงขีดจำกัดการใช้งานของ Codex", action: "resend", label: RESEND },
  text_too_long: { title: "ข้อความยาวเกินไป", body: "ข้อความยาวเกิน 64 KB ลองตัดให้สั้นลงแล้วส่งใหม่", action: "none" },
};
const OTHER: ErrorCopy = { title: "เกิดข้อผิดพลาดระหว่างคุยกับ Codex", body: "ลองเปิด Codex ใหม่ ข้อความบนจอยังอยู่ครบ", action: "start", label: RESTART };

export const OPEN_AGAIN = "แชตยังอยู่ในเครื่อง กดลองอีกครั้งได้";
/** S8: opening a saved chat failed for one of these. No button: trying again gives the same answer (UX/UI, #53) */
const OPEN: Record<string, ErrorCopy> = {
  missing: { title: "เปิดแชตนี้ไม่ได้", body: "ไม่พบไฟล์ของแชตนี้ในเครื่องแล้ว", action: "none" },
  not_ours: { title: "เปิดแชตนี้ไม่ได้", body: "แชตนี้ไม่ใช่แชตของแอปนี้", action: "none" },
  bad_id: { title: "เปิดแชตนี้ไม่ได้", body: "แชตนี้ไม่ใช่แชตของแอปนี้", action: "none" },
  unsafe: { title: "เปิดแชตนี้ไม่ได้", body: "Codex ไม่รับการตั้งค่าที่ปลอดภัยของแอปสำหรับแชตนี้", action: "none" },
};

/**
 * Thai copy for an error kind; `closed` that the app did not cause reads as `process_died`; unknown kinds get the
 * general copy. `opening`: the error came from opening a saved chat.
 */
export function errorCopy(kind: string, opening = false): ErrorCopy {
  if (opening && Object.hasOwn(OPEN, kind)) return OPEN[kind];
  // other kinds (timeout, Codex stopped, …) while opening: the chat is still on this Mac; try again
  if (opening) return { title: "เปิดแชตนี้ไม่ได้", body: OPEN_AGAIN, action: "start", label: RETRY };
  if (kind === "closed") return COPY.process_died;
  return Object.hasOwn(COPY, kind) ? COPY[kind] : OTHER;
}

/** "N วิ", and from 60 s "M นาที S วิ" */
function elapsed(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  return s < 60 ? `${s} วิ` : `${Math.floor(s / 60)} นาที ${s % 60} วิ`;
}

/** "กำลังรอคำตอบ · N วิ" while a turn waits for its first piece */
export const waitingText = (ms: number) => `กำลังรอคำตอบ · ${elapsed(ms)}`;

/** Under the box right after Stop, until Codex confirms the turn ended (S8, Security #53; copy UX/UI) */
export const STOPPING_HINT = "กำลังหยุด ส่งได้เมื่อหยุดเสร็จ";
/** From 5 s after Stop, while Codex has not confirmed yet */
export const STOPPING_LONG_MS = 5000;
export const stoppingLongText = (ms: number) => `ยังรอ Codex หยุด · ${elapsed(ms)} · ข้อความในกล่องยังอยู่`;

/** "พิมพ์ได้เมื่อเปิดเสร็จ · N วิ" while Codex starts */
export const startingText = (ms: number) => `พิมพ์ได้เมื่อเปิดเสร็จ · ${elapsed(ms)}`;
/** In the chat, under the last turn: no "กำลังเปิด Codex" title there, so the line says it */
export const restartingText = (ms: number) => `กำลังเปิด Codex ใหม่ · ${elapsed(ms)}`;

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
export type ChatRow = { chat: string; title: string; createdAt: number; updatedAt: number };
export type HistoryTurn = { status: string; items: { kind: "user" | "steer" | "answer"; text: string }[] };
export type Opened = { chat: string; loaded: boolean; turns: HistoryTurn[]; lastTurn: number };
export const NOT_SAVED = "ไม่ได้บันทึกคำตอบ เพราะรอบนี้หยุดก่อนตอบเสร็จ";
export const RESTARTED = "เปิด Codex ใหม่แล้ว Codex ยังจำแชตนี้ได้ ยกเว้นคำตอบที่ค้างอยู่ตอนปิดตัว";

const MONTHS = ["ม.ค.", "ก.พ.", "มี.ค.", "เม.ย.", "พ.ค.", "มิ.ย.", "ก.ค.", "ส.ค.", "ก.ย.", "ต.ค.", "พ.ย.", "ธ.ค."];
const day = (d: Date) => new Date(d.getFullYear(), d.getMonth(), d.getDate()).getTime();

/** Which group a chat goes in by its last change (seconds), seen from `now` (ms): วันนี้, เมื่อวาน or ก่อนหน้านี้ */
export function chatGroup(updatedAt: number, now: number): "วันนี้" | "เมื่อวาน" | "ก่อนหน้านี้" {
  const days = Math.round((day(new Date(now)) - day(new Date(updatedAt * 1000))) / 86_400_000);
  return days <= 0 ? "วันนี้" : days === 1 ? "เมื่อวาน" : "ก่อนหน้านี้";
}

/** Today and yesterday: "HH:MM"; older: "28 พ.ย." */
export function chatTime(updatedAt: number, now: number): string {
  const d = new Date(updatedAt * 1000);
  if (chatGroup(updatedAt, now) !== "ก่อนหน้านี้") return `${String(d.getHours()).padStart(2, "0")}:${String(d.getMinutes()).padStart(2, "0")}`;
  return `${d.getDate()} ${MONTHS[d.getMonth()]}`;
}

/** The first line of a question, as a chat's title */
export const titleOf = (text: string) => text.split("\n").map((l) => l.trim()).find((l) => l !== "") ?? "";
