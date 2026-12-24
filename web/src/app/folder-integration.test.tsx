// S10 PR 3 logic tests: a folder chat's steps, the Allow / Decline card and the folder chip (folder.ts, Steps.tsx,
// AskCard.tsx, FolderChip.tsx, their wiring in ChatPane.tsx and Chats.tsx). A fake Tauri stands in for Rust; never Codex.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { ChatPane } from "./ChatPane.tsx";
import { MCP_RECHECKS, MCP_RECHECK_MS } from "../features/folder/McpChip.tsx";
import { scopedApi } from "./Chats.tsx";
import { type Api, PIECE } from "../features/chat/chat.ts";
import { T } from "../copy/strings.ts";
import {
  type ActivityPayload, type Card, type Row, type Step, ACTIVITY, APPROVAL, APPROVAL_CLOSED, FOLDER_RESTARTED, MAX_OUT, addActivity, addCard, cardView, decisionOf, diffStats,
  endSteps, hasBody, joinTail, logLine, outputLines, placeFolderChats, refusedText, shownCommand, shownPath, stepView,
} from "../features/folder/folder.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const DIR = "/Users/x/Projects/demo-app";
const act_ = (p: Partial<ActivityPayload> & Pick<ActivityPayload, "item" | "kind" | "phase">): ActivityPayload => ({ turn: 1, status: null, detail: {}, ...p });
const cmd = (phase: ActivityPayload["phase"], detail: Record<string, unknown>, status: string | null = null, item = "c1") => act_({ item, kind: "command", phase, status, detail });
const step = (rows: Row[], id = "c1") => rows.find((r) => r.row === "step" && r.id === id) as Step;

describe("steps (folder.ts)", () => {
  test("a command: started, output pieces, then Codex's whole output and exit code replace them", () => {
    let rows: Row[] = [];
    rows = addActivity(rows, cmd("started", { command: "/bin/zsh -c 'npm test'", cwd: DIR, exitCode: null, output: null }, "inProgress"));
    expect(step(rows)).toMatchObject({ kind: "cmd", state: "running", command: "/bin/zsh -c 'npm test'", out: "" });
    rows = addActivity(rows, cmd("output", { delta: "line2\n" }));
    rows = addActivity(rows, cmd("output", { delta: "line3\n" }));
    expect(step(rows).out).toBe("line2\nline3\n");
    expect(stepView(step(rows))).toMatchObject({ verb: T.step.running, target: "npm test", meta: "" });
    rows = addActivity(rows, cmd("completed", { command: "/bin/zsh -c 'npm test'", exitCode: 3, output: "line1\nline2\nline3\n" }, "failed"));
    expect(step(rows)).toMatchObject({ state: "failed", exit: 3, out: "line1\nline2\nline3\n" }); // the first line came only here (probe 2)
    expect(stepView(step(rows))).toMatchObject({ verb: T.step.ran, meta: "exit 3", bad: true });
    // late pieces and a late start change nothing once it ended (6c below: a cut whole output)
    expect(addActivity(rows, cmd("output", { delta: "late" }))).toBe(rows);
    expect(addActivity(rows, cmd("started", { command: "x" }, "inProgress"))).toBe(rows);
    expect(rows).toHaveLength(1);
  });

  test("a cut output (outputCut): its end is joined to the streamed pieces by overlap; exit 3 with lines that never streamed keeps them; a real output that starts with … is whole (Lead, #76)", () => {
    const deltas = Array.from({ length: 9000 }, (_, i) => `line ${i}`).join("\n") + "\n"; // ~85 KB streamed
    const whole = deltas + "FAIL src/report.test.ts\nTests: 1 failed\n"; // two last lines came only with the end
    const tail = whole.slice(whole.length - 64 * 1024).replace(/^[^\n]*\n/, ""); // Rust: the last 64 KiB from a line start
    let rows = addActivity([], cmd("started", { command: "npm test" }, "inProgress"));
    rows = addActivity(rows, cmd("output", { delta: deltas }));
    const t0 = performance.now();
    const done = addActivity(rows, cmd("completed", { command: "npm test", exitCode: 3, output: tail, outputCut: true }, "failed"));
    const ms = performance.now() - t0;
    expect(step(done)).toMatchObject({ state: "failed", exit: 3, out: whole });
    expect(outputLines(step(done).out).tail.slice(-2)).toEqual(["FAIL src/report.test.ts", "Tests: 1 failed"]);
    expect(ms).toBeLessThan(50);
    // nothing streamed: the end is what there is; streamed pieces with no overlap: the end follows on its own line
    expect(joinTail("", "b\n")).toBe("b\n");
    expect(joinTail("a", "c\nd\n")).toBe("a\nc\nd\n");
    expect(joinTail("x\nb\nc\n", "b\nc\nd\n")).toBe("x\nb\nc\nd\n");
    expect(joinTail("b\nc\n", "b\nc\n")).toBe("b\nc\n");
    expect(joinTail("ab\nc\n", "b\nc\n")).toBe("ab\nc\nb\nc\n"); // only at a line start
    // not cut: the whole output replaces the pieces, also when it starts with "…"
    const real = addActivity(rows, cmd("completed", { command: "npm test", exitCode: 0, output: "…loading\ndone\n", outputCut: false }, "completed"));
    expect(step(real).out).toBe("…loading\ndone\n");
  });

  test("a declined command is Blocked; exit 0 is done; unknown kinds and the turn's diff add no line", () => {
    const blocked = addActivity([], cmd("completed", { command: "curl https://example.com", exitCode: null, output: "" }, "declined"));
    expect(step(blocked)).toMatchObject({ kind: "blocked", state: "declined" });
    expect(stepView(step(blocked))).toMatchObject({ verb: T.step.blocked, bad: true });
    const ok = addActivity([], cmd("completed", { command: "ls", exitCode: 0, output: "a\n" }, "completed"));
    expect(stepView(step(ok))).toMatchObject({ meta: "exit 0", bad: false });
    expect(addActivity(ok, act_({ item: "t1", kind: "diff", phase: "updated", detail: { diff: "x" } }))).toBe(ok);
    expect(addActivity(ok, act_({ item: "x", kind: "other" as never, phase: "started" }))).toBe(ok);
    expect(addActivity(ok, act_({ item: "x", kind: "command", phase: "weird" as never }))).toBe(ok);
  });

  test("Claude's commands (S21): a command Thoth refused says why; a stopped one is failed with no exit; an exit code is Ran, as Codex's", () => {
    const why = { command: "ls /etc", cwd: "/etc", exitCode: null, durationMs: null, output: null, outputCut: false, why: "command" };
    const refused = addActivity([], cmd("completed", why, "declined"));
    expect(step(refused)).toMatchObject({ kind: "blocked", state: "declined", why: "command", command: "ls /etc" });
    expect(T.step.blockedWhy.command).toBe("This command wasn’t run. Commands run only in this chat’s folder, with no network.");
    // the turn's time, the disk and a command that could not start each have their own words (UX/UI, S21 PR 5/7)
    const words = {
      command_time: "This command wasn’t run. This turn has used its 30 minutes for commands. Send a new message to run more.",
      command_disk: "This command wasn’t run. The Mac has less than 2 GB of free disk space.",
      command_failed: "This command wasn’t run. Thoth couldn’t start it safely.",
    };
    for (const [code, text] of Object.entries(words)) {
      expect(step(addActivity([], cmd("completed", { ...why, why: code }, "declined"))).why).toBe(code);
      expect(T.step.blockedWhy[code]).toBe(text);
    }
    // Codex's declined command carries no why: its body is as it was
    expect(step(addActivity([], cmd("completed", { command: "rm x", exitCode: null, output: "" }, "declined"))).why).toBeUndefined();
    // a why is read only on a declined command
    expect(step(addActivity([], cmd("completed", { command: "ls", exitCode: 0, output: "", why: "command" }, "completed"))).why).toBeUndefined();
    // started, a piece, then ended by Thoth (a limit or the owner's Stop): failed, no exit code
    let rows = addActivity([], cmd("started", { command: "sleep 99", cwd: "/p", exitCode: null, durationMs: null, output: null, outputCut: false }, "inProgress"));
    rows = addActivity(rows, cmd("output", { delta: "waiting\n" }));
    rows = addActivity(rows, cmd("completed", { command: "sleep 99", cwd: "/p", exitCode: null, durationMs: 120000, output: "waiting\n", outputCut: false }, "failed"));
    expect(step(rows)).toMatchObject({ kind: "cmd", state: "failed", exit: null, out: "waiting\n" });
    expect(stepView(step(rows))).toMatchObject({ verb: T.step.stopped, bad: true });
    // a code other than 0 is a command that ran to its end: the line says the code
    const three = addActivity([], cmd("completed", { command: "false", cwd: "/p", exitCode: 3, durationMs: 4, output: "", outputCut: false }, "completed"));
    expect(stepView(step(three))).toMatchObject({ meta: "exit 3", bad: true });
  });

  test("output is kept to its last MAX_OUT characters; the line shows the last 4 lines and the count", () => {
    let rows = addActivity([], cmd("started", { command: "yes" }, "inProgress"));
    rows = addActivity(rows, cmd("output", { delta: "y\n".repeat(MAX_OUT) }));
    expect(step(rows).out.length).toBe(MAX_OUT);
    expect(outputLines("a\nb\nc\nd\ne\nf\n")).toEqual({ all: ["a", "b", "c", "d", "e", "f"], tail: ["c", "d", "e", "f"], total: 6 });
    expect(outputLines("")).toEqual({ all: [], tail: [], total: 0 });
  });

  test("the command's shell wrapper is taken off only when nothing inside is quoted again", () => {
    expect(shownCommand("/bin/zsh -c 'npm test'")).toBe("npm test");
    expect(shownCommand("/bin/bash -lc 'ls -la'")).toBe("ls -la");
    expect(shownCommand(`/bin/zsh -c "echo hi"`)).toBe("echo hi");
    expect(shownCommand(`/bin/zsh -c "echo $HOME"`)).toBe(`/bin/zsh -c "echo $HOME"`);
    expect(shownCommand(`/bin/zsh -c 'a' ; rm x '`)).toBe(`/bin/zsh -c 'a' ; rm x '`);
    expect(shownCommand("npm test")).toBe("npm test");
  });

  test("a file change: its files and +/− counts; web search: query and pages; MCP: server, tool and its result", () => {
    const diff = "--- a/x\n+++ b/x\n@@ -1,2 +1,2 @@\n-old\n+new\n+more\n ctx\n";
    let rows = addActivity([], act_({ item: "f1", kind: "fileChange", phase: "started", status: "inProgress", detail: { changes: [{ path: `${DIR}/x`, kind: "update", diff }] } }));
    rows = addActivity(rows, act_({ item: "f1", kind: "fileChange", phase: "completed", status: "completed", detail: { changes: [{ path: `${DIR}/x`, kind: "update", diff }] } }));
    expect(stepView(step(rows, "f1"))).toMatchObject({ verb: T.step.edited, target: `${DIR}/x`, add: 2, del: 1 });
    expect(stepView(step(rows, "f1"), DIR).target).toBe("x"); // inside the chat's folder: named from there (mock A)
    expect([shownPath(`${DIR}/src/week.ts`, DIR), shownPath(`${DIR}-other/a`, DIR), shownPath(DIR, DIR), shownPath("/etc/x", DIR), shownPath("/a", null)]).toEqual(["src/week.ts", `${DIR}-other/a`, DIR, "/etc/x", "/a"]);
    expect(diffStats({ path: "n", kind: "add", diff: "a\nb\n" })).toEqual({ add: 2, del: 0 }); // a new file's diff is its content
    rows = addActivity(rows, act_({ item: "w1", kind: "webSearch", phase: "started", status: null, detail: { query: "", results: [] } }));
    expect(stepView(step(rows, "w1"))).toMatchObject({ verb: T.step.searching, meta: "" });
    rows = addActivity(rows, act_({ item: "w1", kind: "webSearch", phase: "completed", status: null, detail: { query: "iana", results: [{ title: "IANA", url: "https://www.iana.org/" }, { title: null, url: null }] } }));
    expect(step(rows, "w1").urls).toEqual([{ title: "IANA", url: "https://www.iana.org/" }]);
    expect(stepView(step(rows, "w1"))).toMatchObject({ verb: T.step.searched, target: "iana", meta: "1 page" });
    rows = addActivity(rows, act_({ item: "m1", kind: "mcpToolCall", phase: "completed", status: "completed", detail: { server: "demo", tool: "echo", arguments: '{"text":"hi"}', result: ["hi"], error: null } }));
    expect(stepView(step(rows, "m1"))).toMatchObject({ verb: "demo", target: "echo", meta: "done", bad: false });
    rows = addActivity(rows, act_({ item: "m2", kind: "mcpToolCall", phase: "completed", status: "completed", detail: { server: "demo", tool: "echo", arguments: null, result: [], error: "boom" } }));
    expect(step(rows, "m2").state).toBe("failed");
    expect(rows.map((r) => r.row === "step" && r.kind)).toEqual(["edit", "web", "mcp", "mcp"]);
  });

  test("web search (Codex 0.169.0): no `results` is no count, never \"0 pages\"; an opened page or a search in a page shows its URL", () => {
    const web = (item: string, detail: Record<string, unknown>) => step(addActivity([], act_({ item, kind: "webSearch", phase: "completed", status: null, detail })), item);
    const plain = web("w1", { query: "iso week number january", results: null, action: { type: "search", url: null, pattern: null } });
    expect(stepView(plain)).toMatchObject({ verb: T.step.searched, target: "iso week number january", meta: "" });
    expect(hasBody(plain)).toBe(false);
    expect(stepView(web("w2", { query: "x", results: [], action: null })).meta).toBe(""); // listed, but none
    const page = web("w3", { query: "", results: null, action: { type: "openPage", url: "https://www.iana.org/", pattern: null } });
    expect(stepView(page)).toMatchObject({ verb: T.step.opened, target: "https://www.iana.org/", meta: "" });
    const find = web("w4", { query: "", results: null, action: { type: "findInPage", url: "https://www.iana.org/", pattern: "week" } });
    expect(stepView(find)).toMatchObject({ verb: T.step.foundIn, target: "week" });
    expect(hasBody(find)).toBe(true);
  });

  test("when the turn ends, a step still running ends as it stands (done, or failed after Stop)", () => {
    const rows = addActivity([], cmd("started", { command: "sleep 9" }, "inProgress"));
    expect(step(endSteps(rows, "stopped")).state).toBe("failed");
    expect(step(endSteps(rows, "done")).state).toBe("done");
    const ended = endSteps(rows, "done");
    expect(endSteps(ended, "done")).toBe(ended);
  });
});

