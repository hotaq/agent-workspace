// S10 (docs/stories/S10-work-folder.md, mock A): what a folder chat's turn shows besides the answer — one quiet line per
// step, the Allow / Decline card, and the line a card leaves behind — and the folder chip's words. Pure logic; the
// components (Steps.tsx, AskCard.tsx, FolderChip.tsx) draw it, ChatPane.tsx wires it. Every text here is plain text from
// Rust (escapes stripped there) and is drawn as React text, never as HTML.
import { type ChatRow } from "../chat/chat.ts";
import { T } from "../../copy/strings.ts";
import { type CardLine, cardDiff } from "./cardDiff.ts";

export const ACTIVITY = "chat://activity";
export const APPROVAL = "chat://approval";
export const APPROVAL_CLOSED = "chat://approval-closed";
export const FOLDER_RESTARTED = "chat://folder-restarted";

/** Rust `ActivityPayload` (workspace.rs `Activity`, flattened with the chat and the `chat_send` turn) */
export type ActivityPayload = {
  chat?: string;
  turn: number;
  /** Codex's item id (the turn id for a diff) */
  item: string;
  kind: "command" | "fileChange" | "webSearch" | "mcpToolCall" | "diff" | "blocked" | "memory";
  phase: "started" | "output" | "completed" | "updated";
  status: string | null;
  detail: Record<string, unknown>;
};

export type Grant = { path: string; access: "read" | "write" };
/** S17 Rust `Part`: one text of a Claude write as the card shows it, with what a cut left out (0: nothing) */
export type Part = { text: string; lines: number; bytes: number; cutLines: number; cutBytes: number; hidden?: number };
/** S17 Rust `Shows`: what a Claude write puts in its file (`old`: an Edit's text taken out) */
export type Shows = { old?: Part; new: Part; all: boolean };
/** Rust `Card` (`chat://approval`) */
export type Card = { chat?: string; turn: number; nonce: string; expiresInMs: number } & (
  | ({ kind: "files"; reason: string | null; paths: Grant[]; shown?: Shows; always?: "agents" | "runs" } & Seen)
  | ({ kind: "patch"; reason: string | null; paths: string[]; diff: string; always?: "agents" | "runs" } & Seen)
  | ({ kind: "mcp"; server: string; tool: string; arguments: string } & Seen)
);
/** Rust `Seen`: what the card could not show of its other texts: characters shown as ⟨U+XXXX⟩, and what a cut left out (absent: 0) */
export type Seen = { hidden?: number; cutLines?: number; cutBytes?: number };
export type CloseReason = "timeout" | "stopped" | "ended" | "released" | "quit";
/** Rust `ClosedPayload` (`chat://approval-closed`) */
export type ClosedPayload = { chat?: string; turn: number; nonce: string; reason: CloseReason };
/** What the owner answered (`chat_approve` decision); `reply`: declined by sending a message */
export type Answer = "once" | "chat" | "declined" | "reply";

/** `data-kind` of a line (UX/UI: state in data attributes) */
export type StepKind = "cmd" | "file" | "edit" | "web" | "mcp" | "blocked";
/** `data-state` of a line */
export type StepState = "running" | "done" | "failed" | "declined";

export type FileChange = { path: string; kind: string | null; diff: string };
export type Step = {
  row: "step";
  id: string;
  kind: StepKind;
  state: StepState;
  /** command: the command as Codex ran it (raw) */
  command?: string;
  exit?: number | null;
  /** command output: deltas while it runs, Codex's whole output once it ends */
  out: string;
  files?: FileChange[];
  query?: string;
  urls?: { title: string | null; url: string }[];
  /** Codex listed its results (a standalone search): else `urls` is not a count of pages */
  listed?: boolean;
  /** What the search did: `search`, `openPage` or `findInPage` (with its URL and the text looked for) */
  action?: { type: string | null; url: string | null; pattern: string | null } | null;
  server?: string;
  tool?: string;
  args?: string | null;
  result?: string[];
  error?: string | null;
  /** A saved chat's older step: its output or diffs were not kept (Rust keeps the newest 2 MB of a chat's history) */
  cut?: boolean;
  /** The turn ended (Stop, or an error) while this step ran: `failed`, but not a real failure, so it folds (S31) */
  stopped?: boolean;
  /** S10 PR 4, a file rule 3 refused with no card: its path and why (Rust's code) */
  path?: string;
  why?: string;
};
/** What Rust granted when you allowed (`chat_approve` `granted`): it checks the files again first (rule 3) */
export type Granted = "all" | "part" | "none";
/** `partial` / `recheck`: you allowed, and Rust granted only some files, or none */
export type LogHow = Answer | CloseReason | "partial" | "recheck";
/** The line a card leaves behind. `pending`: you answered and Rust has not said yet what came of it (`how` is your
 *  answer until then) */