const files = (paths: [string, "read" | "write"][], nonce = "n1"): Card => ({ chat: "c", turn: 1, nonce, expiresInMs: 300_000, kind: "files", reason: "I need the shared config.", paths: paths.map(([path, access]) => ({ path, access })) });
const mcp = (nonce = "m1"): Card => ({ chat: "c", turn: 1, nonce, expiresInMs: 300_000, kind: "mcp", server: "github", tool: "create_issue", arguments: '{"repo":"a/b"}' });
const patch = (nonce = "p1"): Card => ({ chat: "c", turn: 1, nonce, expiresInMs: 300_000, kind: "patch", reason: null, paths: ["/Users/x/Projects/shared/ts.json"], diff: "@@ -1 +1 @@\n-a\n+b\n" });

describe("cards (folder.ts)", () => {
  test("what a card shows comes from the request: titles, rows, raw diff or arguments, the reason only as a quote", () => {
    expect(cardView(files([["/Users/x/a.txt", "read"]]), "demo-app")).toMatchObject({ title: T.ask.readFile("demo-app"), rows: [[T.ask.read, "/Users/x/a.txt"]], why: "I need the shared config.", scope: T.ask.scope.file, kind: "file" });
    expect(cardView(files([["/Users/x/a.txt", "write"]]), "demo-app").title).toBe(T.ask.writeFile("demo-app"));
    expect(cardView(files([["/a", "read"], ["/b", "write"]]), "demo-app")).toMatchObject({ title: T.ask.useFiles(2, "demo-app"), rows: [[T.ask.read, "/a"], [T.ask.write, "/b"]], scope: T.ask.scope.files, target: "/a, /b" });
    expect(cardView(patch(), "demo-app")).toMatchObject({ title: T.ask.writeFile("demo-app"), diff: "@@ -1 +1 @@\n-a\n+b\n", why: null, kind: "edit" });
    expect(cardView(mcp(), "demo-app")).toMatchObject({ title: T.ask.tool, rows: [[T.ask.server, "github"], [T.ask.toolName, "create_issue"]], args: '{"repo":"a/b"}', why: null, scope: T.ask.scope.tool, target: "github · create_issue" });
  });

  test("a file card says outside the folder only when every file is, compared part by part", () => {
    const dir = "/Users/x/demo-app";
    const title = (c: Card) => cardView(c, "demo-app", dir).title;
    const at = (...paths: string[]): Card => ({ ...patch(), paths } as Card);
    expect(title(at(`${dir}/AGENTS.md`))).toBe("Write a file in demo-app");
    expect(title(files([[`${dir}/a`, "read"]]))).toBe("Read a file in demo-app");
    expect(title(at(`${dir}/AGENTS.md`, "/Users/x/b"))).toBe("Use 2 files");
    expect(title(files([["/a", "read"], [`${dir}/b`, "write"]]))).toBe("Use 2 files");
    expect(title(at("/Users/x/a", "/Users/x/b"))).toBe("Use 2 files outside demo-app");
    expect(title(at(`${dir}-2/a`))).toBe("Write a file outside demo-app");
  });

  test("a card turns into one line; the decision sent for each answer; a nonce shows once", () => {
    expect(logLine(mcp(), "chat", "demo-app")).toEqual({ row: "log", id: "card-m1", kind: "mcp", how: "chat", target: "github · create_issue" });
    expect(["once", "chat", "declined", "reply"].map((a) => decisionOf(a as never))).toEqual(["once", "chat", "decline", "decline"]);
    const one = addCard([], mcp(), new Set());
    expect(addCard(one, mcp(), new Set())).toBe(one);
    expect(addCard([], mcp(), new Set(["m1"]))).toEqual([]);
    expect(addCard([], { turn: 1 } as Card, new Set())).toEqual([]);
  });

  test("a refused folder says why, by the rule Rust names; anything else says Codex couldn't start there", () => {
    expect(refusedText("/Users/x/link", { kind: "folder_refused", why: "symlink" })).toBe(`link (~/link). ${T.folder.why.symlink}`);
    expect(refusedText("/Users/x/.ssh", { kind: "folder_refused", why: "hidden_home" })).toBe(`.ssh (~/.ssh). ${T.folder.why.hidden_home}`);
    expect(refusedText("/x", { kind: "folder_refused", why: "toString" })).toBe(`x (/x). ${T.folder.why.other}`);
    expect(refusedText("/x", { kind: "folder_refused", why: "private_name" })).toBe("x (/x). Codex can’t start here: a private folder in your home folder has a name Thoth can’t protect."); // I102
    expect(refusedText("/x[1]", { kind: "folder_refused", why: "pattern_name" })).toBe("x[1] (/x[1]). Codex can’t work in a folder whose path has [ ] * ? { } or \\. Rename it, or choose another folder.");
    expect(refusedText("/x", { kind: "folder_refused", why: "system" }, "codex", "/Users/x/old")).toBe(`x (/x). ${T.folder.why.system} ${T.folder.still("old")}`); // the chip stays on the old folder
    expect(refusedText("/x", { kind: "timeout" })).toBe(`x (/x). ${T.folder.why.other}`);
    expect(refusedText("/x", { kind: "folder_refused", why: "missing" })).toBe("x (/x). This folder can’t be found.");
  });
});

// ---- the screen ----

type Pending = { cmd: string; args?: Record<string, unknown>; resolve: (v: unknown) => void; reject: (e: unknown) => void };
function fake() {
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const pending: Pending[] = [];
  const handlers = new Map<string, ((e: { payload: unknown }) => void)[]>();
  let turns = 0;
  const api: Api = {
    invoke: <T,>(cmd: string, args?: Record<string, unknown>) => {
      calls.push([cmd, args]);
      if (cmd === "chat_send") turns++;
      return new Promise<T>((resolve, reject) => pending.push({ cmd, args, resolve: resolve as (v: unknown) => void, reject }));
    },
    listen: async (event, handler) => {
      const list = handlers.get(event) ?? [];
      list.push(handler as (e: { payload: unknown }) => void);
      handlers.set(event, list);
      return () => handlers.set(event, (handlers.get(event) ?? []).filter((h) => h !== handler));
    },
  };
  const take = (cmd: string) => {
    const at = pending.findIndex((p) => p.cmd === cmd);
    if (at < 0) throw new Error(`no pending ${cmd}`);
    return pending.splice(at, 1)[0];
  };
  return {
    api,
    calls,
    has: (cmd: string) => pending.some((p) => p.cmd === cmd),
    count: (cmd: string) => calls.filter(([c]) => c === cmd).length,
    last: (cmd: string) => calls.filter(([c]) => c === cmd).at(-1)?.[1],
    resolve: async (cmd: string, value: unknown = null) => {
      const p = take(cmd);
      if (cmd === "chat_send") value = Array.isArray(value) ? { turn: turns, text: value.join("\n\n"), parts: value } : { turn: turns, text: String(value ?? "answer"), parts: [String(value ?? "answer")] };
      await act(async () => p.resolve(value));
    },
    reject: async (cmd: string, kind: string, extra: object = {}) => {
      const p = take(cmd);
      await act(async () => p.reject({ kind, message: "SECRET", ...(cmd === "chat_send" ? { turn: turns } : {}), ...extra }));
    },
    emit: async (event: string, payload: unknown) => act(async () => (handlers.get(event) ?? []).forEach((h) => h({ payload }))),
    turn: () => turns,
  };
}

let root: Root;
let host: HTMLDivElement;
let tauri: ReturnType<typeof fake>;
const $ = <E extends Element = HTMLElement>(sel: string) => host.querySelector<E>(sel);
const $$ = (sel: string) => [...host.querySelectorAll<HTMLElement>(sel)];
const box = () => $<HTMLTextAreaElement>("textarea")!;
const status = () => $("header .status")!;
/** Steps live in the fold under the reply (closed by default): open every closed one, then read */
const unfold = () => {
  for (const s of $$("[data-testid=fold] > summary[aria-expanded=false]")) act(() => s.click());
};
const lines = () => (unfold(), $$("[data-testid=step], [data-testid=step-log]").map((e) => [e.dataset.kind, e.dataset.state, e.querySelector(".verb")!.textContent, e.querySelector(".tgt")!.textContent]));

async function mount(opening?: string) {
  tauri = fake();
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  await act(async () => root.render(<ChatPane api={tauri.api} opening={opening} />));
}
/** A new chat that Rust started in DIR (the last folder) */
async function folderChat(folder: string | undefined = DIR) {
  await mount();
  await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0, folder });
}
async function type(value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!;
  await act(async () => {
    set.call(box(), value);
    box().dispatchEvent(new Event("input", { bubbles: true }));
  });
}
async function key(target: EventTarget, k: string, init: KeyboardEventInit = {}) {
  const e = new KeyboardEvent("keydown", { key: k, bubbles: true, cancelable: true, ...init });
  await act(async () => target.dispatchEvent(e));
  return e;
}
async function click(el: Element | null | undefined) {
  expect(el).toBeTruthy();
  await act(async () => (el as HTMLElement).click());
}
async function send(text: string) {
  await type(text);
  await key(box(), "Enter");
}
const card = (c: Partial<Card> = {}) => tauri.emit(APPROVAL, { ...files([[`/Users/x/Projects/shared/ts.json`, "write"]]), turn: tauri.turn(), ...c });

beforeEach(() => vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] }));
afterEach(async () => {
  await act(async () => root?.unmount());
  host?.remove();
  vi.useRealTimers();
});

describe("a folder chat's turn", () => {
  test("the empty chat names its folder; steps show as lines; a running step is open, a finished one closed", async () => {
    await folderChat();
    expect($("main .blank p")!.textContent).toBe(T.folder.emptyFolder("demo-app"));
    await send("run the tests");
    await tauri.emit(ACTIVITY, { chat: "c", ...cmd("started", { command: "/bin/zsh -c 'npm test'" }, "inProgress"), turn: 1 });
    await tauri.emit(ACTIVITY, { chat: "c", ...cmd("output", { delta: "PASS a\nRUNS b\n" }), turn: 1 });
    expect(lines()).toEqual([["cmd", "running", T.step.running, "npm test"]]);
    const run = $<HTMLDetailsElement>("details.step")!;
    expect(run.open).toBe(true);
    expect(run.querySelector("pre.live")!.textContent).toBe("PASS a\nRUNS b");
    await tauri.emit(ACTIVITY, { ...cmd("completed", { command: "/bin/zsh -c 'npm test'", exitCode: 0, output: "1\n2\n3\n4\n5\n6\n" }, "completed"), turn: 1 });
    expect(run.open).toBe(true); // it keeps how it was
    expect(run.querySelector("pre")!.textContent).toBe("3\n4\n5\n6");
    await click(run.querySelector("button.lines"));
    expect(run.querySelector("button.lines")!.textContent).toBe(T.step.showLess);
    expect(run.querySelector("pre")!.textContent).toBe("1\n2\n3\n4\n5\n6");
    await tauri.emit(ACTIVITY, act_({ item: "w1", kind: "webSearch", phase: "completed", turn: 1, detail: { query: "iana", results: [{ title: "IANA", url: "https://www.iana.org/" }] } }));
    const web = $$("details.step")[1] as HTMLDetailsElement;
    expect(web.open).toBe(false); // finished when it came: closed until clicked
    expect(web.querySelector(".step-body")!.textContent).toBe(""); // its body is drawn only once opened
    expect(lines()[1]).toEqual(["web", "done", T.step.searched, "iana"]);
    await tauri.resolve("chat_send", "Done.");
    expect($$(".codex").at(-1)!.textContent).toContain("Done.");
  });

  test("a start of an older turn, or after its turn ended, is dropped", async () => {
    await folderChat();
    await send("one");
    await tauri.resolve("chat_send");
    await tauri.emit(ACTIVITY, { ...cmd("started", { command: "late" }, "inProgress"), turn: 1 });
    await send("two");
    await tauri.emit(ACTIVITY, { ...cmd("started", { command: "old" }, "inProgress", "c0"), turn: 1 });
    expect(lines()).toEqual([]);
  });

  test("a card: the raw request, Decline first and focused, status Needs you; Esc declines it (no Stop)", async () => {
    await folderChat();
    await send("change the shared config");
    await card();
    const c = $("[data-testid=ask-card]")!;
    expect(c.getAttribute("role")).toBe("alertdialog");
    expect(c.querySelector("h2")!.textContent).toBe(T.ask.writeFile("demo-app"));
    expect(document.getElementById(c.getAttribute("aria-labelledby")!)).toBe(c.querySelector("h2"));
    expect(c.querySelector(".why")!.textContent).toBe(`${T.ask.says}I need the shared config.`);
    expect([...c.querySelectorAll(".ask-btns button")].map((b) => b.textContent)).toEqual([`${T.ask.decline}${T.ask.esc}`, T.ask.once, T.ask.chat]);
    expect(document.activeElement).toBe(c.querySelector(".ask-btns button"));
    expect(status().textContent).toBe(`Codex · ${T.ask.status}`);
    expect(status().dataset.phase).toBe("needs");
    expect(box().placeholder).toBe(T.ask.placeholder("Codex"));
    expect($(".wait")).toBeNull(); // the card is what waits: no "Waiting for reply" under it (Lead, #76)
    await key(window, "Escape");
    expect(tauri.last("chat_approve")).toEqual({ turn: 1, nonce: "n1", decision: "decline" });
    expect(tauri.count("chat_stop")).toBe(0);
    expect($("[data-testid=ask-card]")).toBeNull();
    expect(lines()).toEqual([["file", "running", T.step.log.pending, "/Users/x/Projects/shared/ts.json"]]); // until Rust answers
    await tauri.resolve("chat_approve", { granted: null });
    expect(lines()).toEqual([["file", "declined", T.step.log.declined, "/Users/x/Projects/shared/ts.json"]]);
    expect(document.activeElement).toBe(box()); // focus was in the card: it goes to the box
    expect(status().dataset.phase).toBe("working");
    expect($(".wait")!.textContent).toBe(T.waiting(0)); // waiting for the reply again
    await key(window, "Escape"); // no card waits now: Esc is Stop again
    expect(tauri.count("chat_stop")).toBe(1);
  });

  test("the auto-focused Decline shows no ring until a key is pressed, then shows it; leaving it drops the mark (owner, #76)", async () => {
    await folderChat();
    await send("go");
    await card({ nonce: "a" });
    const decline = $<HTMLButtonElement>(".ask-btns button")!;
    expect(document.activeElement).toBe(decline);
    expect(decline.dataset.ring).toBe("off");
    await act(async () => decline.dispatchEvent(new KeyboardEvent("keydown", { key: "Shift", bubbles: true })));
    expect(decline.dataset.ring).toBe("on");
    await act(async () => $$(".ask-btns button")[1].focus());
    expect(decline.dataset.ring).toBeUndefined();
    // typing in the box when a card comes: focus stays there, nothing is marked
    await click($$(".ask-btns button")[0]);
    await type("still typing");
    await tauri.emit(APPROVAL, { ...mcp("b"), turn: 1 });
    expect($(".ask-btns button")!.dataset.ring).toBeUndefined();
  });

  test("Allow once and Allow for this chat send their decision; the card turns into its line", async () => {
    await folderChat();
    await send("go");
    await card({ nonce: "a" });
    await click($$(".ask-btns button")[1]);
    expect(tauri.last("chat_approve")).toEqual({ turn: 1, nonce: "a", decision: "once" });
    await tauri.resolve("chat_approve");
    await tauri.emit(APPROVAL, { ...mcp("b"), turn: 1 });
    await click($$(".ask-btns button")[2]);
    expect(tauri.last("chat_approve")).toEqual({ turn: 1, nonce: "b", decision: "chat" });
    expect(lines().map((l) => l[2])).toEqual([T.step.log.once, T.step.log.pending]);
    await tauri.resolve("chat_approve", { granted: "all" });
    expect(lines().map((l) => l[2])).toEqual([T.step.log.once, T.step.log.chat]);
    await card({ nonce: "a" }); // the same nonce again: never shown again
    expect($("[data-testid=ask-card]")).toBeNull();
  });

  test("a cut-off line still shows its whole target as a tooltip: an opened URL, a card's log line (UX/UI, #76 round 1)", async () => {
    await folderChat();
    await send("go");
    const url = "https://docs.example.org/reference/global-objects/date/get-week-number-in-january";
    await tauri.emit(ACTIVITY, act_({ item: "w1", kind: "webSearch", phase: "completed", turn: 1, detail: { query: "", results: null, action: { type: "openPage", url, pattern: null } } }));
    unfold();
    expect($("[data-testid=step] .tgt")!.getAttribute("title")).toBe(url);
    await card({ nonce: "a" });
    await key(document.activeElement!, "Escape");
    const log = $("[data-testid=step-log] .tgt")!;
    expect(log.getAttribute("title")).toBe(log.textContent);
    expect(log.textContent).not.toBe("");
  });

  test("owner pick: a message typed while a card waits declines it and goes to Codex as the reason", async () => {
    await folderChat();
    await send("go");
    await type("Leave shared-config alone.");
    await card();
    expect(document.activeElement).not.toBe($(".ask-btns button")); // you were typing: focus stays in the box
    expect($("button.send")!.getAttribute("aria-label")).toBe(T.ask.sendDecline);
    await key(box(), "Enter");
    expect(tauri.last("chat_approve")).toEqual({ turn: 1, nonce: "n1", decision: "decline" });
    expect(tauri.last("chat_steer")).toEqual({ text: "Leave shared-config alone.", turn: 1 });
    expect(box().value).toBe("");
    await tauri.resolve("chat_approve", { granted: null });
    expect(lines()[0][2]).toBe(T.step.log.reply);
  });

  test("S19: /compact typed while a card waits declines nothing and is not sent as the reason (Enter or the button)", async () => {
    await folderChat();
    await send("go");
    await type("/compact");
    await card();
    await key(box(), "Enter");
    await click($("button.send"));
    expect(tauri.count("chat_approve")).toBe(0);
    expect(tauri.count("chat_steer")).toBe(0);
    expect(box().value).toBe("/compact");
  });

  test("two cards: one shows with how many more wait; after an answer the next one gets focus", async () => {
    await folderChat();
    await send("go");
    await card({ nonce: "a" });
    await tauri.emit(APPROVAL, { ...mcp("b"), turn: 1 });
    expect($$("[data-testid=ask-card]")).toHaveLength(1);
    expect($(".ask-more")!.textContent).toBe(T.ask.more(1));
    await click($(".ask-btns button"));
    expect($("[data-testid=ask-card] h2")!.textContent).toBe(T.ask.tool);
    expect(document.activeElement).toBe($(".ask-btns button"));
  });

  test("Rust closes a card (timeout): its line says why; a card you answered after Rust closed it says that too", async () => {
    await folderChat();
    await send("go");
    await card({ nonce: "a" });
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "a", reason: "timeout" });
    expect($("[data-testid=ask-card]")).toBeNull();
    expect(lines()[0][2]).toBe(T.step.log.timeout);
    await card({ nonce: "b" });
    await click($(".ask-btns button + button"));
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "b", reason: "stopped" });
    expect(lines()[1][2]).toBe(T.step.log.pending); // never "allowed" before Rust says so (Lead, #76)
    await tauri.reject("chat_approve", "not_waiting");
    expect(lines()[1][2]).toBe(T.step.log.stopped);
  });

  test("Stop while a card waits: chat_stop; the turn ends, the card closes as stopped and a running step ends", async () => {
    await folderChat();
    await send("go");
    await tauri.emit(ACTIVITY, { ...cmd("started", { command: "sleep 9" }, "inProgress"), turn: 1 });
    await card();
    await click($("button.stop"));
    expect(tauri.last("chat_stop")).toEqual({ turn: 1 });
    await tauri.reject("chat_send", "stopped");
    expect($("[data-testid=ask-card]")).toBeNull();
    expect(lines()).toEqual([
      ["file", "declined", T.step.log.stopped, "/Users/x/Projects/shared/ts.json"], // a card's line is never folded: it stands above the fold line
      ["cmd", "failed", T.step.stopped, "sleep 9"],
    ]);
    expect($("[data-testid=fold] [data-testid=step] .meta .bad")!.textContent).toBe(T.step.unfinished);
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "n1", reason: "stopped" }); // already closed: once
    expect(lines()).toHaveLength(2);
  });

  test("Rust granted less than you allowed (it checks the files again): the line says so; all, or a decline, as you answered (Tester, #76)", async () => {
    await folderChat();
    await send("go");
    await card(files([["/Users/x/Projects/shared/a.json", "read"], ["/Users/x/Projects/shared/b.json", "read"]], "a"));
    await click($$(".ask-btns button")[1]);
    await tauri.resolve("chat_approve", { granted: "part" });
    await card({ nonce: "b" });
    await click($$(".ask-btns button")[2]);
    await tauri.resolve("chat_approve", { granted: "none" });
    await card({ nonce: "c" });
    await click($$(".ask-btns button")[1]);
    await tauri.resolve("chat_approve", { granted: "all" });
    await card({ nonce: "d" });
    await click($$(".ask-btns button")[0]);
    await tauri.resolve("chat_approve", { granted: null });
    expect(lines().map((l) => [l[1], l[2]])).toEqual([
      ["done", T.step.log.partial],
      ["declined", T.step.log.recheck],
      ["done", T.step.log.once],
      ["declined", T.step.log.declined],
    ]);
  });

  test("a timeout whose turn ended first: the line said Codex went on, then the timeout wins (Lead, #76)", async () => {
    await folderChat();
    await send("go");
    await card({ nonce: "a" });
    await tauri.resolve("chat_send", "ok"); // Rust declined at 300 s, Codex went on and ended before the close event came
    expect(lines()[0][2]).toBe(T.step.log.ended);
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "a", reason: "timeout" });
    expect(lines()).toEqual([["file", "declined", T.step.log.timeout, "/Users/x/Projects/shared/ts.json"]]);
  });

  test("Allow shows Sending your answer until Rust answers, then what it granted (Lead, #76)", async () => {
    await folderChat();
    await send("go");
    await card({ nonce: "a" });
    await click($$(".ask-btns button")[1]);
    expect(lines()).toEqual([["file", "running", T.step.log.pending, "/Users/x/Projects/shared/ts.json"]]);
    await tauri.resolve("chat_approve", { granted: "none" });
    expect(lines()).toEqual([["file", "declined", T.step.log.recheck, "/Users/x/Projects/shared/ts.json"]]);
  });

  test("Rust says the card no longer waits before it says why: the line says why once it comes (Tester, #76)", async () => {
    await folderChat();
    await send("go");
    await card({ nonce: "a" });
    await click($$(".ask-btns button")[1]);
    await tauri.reject("chat_approve", "not_waiting");
    expect(lines()[0][2]).toBe(T.step.log.ended);
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "a", reason: "timeout" });
    expect(lines()[0][2]).toBe(T.step.log.timeout);
    expect(lines()).toHaveLength(1);
    // a card answered in time: a close that comes after changes nothing
    await card({ nonce: "b" });
    await click($$(".ask-btns button")[1]);
    await tauri.resolve("chat_approve", { granted: "all" });
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "b", reason: "ended" });
    expect(lines()[1][2]).toBe(T.step.log.once);
  });

  test("Rust closes the card that has focus: focus goes to the next card's Decline, then to the box (Tester, #76)", async () => {
    await folderChat();
    await send("go");
    await card({ nonce: "a" });
    await tauri.emit(APPROVAL, { ...mcp("b"), turn: 1 });
    expect(document.activeElement).toBe($(".ask-btns button"));
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "a", reason: "timeout" });
    expect($("[data-testid=ask-card] h2")!.textContent).toBe(T.ask.tool);
    expect(document.activeElement).toBe($(".ask-btns button"));
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "b", reason: "timeout" });
    expect($("[data-testid=ask-card]")).toBeNull();
    expect(document.activeElement).toBe(box());
  });

  test("a card waiting behind the shown one closes: focus stays where you put it (on Allow), not back on Decline (Tester #76 follow-up)", async () => {
    await folderChat();
    await send("go");
    await card({ nonce: "a" });
    await tauri.emit(APPROVAL, { ...mcp("b"), turn: 1 });
    const allow = $$(".ask-btns button")[1];
    allow.focus();
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "b", reason: "timeout" });
    expect(document.activeElement).toBe(allow);
    expect($("[data-testid=ask-card] h2")!.textContent).toBe(T.ask.writeFile("demo-app"));
  });

  test("the queued message sent while a card waits declines it and goes as the reason, as the box does (Tester, #76)", async () => {
    await folderChat();
    await send("go");
    await type("Use the local config.");
    await key(box(), "Tab");
    expect($(".queued")).not.toBeNull();
    expect($(".queued .q-act")!.getAttribute("aria-label")).toBe(T.steer);
    await card();
    // named for what it does now (Tester #76 follow-up)
    expect([$(".queued .q-act")!.getAttribute("aria-label"), $(".queued .q-act")!.getAttribute("title")]).toEqual([T.ask.sendDecline, T.ask.sendDecline]);
    await click($(".queued .q-act"));
    expect(tauri.last("chat_approve")).toEqual({ turn: 1, nonce: "n1", decision: "decline" });
    expect(tauri.last("chat_steer")).toEqual({ text: "Use the local config.", turn: 1 });
    expect($(".queued")).toBeNull();
    expect($("[data-testid=ask-card]")).toBeNull();
    await tauri.resolve("chat_approve", { granted: null });
    expect(lines()[0][2]).toBe(T.step.log.reply);
  });

  test("a step's end that comes after its turn's end still shows (exit 3, output); a turn that fails ends its running steps failed (Tester, #76)", async () => {
    await folderChat();
    await send("go");
    await tauri.emit(ACTIVITY, { ...cmd("started", { command: "npm test" }, "inProgress"), turn: 1 });
    await tauri.resolve("chat_send", "ok");
    expect(lines()).toEqual([["cmd", "done", T.step.ran, "npm test"]]); // as it stands when the turn ended
    await tauri.emit(ACTIVITY, { ...cmd("completed", { command: "npm test", exitCode: 3, output: "FAIL a.test\n" }, "failed"), turn: 1 });
    expect(lines()).toEqual([["cmd", "failed", T.step.ran, "npm test"]]);
    expect($("[data-testid=step] .meta")!.textContent).toBe(T.step.exit(3));
    await send("again");
    await tauri.emit(ACTIVITY, { ...cmd("started", { command: "npm run build" }, "inProgress", "c2"), turn: 2 });
    await tauri.reject("chat_send", "turn_failed");
    expect(lines()[1]).toEqual(["cmd", "failed", T.step.stopped, "npm run build"]);
    // a late end of the first turn still goes to the first turn
    await tauri.emit(ACTIVITY, { ...cmd("completed", { command: "npm test", exitCode: 0, output: "ok\n" }, "completed"), turn: 1 });
    expect(lines().map((l) => l[1])).toEqual(["done", "failed"]);
  });

  test("I93: a send refused because of the chat's folder says so and why, and can be sent again", async () => {
    await folderChat();
    await send("go");
    await tauri.reject("chat_send", "folder_refused", { why: "symlink" });
    expect($(".err h2")!.textContent).toBe(T.error.folderGoneTitle);
    expect($(".err p")!.textContent).toBe(T.error.folderGone(T.folder.why.symlink));
    await click($(".err button"));
    expect(tauri.last("chat_send")).toMatchObject({ text: "go" });
  });

  test("a turn that ends with a card still there: the card closes as not needed", async () => {
    await folderChat();
    await send("go");
    await card();
    await tauri.resolve("chat_send", "ok");
    expect(lines()).toEqual([["file", "declined", T.step.log.ended, "/Users/x/Projects/shared/ts.json"]]);
    expect(status().dataset.phase).toBe("ready");
  });
});