export type LogLine = { row: "log"; id: string; kind: StepKind; how: LogHow; target: string; pending?: boolean };
/** S28: the line of a memory tool call, or of an All-chats card's answer. Made from what Thoth kept, never the model's words. */
export type MemRow = {
  row: "mem";
  id: string;
  /** `saved`: kept; `refused`: not saved (`error` is Rust's kind); `read`: one folded line for the turn; `cancelled`: you declined the card */
  how: "saved" | "refused" | "read" | "cancelled";
  text?: string;
  /** the memory's id, and whether it is in the folder's scope or all chats (what Undo needs) */
  memId?: string;
  scope?: "all" | "folder";
  /** saved after the turn read a file or a web page: the tag */
  outside?: boolean;
  error?: string;
  /** S36: a refused `rule_add`: its line is a rule line */
  rule?: boolean;
  count?: number;
  /** Undo took it away */
  gone?: boolean;
};
/** `at` (S29): how many answer parts came before the row did, so the screen shows it where it happened (none: before the text) */
export type Row = (Step | LogLine | MemRow) & { at?: number };
/** The saved line shows the memory up to this many characters (mock A) */
export const MEM_LINE_CHARS = 80;

/** Kept output per command: the tail (Rust caps each text it sends; this caps what deltas add up to) */
export const MAX_OUT = 256 * 1024;
/** Output lines a closed command shows before "Show all N lines" (mock A) */
export const TAIL_LINES = 4;

const str = (v: unknown): string | null => (typeof v === "string" ? v : null);
const keepTail = (s: string) => (s.length > MAX_OUT ? s.slice(s.length - MAX_OUT) : s);

function stateOf(status: string | null, phase: string, exit?: number | null): StepState {
  if (status === "declined") return "declined";
  if (status === "failed" || (typeof exit === "number" && exit !== 0)) return "failed";
  // a saved turn that was interrupted keeps its item `inProgress` (Codex 0.169.0): not done (Tester #80)
  if (status === "completed" || (phase === "completed" && status !== "inProgress")) return "done";
  return "running";
}

/** The step one activity changes, merged into `rows` (by item id; a new item goes at the end). A diff of the whole
 *  turn adds no line (each file change has its own diff). Unknown kinds change nothing. */