describe("the folder chip", () => {
  const chip = () => $<HTMLButtonElement>("button.folder");

  test("a new chat: the chip names the folder; its menu offers it, Choose folder… and No folder; Esc closes only the menu", async () => {
    await folderChat();
    expect(chip()!.textContent).toBe("demo-app");
    expect(chip()!.getAttribute("aria-haspopup")).toBe("menu");
    await click(chip());
    const items = $$("[role=menu] [role^=menuitem]");
    expect(items.map((i) => [i.getAttribute("role"), i.getAttribute("aria-checked"), i.textContent])).toEqual([
      ["menuitemradio", "true", `demo-app${DIR.replace("/Users/x", "~")} · ${T.folder.lastUsed}`],
      ["menuitem", null, T.folder.choose],
      ["menuitemradio", "false", `${T.folder.none}${T.folder.noneNote}`],
    ]);
    expect(document.activeElement).toBe(items[0]);
    await key(items[0], "ArrowDown");
    expect(document.activeElement).toBe(items[1]);
    await key(items[1], "ArrowUp");
    await key(items[0], "ArrowUp");
    expect(document.activeElement).toBe(items[2]); // wraps
    await key(items[2], "Escape");
    expect($("[role=menu]")).toBeNull();
    expect(document.activeElement).toBe(chip());
  });

  test("No folder: a new text-only chat replaces it (the old one is let go); a refused folder says why and changes nothing", async () => {
    await folderChat();
    await click(chip());
    await click($$("[role=menu] [role^=menuitem]")[2]);
    expect(tauri.last("chat_refolder")).toEqual({ folder: null });
    expect(chip()!.disabled).toBe(true);
    await tauri.resolve("chat_refolder", { folder: null });
    expect(chip()!.textContent).toBe(T.folder.none);
    expect($("main .blank p")!.textContent).toBe(T.emptyTextOnly);
    await click(chip());
    expect($$("[role=menu] [role^=menuitem]")[0].textContent).toContain(DIR.replace("/Users/x", "~")); // the last folder is still offered
    await click($$("[role=menu] [role^=menuitem]")[1]); // Choose folder…
    expect(tauri.has("chat_choose_folder")).toBe(true);
    await tauri.resolve("chat_choose_folder", "/Users/x/link");
    expect(tauri.last("chat_refolder")).toEqual({ folder: "/Users/x/link" });
    await tauri.reject("chat_refolder", "folder_refused", { why: "symlink" });
    expect($(".folder-err")!.textContent).toBe(`link (~/link). ${T.folder.why.symlink}`);
    expect($(".folder-err")!.getAttribute("role")).toBe("alert");
    expect(chip()!.textContent).toBe(T.folder.none); // unchanged
    expect(box().disabled).toBe(false);
    await click(chip());
    await click($$("[role=menu] [role^=menuitem]")[1]);
    await tauri.resolve("chat_choose_folder", null); // cancelled: nothing changes
    expect(tauri.count("chat_refolder")).toBe(2);
    await click(chip());
    await click($$("[role=menu] [role^=menuitem]")[1]);
    await tauri.reject("chat_choose_folder", "folder_refused", { why: "hidden_home", path: "/Users/x/.config" }); // Rust checked the pick
    expect($(".folder-err")!.textContent).toBe(`.config (~/.config). ${T.folder.why.hidden_home}`);
    expect(tauri.count("chat_refolder")).toBe(2);
  });

  test("typing while the chat moves to another folder: Send waits, so the message never goes to the old folder or the one being left", async () => {
    await folderChat();
    await click(chip());
    await click($$("[role=menu] [role^=menuitem]")[2]); // No folder: the new chat is being made
    expect(chip()!.disabled).toBe(true);
    expect(box().disabled).toBe(false);
    await type("for the new folder");
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(true);
    await key(box(), "Enter");
    expect(tauri.count("chat_send")).toBe(0);
    expect(box().value).toBe("for the new folder"); // still there, not lost
    await tauri.resolve("chat_refolder", { folder: null });
    expect(tauri.count("chat_send")).toBe(0); // and not sent by itself
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(false);
    await key(box(), "Enter");
    expect(tauri.last("chat_send")).toMatchObject({ text: "for the new folder" });
  });

  test("one folder dialog at a time; a message sent while it was open keeps the chat where it is (Security, #76)", async () => {
    await folderChat();
    await click(chip());
    await click($$("[role=menu] [role^=menuitem]")[1]); // Choose folder…
    await click(chip());
    await click($$("[role=menu] [role^=menuitem]")[1]); // again, while the dialog is open
    expect(tauri.count("chat_choose_folder")).toBe(1);
    await click(chip());
    await click($$("[role=menu] [role^=menuitem]")[2]); // No folder, while the dialog is open
    expect(tauri.count("chat_refolder")).toBe(0);
    await send("hi"); // the chat has a message now: it stays in its folder
    await tauri.resolve("chat_choose_folder", "/Users/x/Projects/other");
    expect(tauri.count("chat_refolder")).toBe(0);
    expect($(".folder.fixed")!.textContent).toBe("demo-app");
  });

  test("a folder picked after the chat went away moves nothing: no new chat is made for it (S10 PR 4)", async () => {
    await folderChat();
    await click(chip());
    await click($$("[role=menu] [role^=menuitem]")[1]); // Choose folder…
    await act(async () => root.unmount());
    await tauri.resolve("chat_choose_folder", "/Users/x/Projects/other");
    expect(tauri.count("chat_refolder")).toBe(0);
  });

  test("a saved folder chat whose folder is refused now: the error says why and where; Try again (Tester, #76)", async () => {
    await mount("Old folder chat");
    await tauri.reject("chat_start", "folder_refused", { why: "symlink", path: DIR });
    const err = $(".err")!;
    expect(err.querySelector("h2")!.textContent).toBe(T.error.openTitle);
    // the folder first, in the sentence, not again after it (UX/UI, PR 4)
    expect(err.querySelector("p")!.textContent).toBe(`This chat’s work folder ${DIR} can’t be used now. ${T.folder.why.symlink} Fix the folder, then click Try again.`);
    expect(err.querySelector("code.path")).toBeNull();
    expect(err.querySelector("button")!.textContent).toBe(T.error.retry);
    await click(err.querySelector("button"));
    expect(tauri.count("chat_start")).toBe(2);
  });

  test("after the first message the folder is plain text; a saved folder chat shows it fixed; a text-only one shows no chip", async () => {
    await folderChat();
    await send("hi");
    expect(chip()).toBeNull();
    expect($(".folder.fixed")!.textContent).toBe("demo-app");
    expect($(".folder.fixed")!.getAttribute("title")).toBe(DIR.replace("/Users/x", "~"));
    await act(async () => root.unmount());
    host.remove();
    await mount("Saved chat");
    await tauri.resolve("chat_start", { chat: "s", loaded: false, turns: [], lastTurn: 0, folder: DIR });
    expect(chip()).toBeNull();
    expect($(".folder.fixed")!.textContent).toBe("demo-app");
    await act(async () => root.unmount());
    host.remove();
    await mount("Old chat");
    await tauri.resolve("chat_start", { chat: "t", loaded: false, turns: [], lastTurn: 0 });
    expect($(".folder-row")).toBeNull();
  });
});

describe("scopedApi (S10)", () => {
  test("a new chat asks for the last folder; refolder makes the new chat first, then hands the old one to `made` (it lets it go); a refusal keeps the old", async () => {
    const seen: [string, unknown][] = [];
    let fail = false;
    const api: Api = {
      invoke: async <T,>(cmd: string, args?: Record<string, unknown>) => {
        seen.push([cmd, args]);
        if (cmd === "chat_new" && fail) throw { kind: "folder_refused", why: "system" };
        return (cmd === "chat_new" ? { chat: `n${seen.length}`, ...(args?.folder ? { folder: args.folder } : {}) } : null) as T;
      },
      listen: async () => () => {},
    };
    const pane = { chat: null as string | null };
    const made: [string, string | null | undefined][] = [];
    const s = scopedApi(api, pane, (c, old) => made.push([c, old]));
    expect(await s.invoke("chat_start")).toEqual({ chat: "n1", loaded: false, turns: [], lastTurn: 0, folder: undefined });
    expect(await s.invoke("chat_refolder", { folder: "/p" })).toEqual({ folder: "/p" });
    expect(seen.slice(1)).toEqual([["chat_new", { folder: "/p" }]]); // the old one is `made`'s to let go (Tester, #76)
    expect(pane.chat).toBe("n2");
    fail = true;
    await expect(s.invoke("chat_refolder", { folder: "/System" })).rejects.toEqual({ kind: "folder_refused", why: "system" });
    expect(pane.chat).toBe("n2");
    fail = false;
    await s.invoke("chat_close");
    expect(await s.invoke("chat_refolder", { folder: null })).toEqual({ folder: null });
    expect(seen.slice(-1)).toEqual([["chat_new", undefined]]);
    expect(seen.filter(([c]) => c === "chat_release")).toHaveLength(0);
    expect(made).toEqual([["n1", undefined], ["n2", "n1"], ["n4", "n2"]]);
    // the next start of a new pane uses what was picked: no folder now
    const again = scopedApi(api, { chat: null, folder: null }, () => {});
    await again.invoke("chat_start");
    expect(seen.at(-1)).toEqual(["chat_new", undefined]);
  });
});

describe("S35: a Claude chat switched to the bot's own folder", () => {
  test("the pane keeps the folder Rust answered, not text only", async () => {
    const api: Api = { invoke: async <T,>() => ({ chat: "n1", folder: "/Users/x/Thoth/Bots/B" }) as T, listen: async () => () => {} };
    const pane = { chat: "c" as string | null, folder: null as string | null };
    await scopedApi(api, pane, () => {}).invoke("chat_new_claude", { model: "claude-opus-4-8", swap: true, ownFolder: true });
    expect(pane.folder).toBe("/Users/x/Thoth/Bots/B");
  });
});

describe("placeFolderChats (folder.ts)", () => {
  const r = (chat: string, updatedAt: number) => ({ chat, title: chat, createdAt: updatedAt, updatedAt });
  const f = (chat: string, updatedAt: number) => ({ ...r(chat, updatedAt), folder: "/p" });
  test("by date among the rows; older than the last loaded row waits unless the list is complete; no duplicates", async () => {
    const rows = [r("a", 30), r("b", 20)];
    const out = placeFolderChats(rows, [f("x", 25), f("y", 10), f("a", 99), f("z", 40)], false);
    expect(out.rows.map((x) => x.chat)).toEqual(["z", "a", "x", "b"]);
    expect(out.left.map((x) => x.chat)).toEqual(["y"]);
    expect(placeFolderChats(out.rows, out.left, true).rows.map((x) => x.chat)).toEqual(["z", "a", "x", "b", "y"]);
    expect(placeFolderChats([], [f("x", 1)], false)).toEqual({ rows: [], left: [f("x", 1)] }); // nothing loaded yet
    expect(placeFolderChats([], [f("x", 1)], true).rows).toEqual([f("x", 1)]);
    expect(placeFolderChats(rows, [], false).rows).toBe(rows);
  });
});