export function addActivity(rows: Row[], a: ActivityPayload): Row[] {
  if (a.kind === "diff" || typeof a.item !== "string") return rows;
  if (a.kind === "memory") return addMemory(rows, a);
  const at = rows.findIndex((r) => r.row === "step" && r.id === a.item);
  const old = at >= 0 ? (rows[at] as Step) : undefined;
  const d = a.detail ?? {};
  let next: Step | undefined;
  if (a.phase === "output") {
    if (a.kind !== "command") return rows;
    const base: Step = old ?? { row: "step", id: a.item, kind: "cmd", state: "running", out: "" };
    if (base.state !== "running") return rows; // a late piece after its end: the whole output already came
    next = { ...base, out: keepTail(base.out + (str(d.delta) ?? "")) };
  } else if (a.phase === "started" || a.phase === "completed") {
    const ended = a.phase === "completed";
    if (!ended && old && old.state !== "running") return rows; // started after completed: keep the end
    const base: Step = old ?? { row: "step", id: a.item, kind: "cmd", state: "running", out: "" };
    switch (a.kind) {
      case "command": {
        const exit = typeof d.exitCode === "number" ? d.exitCode : null;
        const state = stateOf(a.status, a.phase, exit);
        const whole = str(d.output);
        // Rust sends the whole output, or only its last 64 KiB from a line start (`outputCut`): then it is joined to the
        // pieces streamed before, so neither their start nor its last lines are lost (Lead's ruling, #76)
        const out = !ended || whole === null ? base.out : d.outputCut === true ? joinTail(base.out, whole) : whole;
        const cut = ended && d.outputCut === true && whole === "" && out === "";
        // a command that Thoth itself refused to run (Claude, S21) says why: the step's body shows it
        const why = state === "declined" ? str(d.why) : null;
        next = { ...base, kind: state === "declined" ? "blocked" : "cmd", state, command: str(d.command) ?? base.command ?? "", exit, out: keepTail(out), ...(cut && { cut }), ...(why !== null && { why }) };
        break;
      }
      case "fileChange": {
        const files = Array.isArray(d.changes)
          ? (d.changes as Record<string, unknown>[]).map((c) => ({ path: str(c?.path) ?? "", kind: str(c?.kind), diff: str(c?.diff) ?? "" }))
          : [];
        next = { ...base, kind: "edit", state: stateOf(a.status, a.phase), files: files.length > 0 || !base.files ? files : base.files, ...(d.diffsCut === true && { cut: true }) };
        break;
      }
      case "webSearch": {
        // Codex 0.169.0: `results` only from a standalone search (often null); `action` says what was done
        const listed = Array.isArray(d.results);
        const urls = listed
          ? (d.results as Record<string, unknown>[]).flatMap((r) => (str(r?.url) ? [{ title: str(r.title), url: str(r.url)! }] : []))
          : (base.urls ?? []);
        const act = d.action && typeof d.action === "object" ? (d.action as Record<string, unknown>) : null;
        const action = act ? { type: str(act.type), url: str(act.url), pattern: str(act.pattern) } : (base.action ?? null);
        next = { ...base, kind: "web", state: stateOf(a.status, a.phase), query: str(d.query) || base.query || "", urls, listed: listed || !!base.listed, action };
        break;
      }
      case "blocked": {
        // rule 3 refused a file Codex asked for, with no card: its path, and why in the step's body (S10 PR 4)
        next = { ...base, kind: "blocked", state: "declined", path: str(d.path) ?? "", why: str(d.why) ?? "other" };
        break;
      }
      case "mcpToolCall": {
        const result = Array.isArray(d.result) ? (d.result as unknown[]).flatMap((x) => (typeof x === "string" ? [x] : [])) : [];
        const error = str(d.error);
        const state = error ? "failed" : stateOf(a.status, a.phase);
        next = { ...base, kind: "mcp", state, server: str(d.server) ?? "", tool: str(d.tool) ?? "", args: str(d.arguments), result, error };
        break;
      }
      default:
        return rows;
    }
  } else return rows;
  delete next.stopped; // a real end that comes after the cut wins: a real failure is pinned again
  return at >= 0 ? rows.map((r, i) => (i === at ? next! : r)) : [...rows, next!];
}

/** S28: one memory call's line. Reads of a turn fold into one "Read N memories"; a call seen twice adds nothing. */
function addMemory(rows: Row[], a: ActivityPayload): Row[] {
  const d = a.detail ?? {};
  const id = `mem-${a.item}`;
  if (rows.some((r) => r.row === "mem" && r.id === id)) return rows;
  if (a.status === "declined") return [...rows, { row: "mem", id, how: "refused", error: str(d.error) ?? "other", ...(d.tool === "rule_add" ? { rule: true, text: str(d.text) ?? "" } : {}) }];
  if (typeof d.count === "number") {
    const n = Math.max(0, Math.floor(d.count));
    const at = rows.findIndex((r) => r.row === "mem" && r.how === "read");
    return at >= 0 ? rows.map((r, i) => (i === at && r.row === "mem" ? { ...r, count: (r.count ?? 0) + n } : r)) : [...rows, { row: "mem", id: "mem-read", how: "read", count: n }];
  }
  const memId = str(d.id);
  const text = str(d.text);
  if (memId === null || text === null) return rows;
  return [...rows, { row: "mem", id, how: "saved", text, memId, scope: d.scope === "all" ? "all" : "folder", outside: d.outside === true }];
}

/** The text a saved line shows: the memory up to `MEM_LINE_CHARS` characters (whole characters, "…" when cut) */
export function memLineText(text: string): string {
  const chars = Array.from(text);
  return chars.length > MEM_LINE_CHARS ? `${chars.slice(0, MEM_LINE_CHARS - 1).join("")}…` : text;
}

/** The streamed output with the end of the whole output after it: the end's lines already at the streamed end are
 *  not added again (the longest overlap wins); with no overlap the end follows on its own line. `tail` starts at a
 *  line start. */