describe("a saved folder chat's steps (S10 PR 4, Tester 7)", () => {
  const saved = (step: Omit<ActivityPayload, "chat" | "turn">) => ({ kind: "step" as const, text: "", step });
  test("they come back as the lines the live events drew; older steps whose output or diffs were not kept say so", async () => {
    await mount("Saved chat");
    const turns = [
      { status: "completed", items: [
        { kind: "user", text: "run the tests" },
        saved({ item: "c1", kind: "command", phase: "completed", status: "completed", detail: { command: "/bin/zsh -lc 'npm test'", exitCode: 1, output: "FAIL a\n", outputCut: false } }),
        saved({ item: "f1", kind: "fileChange", phase: "completed", status: "completed", detail: { changes: [{ path: `${DIR}/src/a.ts`, kind: "update", diff: "@@ -1 +1 @@\n-a\n+b\n" }] } }),
        { kind: "answer", text: "Fixed." },
      ] },
      { status: "completed", items: [
        { kind: "user", text: "again" },
        saved({ item: "c2", kind: "command", phase: "completed", status: "completed", detail: { command: "ls", exitCode: 0, output: "", outputCut: true } }),
        saved({ item: "f2", kind: "fileChange", phase: "completed", status: "completed", detail: { changes: [{ path: `${DIR}/b.ts`, kind: "add", diff: "" }], diffsCut: true } }),
        { kind: "answer", text: "Done." },
      ] },
    ];
    await tauri.resolve("chat_start", { chat: "s", loaded: false, turns, lastTurn: 2, folder: DIR });
    expect(lines()).toEqual([
      ["cmd", "failed", T.step.ran, "npm test"],
      ["edit", "done", T.step.edited, "src/a.ts"],
      ["cmd", "done", T.step.ran, "ls"],
      ["edit", "done", T.step.edited, "b.ts"],
    ]);
    const [, edit, cut, cutEdit] = $$("[data-testid=step]");
    expect(edit.querySelector(".meta")!.textContent).toBe("+1 −1");
    expect(cutEdit.querySelector(".meta")!.textContent).toBe(""); // never "+0 −0"
    for (const d of [cut, cutEdit] as HTMLDetailsElement[]) {
      await click(d.querySelector("summary"));
      expect(d.querySelector(".step-body p.res")!.textContent).toBe(T.step.notKept);
    }
    expect($$(".codex").map((c) => c.textContent)).toEqual([expect.stringContaining("Fixed."), expect.stringContaining("Done.")]);
  });

  test("an older step of several files still names them; a step Codex never ended in an interrupted turn is not done; a cut declined command says Not kept (Tester #80)", async () => {
    await mount("Saved chat");
    const turns = [
      { status: "interrupted", items: [
        { kind: "user", text: "go" },
        saved({ item: "f1", kind: "fileChange", phase: "completed", status: "completed", detail: { changes: [{ path: `${DIR}/a.ts`, kind: "update", diff: "" }, { path: "/Users/x/other/b.ts", kind: "add", diff: "" }], diffsCut: true } }),
        saved({ item: "c1", kind: "command", phase: "completed", status: "inProgress", detail: { command: "npm test", exitCode: null, output: "PASS a\n", outputCut: false } }),
        saved({ item: "c2", kind: "command", phase: "completed", status: "declined", detail: { command: "rm x", exitCode: null, output: "", outputCut: true } }),
      ] },
      { status: "completed", items: [{ kind: "user", text: "again" }, saved({ item: "c3", kind: "command", phase: "completed", status: "inProgress", detail: { command: "ls", exitCode: null, output: "", outputCut: false } }), { kind: "answer", text: "ok" }] },
    ];
    await tauri.resolve("chat_start", { chat: "s", loaded: false, turns, lastTurn: 2, folder: DIR });
    expect(lines()).toEqual([
      ["blocked", "declined", T.step.blocked, "rm x"], // a blocked step stays above the fold line
      ["edit", "done", T.step.edited, T.step.files(2)],
      ["cmd", "failed", T.step.stopped, "npm test"], // interrupted: as a Stop leaves it, never done or "Ran" (T7)
      ["cmd", "done", T.step.ran, "ls"], // its turn completed
    ]);
    const metas = $$("[data-testid=step]").map((s) => [s.querySelector(".meta")!.textContent, !!s.querySelector(".meta .bad")]);
    expect([metas[2], metas[3]]).toEqual([[T.step.unfinished, true], ["", false]]); // the same text and red mark as a live Stop; a finished one with no code has none
    const [declined, edit] = $$("details.step") as HTMLDetailsElement[];
    await click(edit.querySelector("summary"));
    expect([...edit.querySelectorAll(".step-body p")].map((p) => p.textContent)).toEqual([T.step.notKept, "a.ts", "/Users/x/other/b.ts"]);
    await click(declined.querySelector("summary"));
    expect(declined.querySelector(".step-body p.res")!.textContent).toBe(T.step.notKept);
  });

  test("a step with no output that was kept still says No output; a text-only chat's history has no lines", async () => {
    const rows = addActivity([], act_({ item: "c", kind: "command", phase: "completed", status: "completed", detail: { command: "true", exitCode: 0, output: "", outputCut: false } }));
    expect(step(rows, "c").cut).toBeUndefined();
    const streamed = addActivity(addActivity([], cmd("output", { delta: "x\n" }, null, "c")), cmd("completed", { command: "x", exitCode: 0, output: "", outputCut: true }, "completed", "c"));
    expect([step(streamed, "c").out, step(streamed, "c").cut]).toEqual(["x\n", undefined]); // pieces it saw: not "not kept"
    await mount("Old chat");
    await tauri.resolve("chat_start", { chat: "t", loaded: false, turns: [{ status: "completed", items: [{ kind: "user", text: "q" }, { kind: "answer", text: "a" }] }], lastTurn: 1 });
    expect($("[data-testid=steps]")).toBeNull();
  });
});

describe("the MCP servers chip (S10 PR 4, Tester 8)", () => {
  const mcpChip = () => $("[data-testid=mcp-chip]");
  const list = () => $("[role=dialog].mcp-list");
  const servers = [
    { name: "demo", status: "connected" },
    { name: "drive", status: "signIn" },
    { name: "a-very-long-server-name-that-is-cut", status: "failed" },
    { name: "mail", status: "starting" },
  ];

  test("it follows the folder chip and says how many and how many are not connected; its list names each with its status", async () => {
    await folderChat();
    expect(tauri.last("chat_mcp_servers")).toBeUndefined(); // the scoped Api adds the chat
    expect(mcpChip()).toBeNull(); // still loading
    await tauri.resolve("chat_mcp_servers", servers);
    const b = mcpChip() as HTMLButtonElement;
    expect(b.closest(".folder-row")).toBe($(".folder-row"));
    expect(b.closest(".mcp")!.previousElementSibling).toBe($("button.folder"));
    expect([b.tagName, b.getAttribute("aria-haspopup"), b.getAttribute("aria-expanded")]).toEqual(["BUTTON", "dialog", "false"]);
    expect(b.querySelector(".name")!.textContent).toBe(T.mcp.chip(4));
    const sum = b.querySelector(".mcp-sum")!;
    expect([sum.textContent, sum.className]).toEqual([T.mcp.notConnected(2), "mcp-sum bad"]); // starting is not told with a problem
    await click(b);
    expect(b.getAttribute("aria-expanded")).toBe("true");
    expect(list()!.getAttribute("aria-label")).toBe(T.mcp.list);
    expect(list()!.querySelector(".menu-label")!.textContent).toBe(T.mcp.listLabel);
    expect([...list()!.querySelectorAll("li")].map((li) => [li.querySelector(".mcp-name")!.textContent, li.querySelector(".mcp-name")!.getAttribute("title"), li.querySelector(".mcp-state")!.getAttribute("data-status"), li.querySelector(".mcp-state")!.textContent])).toEqual([
      ["demo", "demo", "connected", T.mcp.state.connected],
      ["drive", "drive", "needs sign-in", T.mcp.state.signIn],
      ["a-very-long-server-name-that-is-cut", "a-very-long-server-name-that-is-cut", "failed", T.mcp.state.failed],
      ["mail", "mail", "starting", T.mcp.state.starting],
    ]);
    expect(list()!.querySelector("p.mcp-note")!.textContent).toBe(T.mcp.note);
  });

  test("Esc closes only the list (no Stop, no Decline); a click outside or Tab away closes it; focus stays on the button", async () => {
    await folderChat();
    await tauri.resolve("chat_mcp_servers", servers.slice(0, 1));
    await send("work");
    await card();
    const b = mcpChip() as HTMLButtonElement;
    expect(document.activeElement).not.toBe(b);
    await click(b); // a click focuses it, as WebKit doesn't (UX/UI, PR 4)
    expect(document.activeElement).toBe(b);
    const esc = await key(b, "Escape");
    expect([list(), esc.defaultPrevented, tauri.count("chat_approve"), tauri.count("chat_stop")]).toEqual([null, true, 0, 0]);
    await click(b);
    const inside = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    list()!.dispatchEvent(inside);
    expect(inside.defaultPrevented).toBe(true); // a click in the list keeps focus on the button
    await act(async () => document.body.dispatchEvent(new PointerEvent("pointerdown", { bubbles: true })));
    expect(list()).toBeNull();
    await click(b);
    await act(async () => b.blur());
    expect(list()).toBeNull();
  });

  test("all connected: no summary; only starting: K starting, asked again until none starts (at most 5 times)", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date", "setTimeout", "clearTimeout"] });
    await folderChat();
    await tauri.resolve("chat_mcp_servers", [servers[0], servers[3]]);
    const sum = () => mcpChip()!.querySelector(".mcp-sum");
    expect([sum()!.textContent, sum()!.className]).toEqual([T.mcp.starting(1), "mcp-sum wait"]);
    expect(tauri.has("chat_mcp_servers")).toBe(false);
    await act(async () => vi.advanceTimersByTime(MCP_RECHECK_MS));
    await tauri.resolve("chat_mcp_servers", [servers[0], { name: "mail", status: "connected" }]);
    expect(sum()).toBeNull();
    await act(async () => vi.advanceTimersByTime(MCP_RECHECK_MS * 3));
    expect(tauri.count("chat_mcp_servers")).toBe(2);
    // one that never starts is asked for MCP_RECHECKS more times, then left as it is
    await act(async () => root.unmount());
    host.remove();
    await folderChat();
    for (let i = 0; i < MCP_RECHECKS + 3; i++) {
      if (tauri.has("chat_mcp_servers")) await tauri.resolve("chat_mcp_servers", [servers[3]]);
      await act(async () => vi.advanceTimersByTime(MCP_RECHECK_MS));
    }
    expect(tauri.count("chat_mcp_servers")).toBe(1 + MCP_RECHECKS);
    expect(sum()!.textContent).toBe(T.mcp.starting(1));
  });

  test("Codex didn't list them: a plain chip says it couldn't check; none, or a text-only chat: no chip", async () => {
    await folderChat();
    await tauri.reject("chat_mcp_servers", "turn_failed");
    const s = mcpChip()!;
    expect([s.tagName, s.getAttribute("title"), s.querySelector(".name")!.textContent, s.querySelector(".mcp-sum")!.textContent]).toEqual(["SPAN", T.mcp.failedTitle, T.mcp.failedName, T.mcp.failedSum]);
    expect(s.textContent).not.toContain("SECRET");
    await act(async () => root.unmount());
    host.remove();
    await folderChat();
    await tauri.resolve("chat_mcp_servers", []);
    expect(mcpChip()).toBeNull();
    await act(async () => root.unmount());
    host.remove();
    await mount();
    await tauri.resolve("chat_start", { chat: "t", loaded: false, turns: [], lastTurn: 0 }); // text only
    expect([tauri.count("chat_mcp_servers"), mcpChip()]).toEqual([0, null]);
  });

  test("asked again after an MCP card closes (answered or closed by Rust), not after a files card; a saved chat shows it with its fixed folder", async () => {
    await folderChat();
    await tauri.resolve("chat_mcp_servers", [servers[1]]);
    await send("use the drive");
    await card({ kind: "mcp", nonce: "m1", server: "drive", tool: "search", arguments: "{}" } as Partial<Card>);
    await click($$(".ask-btns button")[1]); // Allow once
    await tauri.resolve("chat_approve", { granted: "all" });
    expect(tauri.count("chat_mcp_servers")).toBe(2);
    await tauri.resolve("chat_mcp_servers", [{ name: "drive", status: "connected" }]);
    expect(mcpChip()!.querySelector(".mcp-sum")).toBeNull();
    await card({ kind: "mcp", nonce: "m2", server: "drive", tool: "search", arguments: "{}" } as Partial<Card>);
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "m2", reason: "timeout" });
    expect(tauri.count("chat_mcp_servers")).toBe(3);
    await tauri.resolve("chat_mcp_servers", [{ name: "drive", status: "connected" }]);
    await card({ nonce: "f3" });
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "f3", reason: "timeout" });
    expect(tauri.count("chat_mcp_servers")).toBe(3);
    await act(async () => root.unmount());
    host.remove();
    await mount("Saved chat");
    await tauri.resolve("chat_start", { chat: "s", loaded: false, turns: [], lastTurn: 0, folder: DIR });
    await tauri.resolve("chat_mcp_servers", [servers[0]]);
    expect(mcpChip()!.closest(".mcp")!.previousElementSibling).toBe($(".folder.fixed"));
  });

  test("asked again after each turn; a late MCP card close asks too; a chat whose Codex was let go keeps what it showed, not couldn't check (Tester #80)", async () => {
    await folderChat();
    await tauri.resolve("chat_mcp_servers", [{ name: "drive", status: "constructor" }]); // not Object's own: failed (Security #80)
    expect(mcpChip()!.querySelector(".mcp-sum")!.className).toBe("mcp-sum bad");
    await send("go");
    await card({ kind: "mcp", nonce: "m1", server: "drive", tool: "search", arguments: "{}" } as Partial<Card>);
    await tauri.resolve("chat_send", "done"); // the turn ends first: the card closes as not needed
    expect(tauri.count("chat_mcp_servers")).toBe(2);
    await tauri.resolve("chat_mcp_servers", [{ name: "drive", status: "starting" }]);
    await tauri.emit(APPROVAL_CLOSED, { chat: "c", turn: 1, nonce: "m1", reason: "timeout" }); // its close comes later
    expect(tauri.count("chat_mcp_servers")).toBe(3);
    await tauri.reject("chat_mcp_servers", "not_running"); // the chat let go of its Codex meanwhile
    expect(mcpChip()!.querySelector(".mcp-sum")!.textContent).toBe(T.mcp.starting(1)); // kept, not "couldn't check"
    await send("again"); // Codex runs again for the next turn
    await tauri.resolve("chat_send", "ok");
    await tauri.resolve("chat_mcp_servers", [{ name: "drive", status: "connected" }]);
    expect(mcpChip()!.querySelector(".mcp-sum")).toBeNull();
  });

  test("rechecks MCP status when its Codex restarts, before the new turn ends", async () => {
    await folderChat();
    await tauri.resolve("chat_mcp_servers", [servers[1]]);
    await send("again");
    expect(tauri.count("chat_mcp_servers")).toBe(1);
    await tauri.emit(FOLDER_RESTARTED, { chat: "c" });
    expect(tauri.count("chat_mcp_servers")).toBe(2);
    expect(mcpChip()!.querySelector(".mcp-sum")!.textContent).toBe(T.mcp.notConnected(1));
    await tauri.resolve("chat_mcp_servers", [servers[0]]);
    expect(mcpChip()!.querySelector(".mcp-sum")).toBeNull();
    await tauri.resolve("chat_send", "ok");
  });

  test("Send again after a timeout closed Codex: the chip stays while Codex starts and its status reloads (S12 follow-up)", async () => {
    await folderChat();
    await tauri.resolve("chat_mcp_servers", [servers[0], servers[1]]);
    const shown = () => mcpChip()?.querySelector(".mcp-sum")?.textContent;
    expect(shown()).toBe(T.mcp.notConnected(1));
    await send("hello");
    await tauri.reject("chat_send", "timeout");
    await click($(".act")); // Send again
    await tauri.reject("chat_send", "closed"); // Rust closed Codex after the timeout: chat_start runs again
    expect($("header .status")!.textContent).toBe(`Codex · ${T.status.starting}`);
    expect(shown()).toBe(T.mcp.notConnected(1)); // not gone while Codex starts
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 1, folder: DIR });
    expect(shown()).toBe(T.mcp.notConnected(1)); // nor while the new status is on its way
    expect(tauri.has("chat_mcp_servers")).toBe(true); // asked again once Codex is up
    while (tauri.has("chat_mcp_servers")) await tauri.resolve("chat_mcp_servers", [servers[0]]); // the new status replaces it (older asks were dropped)
    expect(mcpChip()!.querySelector(".mcp-sum")).toBeNull();
    await tauri.resolve("chat_send", "ok");
  });

  test("a chat that went away asks no more: a late reply starts no new check", async () => {
    vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date", "setTimeout", "clearTimeout"] });
    await folderChat();
    await tauri.resolve("chat_mcp_servers", [servers[3]]); // starting: a check is due in 2 s
    await act(async () => root.unmount());
    await act(async () => vi.advanceTimersByTime(MCP_RECHECK_MS * 2));
    expect(tauri.count("chat_mcp_servers")).toBe(1);
    await folderChat();
    await act(async () => root.unmount());
    await tauri.resolve("chat_mcp_servers", [servers[3]]); // came after it went away
    await act(async () => vi.advanceTimersByTime(MCP_RECHECK_MS * 2));
    expect(tauri.count("chat_mcp_servers")).toBe(1);
  });
});