export function joinTail(streamed: string, tail: string): string {
  if (streamed === "") return tail;
  // the overlap is at most `tail` long and starts at a line start of `streamed`
  for (let at = Math.max(0, streamed.length - tail.length); at < streamed.length; at++) {
    if (at > 0 && streamed[at - 1] !== "\n") continue;
    if (tail.startsWith(streamed.slice(at))) return streamed.slice(0, at) + tail;
  }
  return streamed + (streamed.endsWith("\n") ? "" : "\n") + tail;
}

/** How a turn ended, for its steps still running: `failed` when it ended in an error (Tester, #76) */
export type TurnEnd = "done" | "stopped" | "failed";
/** Every step still running is closed as it stands when its turn ends; a completed item that comes later still wins */
export const endSteps = (rows: Row[], how: TurnEnd): Row[] =>
  rows.some((r) => r.row === "step" && r.state === "running")
    ? rows.map((r) => (r.row === "step" && r.state === "running" ? { ...r, state: how === "done" ? "done" : "failed", ...(how !== "done" && { stopped: true }) } : r))
    : rows;

/** The command as the line shows it: Codex runs each one as `/bin/zsh -c '…'`; the line shows what is inside when
 *  that is the whole text and nothing in it is quoted again (else the raw text, as it ran) */
export function shownCommand(raw: string): string {
  const m = /^\/bin\/(?:zsh|bash|sh) -l?c '([^']*)'$/.exec(raw) ?? /^\/bin\/(?:zsh|bash|sh) -l?c "([^"\\$`]*)"$/.exec(raw);
  return m ? m[1] : raw;
}

/** Output lines: the last `TAIL_LINES` and how many there are (a trailing newline ends the last line, it adds none) */
export function outputLines(out: string): { all: string[]; tail: string[]; total: number } {
  const all = out === "" ? [] : out.replace(/\n$/, "").split("\n");
  return { all, tail: all.slice(-TAIL_LINES), total: all.length };
}

export type DiffLine = { cls: "d-add" | "d-del" | "d-at" | ""; text: string };
/** A unified diff's lines, each with the mock's class (file headers count as plain) */
export const diffLines = (diff: string): DiffLine[] =>
  (diff === "" ? [] : diff.replace(/\n$/, "").split("\n")).map((text) => ({
    text,
    cls: text.startsWith("+++") || text.startsWith("---") ? "" : text[0] === "+" ? "d-add" : text[0] === "-" ? "d-del" : text.startsWith("@@") ? "d-at" : "",
  }));

/** Lines added and taken out (file headers not counted). A new file's diff from Codex is its content: every line counts. */
export function diffStats(f: FileChange): { add: number; del: number } {
  const lines = diffLines(f.diff);
  if (f.kind === "add" && !lines.some((l) => l.cls === "d-at")) return { add: lines.length, del: 0 };
  if (f.kind === "delete" && !lines.some((l) => l.cls === "d-at")) return { add: 0, del: lines.length };
  return { add: lines.filter((l) => l.cls === "d-add").length, del: lines.filter((l) => l.cls === "d-del").length };
}

/** A path as a line shows it: relative to the chat's folder when it is inside it (mock A), else as it is */
export function shownPath(path: string, folder: string | null): string {
  if (!folder) return path;
  const base = folder.endsWith("/") ? folder : `${folder}/`;
  return path.startsWith(base) && path.length > base.length ? path.slice(base.length) : path;
}

const opened = (t: string | null | undefined) => t === "openPage" || t === "open_page";
const foundIn = (t: string | null | undefined) => t === "findInPage" || t === "find_in_page";

/** The last part of a path, as the line names a file and the chip a folder */
export const baseName = (path: string) => path.replace(/\/+$/, "").split("/").pop() || path;
/** A path as the screen shows it: the home folder is `~`, never its full path */
export const tilde = (path: string) => path.replace(/^\/Users\/[^/]+/, "~");

/** What one line says: its verb, what it acted on, and the end note (`bad`: the note shows as an error) */
export type StepView = { verb: string; target: string; meta: string; bad: boolean; add?: number; del?: number };
export function stepView(s: Step, folder: string | null = null): StepView {
  const L = T.step;
  const running = s.state === "running";
  switch (s.kind) {
    case "cmd":
    case "blocked": {
      if (s.kind === "blocked") return { verb: L.blocked, target: s.path !== undefined ? shownPath(s.path, folder) : shownCommand(s.command ?? ""), meta: "", bad: true };
      const target = shownCommand(s.command ?? "");
      if (running) return { verb: L.running, target, meta: "", bad: false };
      if (typeof s.exit === "number") return { verb: L.ran, target, meta: L.exit(s.exit), bad: s.state === "failed" };
      // failed with no exit code: it never finished (a Stop, or a turn that failed or was cut off), live or reopened (Tester T7, #80)
      if (s.state === "failed") return { verb: L.stopped, target, meta: L.unfinished, bad: true };
      return { verb: L.ran, target, meta: "", bad: false };
    }
    case "edit":
    case "file": {
      const files = s.files ?? [];
      const target = files.length === 1 ? shownPath(files[0].path, folder) : L.files(files.length);
      const sum = files.map(diffStats).reduce((a, b) => ({ add: a.add + b.add, del: a.del + b.del }), { add: 0, del: 0 });
      // diffs not kept: no "+0 −0"
      return { verb: L.edited, target, meta: "", bad: s.state === "failed" || s.state === "declined", ...(!s.cut && sum) };
    }
    case "web": {
      const a = s.action;
      if (opened(a?.type)) return { verb: running ? L.opening : L.opened, target: a?.url ?? "", meta: "", bad: false };
      if (foundIn(a?.type)) return { verb: L.foundIn, target: a?.pattern ?? "", meta: "", bad: false };
      // a count only when Codex listed the results; else nothing (never "0 pages")
      const n = (s.urls ?? []).length;
      return { verb: running ? L.searching : L.searched, target: s.query ?? "", meta: running || !s.listed || n === 0 ? "" : L.pages(n), bad: false };
    }
    case "mcp":
      return { verb: s.server ?? "", target: s.tool ?? "", meta: L.tool[s.state], bad: s.state === "failed" || s.state === "declined" };
  }
}

/** A line opens (has a body) when there is something to show in it */
export function hasBody(s: Step): boolean {
  switch (s.kind) {
    case "cmd":
      return true; // its output, or "No output"
    case "blocked":
      return s.out !== "" || s.why !== undefined || !!s.cut;
    case "edit":
    case "file":
      return !!s.cut || (s.files ?? []).some((f) => f.diff !== "");
    case "web":
      return (s.urls ?? []).length > 0 || (foundIn(s.action?.type) && !!s.action?.url);
    case "mcp":
      return !!s.args || (s.result ?? []).length > 0 || !!s.error;
  }
}

// ---- the card ----

/** What a card shows, from the request only (never Codex's words, except its reason, shown as a quote) */
export type CardView = {
  title: string;
  rows: [string, string][];
  diff?: string;
  args?: string;
  /** S21 (mock A), a Claude card: the title's second half (" in <folder>"), the file inside the folder as the title names it,
   *  its full path (kept for a tooltip and screen readers), the lines added and taken out, and the change as one diff */
  where?: string;
  file?: string;
  full?: string;
  add?: number;
  del?: number;
  lines?: CardLine[];
  /** The Edit changes every place its old text appears (the old card said so in a label) */
  everyPlace?: boolean;
  /** What the texts could not show, as the lines under the diff: hidden characters, then what a cut left out (old text, then new) */
  cuts?: string[];
  /** What the card's other texts (reason, MCP call, Codex diff) could not show: the lines that say so */
  notes?: string[];
  /** S17: the card has no "Allow for this chat" (the file is asked every time) and says why in its note */
  always?: { why: "agents" | "runs"; name: string };
  why: string | null;
  scope: string;
  /** Its log line: kind and what it was about */
  kind: StepKind;
  target: string;
};
/** A size as the card says it: 900 B, 16 KB, 1.5 MB */
export function sizeText(bytes: number): string {
  const n = (v: number) => String(Math.round(v * 10) / 10);
  return bytes < 1024 ? `${bytes} B` : bytes < 1024 * 1024 ? `${n(bytes / 1024)} KB` : `${n(bytes / 1024 / 1024)} MB`;
}
const cutLine = (p: Pick<Part, "cutLines" | "cutBytes">, by?: string): string | null => (p.cutLines > 0 ? T.ask.cut(p.cutLines, sizeText(p.cutBytes), by) : p.cutBytes > 0 ? T.ask.cutBytes(sizeText(p.cutBytes), by) : null);
/** The lines a Codex card says of what it could not show (none: no key, so the card's view stays as it was) */
const notes = (s: Seen, verb: "use" | "write" | "send"): { notes?: string[] } => {
  const n = [s.hidden ? T.ask.hidden(s.hidden) : null, cutLine({ cutLines: s.cutLines ?? 0, cutBytes: s.cutBytes ?? 0 }, `${T.engine.codex} will ${verb}`)].filter((l): l is string => l !== null);
  return n.length > 0 ? { notes: n } : {};
};
const partNotes = (p: Part): string[] => [p.hidden ? T.ask.hidden(p.hidden) : null, cutLine(p)].filter((l): l is string => l !== null);