describe("a write rule 3 refused with no card (S10 PR 4)", () => {
  test("a Blocked line names the file (from the folder when inside it) and says why in its body; no card, the turn goes on", async () => {
    await folderChat();
    await send("write the files");
    await tauri.emit(ACTIVITY, act_({ chat: "c", item: "blocked-1", kind: "blocked", phase: "completed", status: "declined", detail: { path: "/Users/Shared/notes.txt", access: "write", why: "not_owned" } }));
    await tauri.emit(ACTIVITY, act_({ chat: "c", item: "blocked-2", kind: "blocked", phase: "completed", status: "declined", detail: { path: `${DIR}/.env`, access: "write", why: "something_new" } }));
    expect(lines()).toEqual([
      ["blocked", "declined", T.step.blocked, "/Users/Shared/notes.txt"],
      ["blocked", "declined", T.step.blocked, ".env"],
    ]);
    const [shared, env] = $$("details.step") as HTMLDetailsElement[];
    expect([shared.querySelector(".tgt")!.getAttribute("title"), shared.querySelector(".meta")!.textContent]).toEqual(["/Users/Shared/notes.txt", ""]);
    await click(shared.querySelector("summary"));
    expect(shared.querySelector(".step-body")!.innerHTML).toBe(`<p class="res">${T.step.blockedWhy.not_owned}</p>`);
    await click(env.querySelector("summary"));
    expect(env.querySelector(".step-body p.res")!.textContent).toBe(T.step.blockedWhy.other); // a code this screen doesn't know
    await tauri.emit(ACTIVITY, act_({ chat: "c", item: "blocked-3", kind: "blocked", phase: "completed", status: "declined", detail: { path: `${DIR}/x`, access: "write", why: "constructor" } }));
    const odd = ($$("details.step") as HTMLDetailsElement[])[2];
    await click(odd.querySelector("summary"));
    expect(odd.querySelector(".step-body p.res")!.textContent).toBe(T.step.blockedWhy.other); // not Object's own (Security #80)
    expect($("[data-testid=ask-card]")).toBeNull();
    expect(status().textContent).toBe("Codex · Working");
  });
});