/** No "Allow for this chat", and why: the file's name, or "one of these files" */
const asked = (why: "agents" | "runs" | undefined, paths: string[]): Pick<CardView, "always"> =>
  why ? { always: { why, name: paths.length === 1 ? baseName(paths[0]) : T.ask.someFile } } : {};

/** A file card's title says "outside <folder>" only when none of its files is inside the chat's folder */
function filesTitle(paths: string[], access: "read" | "write", folder: string, folderPath: string | null): string {
  const inside = paths.some((p) => shownPath(p, folderPath) !== p);
  const A = T.ask;
  if (paths.length > 1) return inside ? A.useSomeFiles(paths.length) : A.useFiles(paths.length, folder);
  if (access === "write") return (inside ? A.writeFileIn : A.writeFile)(folder);
  return (inside ? A.readFileIn : A.readFile)(folder);
}

export function cardView(c: Card, folder: string, folderPath: string | null = null): CardView {
  const A = T.ask;
  if (c.kind === "mcp") {
    return { title: A.tool, rows: [[A.server, c.server], [A.toolName, c.tool]], args: c.arguments, ...notes(c, "send"), why: null, scope: A.scope.tool, kind: "mcp", target: `${c.server} · ${c.tool}` };
  }
  if (c.kind === "patch") {
    const one = c.paths.length === 1;
    return {
      title: filesTitle(c.paths, "write", folder, folderPath),
      rows: c.paths.map((p) => [A.write, p]),
      diff: c.diff,
      ...notes(c, "write"),
      ...asked(c.always, c.paths),
      why: c.reason,
      scope: one ? A.scope.file : A.scope.files,
      kind: "edit",
      target: c.paths.join(", "),
    };
  }
  const one = c.paths.length === 1;
  if (c.shown && one) {
    // S17: a Claude card: the file is inside the folder and the card shows the text Claude writes, the one the app checked
    const { old, new: text, all } = c.shown;
    const full = c.paths[0].path;
    const file = shownPath(full, folderPath);
    const d = cardDiff(old, text);
    return {
      title: `${old ? A.edit : A.write} ${file}`,
      where: A.in(folder),
      rows: [],
      file,
      full,
      add: d.add,
      del: d.del,
      lines: d.lines,
      ...(old && all && { everyPlace: true }),
      cuts: [...(old ? partNotes(old) : []), ...partNotes(text)],
      always: c.always ? { why: c.always, name: baseName(full) } : undefined,
      why: null, // no reason shown on a Claude card, so no notes about it either (its own texts carry theirs)
      scope: A.scope.file,
      kind: old ? "edit" : "file",
      target: full,
    };
  }
  return {
    title: filesTitle(c.paths.map((g) => g.path), c.paths[0].access, folder, folderPath),
    rows: c.paths.map((g) => [g.access === "write" ? A.write : A.read, g.path]),
    ...notes(c, "use"),
    ...asked(c.always, c.paths.map((g) => g.path)),
    why: c.reason,
    scope: one ? A.scope.file : A.scope.files,
    kind: "file",
    target: c.paths.map((g) => g.path).join(", "),
  };
}

/** The line a card leaves behind once answered or closed */
export function logLine(c: Card, how: LogHow, folder: string, pending = false): LogLine {
  const v = cardView(c, folder);
  return { row: "log", id: `card-${c.nonce}`, kind: v.kind, how, target: v.target, ...(pending ? { pending } : {}) };
}

export const logText = (l: LogLine) => (l.pending ? T.step.log.pending : T.step.log[l.how]);
/** `data-state` of a log line */
export const logState = (l: LogLine): StepState => (l.pending ? "running" : l.how === "once" || l.how === "chat" || l.how === "partial" ? "done" : "declined");

/** The line after Rust answered your Allow: `part` or `none` when it granted less than you allowed, else as you answered */
export function grantedHow(how: Answer, granted: Granted | null | undefined): LogHow {
  if (how !== "once" && how !== "chat") return how;
  return granted === "part" ? "partial" : granted === "none" ? "recheck" : how;
}

/** The `chat_approve` decision for an answer (`reply` declines; the message then goes to Codex as a steer) */
export const decisionOf = (a: Answer): "once" | "chat" | "decline" => (a === "once" || a === "chat" ? a : "decline");

/** A card that came in for this chat, unless it is already shown or answered (one-shot by nonce) */
export function addCard(cards: Card[], c: Card, done: ReadonlySet<string>): Card[] {
  if (typeof c?.nonce !== "string" || done.has(c.nonce) || cards.some((x) => x.nonce === c.nonce)) return cards;
  return [...cards, c];
}

// ---- the folder chip ----

/** The line under the chip when a folder was refused, or could not be used */
/** Why a folder could not be used, as one sentence */
export function refusedWhy(e: { kind?: string; why?: string } | undefined, provider: "codex" | "claude" = "codex"): string {
  const W = T.folder.why as Record<string, string>;
  const other = provider === "claude" ? T.engine.codex : T.engine.claude; // S17: who holds a folder in use
  return e?.kind === "folder_in_use" ? T.folder.inUse(other) : e?.kind === "folder_refused" && e.why && Object.hasOwn(W, e.why) ? W[e.why] : provider === "claude" ? W.otherClaude : W.other;
}

export function refusedText(path: string, e: { kind?: string; why?: string } | undefined, provider: "codex" | "claude" = "codex", current: string | null = null): string {
  const other = provider === "claude" ? T.engine.codex : T.engine.claude;
  const why = refusedWhy(e, provider);
  const line = T.folder.refused(baseName(path), tilde(path), why);
  return current ? `${line} ${path === current ? T.folder.stays(other) : T.folder.still(baseName(current))}` : line;
}

/** S35: why the bot's own folder was not used. A refusal for its name (private_name, pattern_name) keeps its own words */
export function ownWhy(e: { kind?: string; why?: string; path?: string }, provider: "codex" | "claude" = "codex"): string {
  if (e.kind !== "bot_folder") return refusedWhy(e, provider);
  const W = T.folder.own.why;
  if (e.why === "parent") return W.parent;
  if (e.why === "replaced" && e.path) return W.replaced(tilde(e.path));
  if (e.why === "in_use") return W.inUse(provider === "claude" ? T.engine.codex : T.engine.claude);
  return e.why === "record" ? W.record : W.make;
}

// ---- saved folder chats in the list (`chat_folders`) ----

/** Rust `FolderList`: the app's saved folder chats, newest first; `partial`: listing ran out of time */
export type FolderRow = ChatRow & { folder: string };
export type FolderList = { chats: FolderRow[]; partial: boolean };

/**
 * The list with the folder chats (and saved Claude chats) placed among its rows by `updatedAt` (newest first). The
 * Codex text-only rows come a page at a time, so a folder chat older than the last loaded row waits (`left`) until the page it belongs in has loaded,
 * or every page has (`complete`). A chat already in the list is not added again.
 */
export function placeFolderChats<R extends ChatRow>(rows: ChatRow[], folders: R[], complete: boolean): { rows: ChatRow[]; left: R[] } {
  if (folders.length === 0) return { rows, left: folders };
  const have = new Set(rows.map((r) => r.chat));
  const floor = rows.length > 0 ? rows[rows.length - 1].updatedAt : complete ? -Infinity : Infinity;
  const out = [...rows];
  const left: R[] = [];
  for (const f of [...folders].sort((a, b) => b.updatedAt - a.updatedAt)) {
    if (have.has(f.chat)) continue;
    if (!complete && f.updatedAt < floor) {
      left.push(f);
      continue;
    }
    have.add(f.chat);
    const at = out.findIndex((r) => r.updatedAt < f.updatedAt);
    if (at < 0) out.push(f);
    else out.splice(at, 0, f);
  }
  return { rows: out.length === rows.length ? rows : out, left };
}