describe("steps and text in the order they happened, folded under the reply (S29, A2)", () => {
  /** What the reply holds, top to bottom: the answer text, the fold line's label, and (once the fold is open) what is inside it */
  const part = (e: Element): string[] =>
    e.classList.contains("sr") ? []
    : e.classList.contains("steps") ? [...e.querySelectorAll("[data-testid=step], [data-testid=step-log]")].map((x) => `[${x.querySelector(".tgt")!.textContent}]`)
    : e.matches("details.fold") ? [`fold: ${e.querySelector(".fold-label")!.textContent}`, ...[...e.querySelectorAll(".fold-body > *")].flatMap(part)]
    : [e.textContent!.trim()];
  const flow = () => [...$(".codex")!.children].flatMap(part);
  const opened = () => (unfold(), flow());
  const piece = (item: string, text: string) => tauri.emit(PIECE, { chat: "c", turn: 1, item, text });
  const run = (item: string, command: string) => tauri.emit(ACTIVITY, { chat: "c", ...cmd("completed", { command, exitCode: 0, output: "" }, "completed", item), turn: 1 });

  test("Codex: the last message stays on top; the fold line holds the steps and the earlier messages in the order they happened", async () => {
    await folderChat();
    await send("go");
    await piece("m1", "Let me look.");
    await run("c1", "ls");
    await piece("m2", "Now the tests.");
    await run("c2", "npm test");
    await piece("m3", "All pass.");
    expect(flow()).toEqual(["All pass.", "fold: Working… · 0s"]); // closed by default, even while it runs
    expect(opened()).toEqual(["All pass.", "fold: Working… · 0s", "Let me look.", "[ls]", "Now the tests.", "[npm test]"]);
    await tauri.resolve("chat_send", ["Let me look.", "Now the tests.", "All pass."]);
    expect(flow()).toEqual(["All pass.", "fold: 2 steps · 0s", "Let me look.", "[ls]", "Now the tests.", "[npm test]"]); // it keeps how it was
  });

  test("the fold line is one native summary, closed at first, with aria-expanded; a click or Enter opens it, again closes it", async () => {
    await folderChat();
    await send("go");
    await run("c1", "ls");
    await piece("m1", "Done.");
    await tauri.resolve("chat_send", ["Done."]);
    const fold = $<HTMLDetailsElement>("details.fold")!;
    const sum = fold.querySelector("summary")!;
    expect([fold.open, sum.getAttribute("aria-expanded"), fold.querySelector(".fold-body")]).toEqual([false, "false", null]);
    expect(sum.textContent).toBe("1 step · 0s");
    await click(sum);
    expect([fold.open, sum.getAttribute("aria-expanded"), lines().length]).toEqual([true, "true", 1]);
    await click(sum);
    expect([fold.open, sum.getAttribute("aria-expanded"), fold.querySelector(".fold-body")]).toEqual([false, "false", null]);
  });

  test("a step before any text and one after the last text both go inside the fold; the text stays on top", async () => {
    await folderChat();
    await send("go");
    await run("c1", "ls");
    await piece("m1", "Done.");
    await run("c2", "pwd");
    expect(opened()).toEqual(["Done.", "fold: Working… · 0s", "[ls]", "[pwd]"]);
  });

  test("while it runs the fold line names the step in progress and counts the seconds; it can be opened then", async () => {
    await folderChat();
    await send("run the tests");
    await piece("m1", "On it.");
    await tauri.emit(ACTIVITY, { chat: "c", ...cmd("started", { command: "/bin/zsh -c 'npm test'" }, "inProgress", "c1"), turn: 1 });
    expect(flow()).toEqual(["On it.", `fold: Working… · ${T.step.running} npm test · 0s`]);
    await act(async () => vi.advanceTimersByTime(9000));
    expect($(".fold-label")!.textContent).toBe(`Working… · ${T.step.running} npm test · 9s`);
    expect(opened()).toEqual(["On it.", `fold: Working… · ${T.step.running} npm test · 9s`, "[npm test]"]);
  });

  test("Claude sends one item for the whole turn: a step still splits the text, and its one text at the end keeps the split", async () => {
    await folderChat();
    await send("go");
    await piece("turn-item", "Looking. ");
    await run("c1", "ls");
    await piece("turn-item", "Found it.");
    expect(opened()).toEqual(["Found it.", "fold: Working… · 0s", "Looking.", "[ls]"]);
    await tauri.resolve("chat_send", "Looking. Found it.");
    expect(flow()).toEqual(["Found it.", "fold: 1 step · 0s", "Looking.", "[ls]"]);
  });

  test("Claude's result holds only its last message: the text shown before a step and the step stay where they were", async () => {
    await folderChat();
    await send("go");
    await piece("turn-item", "Looking. ");
    await run("c1", "ls");
    await piece("turn-item", "Found it.");
    await tauri.resolve("chat_send", "Found it.");
    expect(opened()).toEqual(["Found it.", "fold: 1 step · 0s", "Looking.", "[ls]"]);
  });

  test("a saved chat has the same fold: its count, no seconds (they were not kept), steps and earlier answers in order", async () => {
    await mount("Saved chat");
    const saved = (item: string, command: string) => ({ kind: "step" as const, text: "", step: { item, kind: "command", phase: "completed", status: "completed", detail: { command, exitCode: 0, output: "", outputCut: false } } });
    const turns = [{ status: "completed", items: [{ kind: "user", text: "go" }, { kind: "answer", text: "First." }, saved("c1", "ls"), { kind: "answer", text: "Second." }, saved("c2", "pwd")] }];
    await tauri.resolve("chat_start", { chat: "s", loaded: false, turns, lastTurn: 1, folder: DIR });
    expect(flow()).toEqual(["Second.", "fold: 2 steps"]);
    expect(opened()).toEqual(["Second.", "fold: 2 steps", "First.", "[ls]", "[pwd]"]);
  });

  test("a turn with no step has no fold line", async () => {
    await folderChat();
    await send("hi");
    await piece("m1", "Hello.");
    await tauri.resolve("chat_send", ["Hello."]);
    expect($("[data-testid=fold]")).toBeNull();
  });

  test("a card waits after the text, and its line stays above the fold line, never inside it", async () => {
    await folderChat();
    await send("go");
    await piece("m1", "I need a file.");
    await card({ nonce: "a" });
    expect([...$(".codex")!.children].map((e) => e.getAttribute("data-testid") ?? e.textContent!.trim()).filter((x) => x && !x.startsWith("Codex"))).toEqual(["I need a file.", "ask-card"]);
    await click($$(".ask-btns button")[1]);
    await tauri.resolve("chat_approve", { granted: "all" });
    await run("c1", "ls");
    await piece("m2", "Thanks.");
    expect(flow().map((x) => (x.startsWith("[") ? "line" : x))).toEqual(["Thanks.", "line", "fold: Working… · 0s"]);
    expect($("[data-testid=fold] [data-testid=step-log]")).toBeNull();
    expect(opened()).toEqual(["Thanks.", "[/Users/x/Projects/shared/ts.json]", "fold: Working… · 0s", "I need a file.", "[ls]"]);
  });

  test("a blocked step stays above the fold line and is not counted in it", async () => {
    await folderChat();
    await send("go");
    await run("c1", "ls");
    await tauri.emit(ACTIVITY, { chat: "c", ...cmd("completed", { command: "rm x", exitCode: null, output: "" }, "declined", "c2"), turn: 1 });
    await piece("m1", "Done.");
    await tauri.resolve("chat_send", ["Done."]);
    expect(flow()).toEqual(["Done.", "[rm x]", "fold: 1 step · 0s"]);
    expect($$("[data-testid=fold] [data-kind=blocked]")).toHaveLength(0);
  });

  test("a failed command (exit ≠ 0) stays above the fold line and is not counted in it; one cut off by a Stop (no exit code) folds (follow-up to Tester L1)", async () => {
    await folderChat();
    await send("go");
    await run("c1", "ls");
    await tauri.emit(ACTIVITY, { chat: "c", ...cmd("completed", { command: "npm test", exitCode: 1, output: "FAIL\n" }, "failed", "c2"), turn: 1 });
    await tauri.emit(ACTIVITY, { chat: "c", ...cmd("completed", { command: "sleep 99", exitCode: null, output: "" }, "failed", "c3"), turn: 1 });
    await piece("m1", "Done.");
    await tauri.resolve("chat_send", ["Done."]);
    expect(flow()).toEqual(["Done.", "[npm test]", "fold: 2 steps · 0s"]);
    expect($$("[data-testid=fold] [data-testid=step]")).toHaveLength(0); // closed: nothing of the fold shows
    expect(opened()).toEqual(["Done.", "[npm test]", "fold: 2 steps · 0s", "[ls]", "[sleep 99]"]);
  });

  test("S31: only a real failure is pinned above the fold line; an edit, a search or a tool that Stop cut off folds like a stopped command, and a real failure that comes after the Stop is pinned", async () => {
    await folderChat();
    await send("go");
    const emit = (p: Partial<ActivityPayload> & Pick<ActivityPayload, "item" | "kind" | "phase">) => tauri.emit(ACTIVITY, { chat: "c", ...act_(p), turn: 1 });
    await emit({ item: "e1", kind: "fileChange", phase: "completed", status: "failed", detail: { changes: [{ path: `${DIR}/bad.ts`, kind: "update", diff: "" }] } }); // a real failure
    await emit({ item: "t1", kind: "mcpToolCall", phase: "completed", status: "completed", detail: { server: "demo", tool: "boom", arguments: null, result: [], error: "denied" } }); // a real error result
    await emit({ item: "e2", kind: "fileChange", phase: "started", status: "inProgress", detail: { changes: [{ path: `${DIR}/cut.ts`, kind: "update", diff: "" }] } });
    await emit({ item: "w1", kind: "webSearch", phase: "started", status: "inProgress", detail: { query: "cut search" } });
    await emit({ item: "t2", kind: "mcpToolCall", phase: "started", status: "inProgress", detail: { server: "demo", tool: "slow", arguments: null } });
    await emit({ item: "e3", kind: "fileChange", phase: "started", status: "inProgress", detail: { changes: [{ path: `${DIR}/late.ts`, kind: "update", diff: "" }] } });
    await click($("button.stop"));
    await tauri.reject("chat_send", "stopped");
    expect(flow()).toEqual(["[bad.ts]", "[boom]", "Stopped", "fold: 4 steps · 0s"]); // the real failures above the fold line; the 4 that Stop cut off are inside it
    await emit({ item: "e3", kind: "fileChange", phase: "completed", status: "failed", detail: { changes: [{ path: `${DIR}/late.ts`, kind: "update", diff: "" }] } }); // Codex's own end comes late: a real failure
    expect(flow()).toEqual(["[bad.ts]", "[boom]", "[late.ts]", "Stopped", "fold: 3 steps · 0s"]);
  });
});

describe("S35: Default's own folder", () => {
  const OWN = "/Users/x/Thoth/Bots/Default";
  async function mountDefault(home: object | "waiting" = {}, start: object = {}, defaultHome: { path?: string } = {}) {
    tauri = fake();
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    await act(async () => root.render(<ChatPane api={tauri.api} defaultHome={defaultHome} />));
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0, ...start });
    if (home !== "waiting") await tauri.resolve("default_folder", home);
  }
  const blank = () => $("main .blank")!.textContent!;
  const chip = () => $<HTMLButtonElement>("button.folder")!;
  const note = () => host.textContent!;

  test("opening it sends nothing: the chip says Own folder and the folder is named as not made yet", async () => {
    await mountDefault();
    expect(chip().textContent).toContain(T.folder.own.chip);
    expect(blank()).toContain(T.folder.emptyFolder(T.folder.own.place));
    expect(blank()).toContain(`${T.folder.own.mcp} ${T.folder.own.later}`);
    expect([tauri.count("chat_refolder"), tauri.count("chat_send"), tauri.count("chat_mcp_servers")]).toEqual([0, 0, 0]);
  });

  test("a Claude chat says it can use the MCP servers added in Thoth's Settings, not Codex's", async () => {
    await mountDefault({}, { engine: "claude", model: "claude-opus-4-8" });
    expect(blank()).toContain(`${T.folder.own.mcpClaude}${T.folder.own.later}`);
    expect(blank()).not.toContain(T.folder.own.mcp);
  });

  test.each([["codex", T.folder.own.mcp], ["claude", T.folder.own.mcpClaude]])("%s: the line about MCP servers is not shown in another bot's folder", async (engine, line) => {
    const start = engine === "claude" ? { engine, model: "claude-opus-4-8" } : {};
    for (const [folder, shown] of [["/Users/x/Thoth/Bots/Maker", false], ["/Users/x/thoth/bots/Maker/sub", false], [OWN, true], ["/Users/x/Projects/app", true]] as const) {
      // a chat that has its folder asks no `default_folder`: the bot list names Default's own
      await mountDefault("waiting", { ...start, folder }, { path: OWN });
      expect([folder, blank().includes(line)]).toEqual([folder, shown]);
      await act(async () => root.unmount());
      host.remove();
    }
    await mountDefault({}, start); // one left for afterEach to take down
  });

  test.each([["codex", T.emptyTextOnly], ["claude", T.claude.emptyTextOnly]])("%s: until default_folder answers, the screen says neither text only nor No folder", async (engine, textOnly) => {
    await mountDefault("waiting", engine === "claude" ? { engine, model: "claude-opus-4-8" } : {});
    expect(blank()).not.toContain(textOnly);
    expect($("button.folder")).toBeNull();
    await tauri.resolve("default_folder", null); // no folder of its own here: now it is text only
    expect(blank()).toContain(textOnly);
    expect(chip().textContent).toContain(T.folder.none);
  });

  test("the first message makes the folder, then goes; no full home path is on screen", async () => {
    await mountDefault();
    await send("hello");
    expect(tauri.last("chat_refolder")).toEqual({ own: true });
    expect(tauri.count("chat_send")).toBe(0);
    await tauri.resolve("chat_refolder", { folder: OWN });
    expect(tauri.last("chat_send")).toMatchObject({ text: "hello" });
    expect(tauri.count("chat_send")).toBe(1);
    expect([...host.querySelectorAll("*")].some((e) => e.getAttribute("title")?.includes("/Users/x"))).toBe(false);
    expect(host.textContent).not.toContain("/Users/x");
  });

  test("a folder that can't be made: the message is back in the box with the reason, and the next send goes without one", async () => {
    await mountDefault();
    await send("hello");
    await tauri.reject("chat_refolder", "bot_folder", { why: "make" });
    expect(box().value).toBe("hello");
    expect(note()).toContain(T.folder.own.skipped("Default", T.folder.own.why.make));
    expect(tauri.count("chat_send")).toBe(0);
    await key(box(), "Enter");
    expect(tauri.last("chat_send")).toMatchObject({ text: "hello" });
    expect(tauri.count("chat_refolder")).toBe(1);
  });

  test("a folder the other engine has is said when the chat opens", async () => {
    await mountDefault({ skipped: { kind: "bot_folder", why: "in_use" } });
    expect(note()).toContain(T.folder.own.skipped("Default", T.folder.own.why.inUse(T.engine.claude)));
    await send("hello");
    expect(tauri.last("chat_send")).toMatchObject({ text: "hello" });
    expect(tauri.count("chat_refolder")).toBe(0);
  });

  test("a message sent with no folder keeps the reason in that chat", async () => {
    await mountDefault({ skipped: { kind: "bot_folder", why: "record" } });
    await send("hello");
    expect([tauri.count("chat_send"), tauri.count("chat_refolder")]).toEqual([1, 0]);
    const said = T.folder.own.skipped("Default", T.folder.own.why.record);
    expect(note()).toContain(said);
    await tauri.resolve("chat_send");
    expect(note()).toContain(said);
  });

  test("a chat that already has a folder, or No folder picked, never takes Default's own", async () => {
    await mountDefault();
    await click(chip());
    await click($$("[role=menu] [role^=menuitem]").find((e) => e.textContent!.startsWith(T.folder.none)));
    await send("hello");
    expect(tauri.last("chat_send")).toMatchObject({ text: "hello" });
    expect(tauri.count("chat_refolder")).toBe(0);
  });
});
