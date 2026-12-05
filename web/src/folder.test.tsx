// S10 PR 3 logic tests: a folder chat's steps, the Allow / Decline card and the folder chip (folder.ts, Steps.tsx,
// AskCard.tsx, FolderChip.tsx, their wiring in App.tsx and Chats.tsx). A fake Tauri stands in for Rust; never Codex.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { ChatPane } from "./App.tsx";
import { scopedApi } from "./Chats.tsx";
import { type Api } from "./chat.ts";
import { T } from "./copy.ts";
import {
  type ActivityPayload, type Card, type Row, type Step, ACTIVITY, APPROVAL, APPROVAL_CLOSED, MAX_OUT, addActivity, addCard, cardView, decisionOf, diffStats,
  endSteps, hasBody, joinTail, logLine, outputLines, placeFolderChats, refusedText, shownCommand, shownPath, stepView,
} from "./folder.ts";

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

  test("a card turns into one line; the decision sent for each answer; a nonce shows once", () => {
    expect(logLine(mcp(), "chat", "demo-app")).toEqual({ row: "log", id: "card-m1", kind: "mcp", how: "chat", target: "github · create_issue" });
    expect(["once", "chat", "declined", "reply"].map((a) => decisionOf(a as never))).toEqual(["once", "chat", "decline", "decline"]);
    const one = addCard([], mcp(), new Set());
    expect(addCard(one, mcp(), new Set())).toBe(one);
    expect(addCard([], mcp(), new Set(["m1"]))).toEqual([]);
    expect(addCard([], { turn: 1 } as Card, new Set())).toEqual([]);
  });

  test("a refused folder says why, by the rule Rust names; anything else says Codex couldn't start there", () => {
    expect(refusedText("/Users/x/link", { kind: "folder_refused", why: "symlink" })).toBe(`link (/Users/x/link). ${T.folder.why.symlink}`);
    expect(refusedText("/Users/x/.ssh", { kind: "folder_refused", why: "hidden_home" })).toBe(`.ssh (/Users/x/.ssh). ${T.folder.why.hidden_home}`);
    expect(refusedText("/x", { kind: "folder_refused", why: "toString" })).toBe(`x (/x). ${T.folder.why.other}`);
    expect(refusedText("/x", { kind: "timeout" })).toBe(`x (/x). ${T.folder.why.other}`);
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
      if (cmd === "chat_send") value = { turn: turns, text: String(value ?? "answer"), parts: [String(value ?? "answer")] };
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
const lines = () => $$("[data-testid=step], [data-testid=step-log]").map((e) => [e.dataset.kind, e.dataset.state, e.querySelector(".verb")!.textContent, e.querySelector(".tgt")!.textContent]);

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
    expect([...c.querySelectorAll(".ask-btns button")].map((b) => b.textContent)).toEqual([T.ask.decline, T.ask.once, T.ask.chat]);
    expect(document.activeElement).toBe(c.querySelector(".ask-btns button"));
    expect(status().textContent).toBe(`Codex · ${T.ask.status}`);
    expect(status().dataset.phase).toBe("needs");
    expect(box().placeholder).toBe(T.ask.placeholder);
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
    await act(async () => document.body.dispatchEvent(new KeyboardEvent("keydown", { key: "Shift", bubbles: true })));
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
      ["cmd", "failed", T.step.ran, "sleep 9"],
      ["file", "declined", T.step.log.stopped, "/Users/x/Projects/shared/ts.json"],
    ]);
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

  test("the queued message sent while a card waits declines it and goes as the reason, as the box does (Tester, #76)", async () => {
    await folderChat();
    await send("go");
    await type("Use the local config.");
    await key(box(), "Tab");
    expect($(".queued")).not.toBeNull();
    await card();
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
    expect(lines()[1]).toEqual(["cmd", "failed", T.step.ran, "npm run build"]);
    // a late end of the first turn still goes to the first turn
    await tauri.emit(ACTIVITY, { ...cmd("completed", { command: "npm test", exitCode: 0, output: "ok\n" }, "completed"), turn: 1 });
    expect(lines().map((l) => l[1])).toEqual(["done", "failed"]);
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
      ["menuitemradio", "true", `demo-app${DIR} · ${T.folder.lastUsed}`],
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
    expect($$("[role=menu] [role^=menuitem]")[0].textContent).toContain(DIR); // the last folder is still offered
    await click($$("[role=menu] [role^=menuitem]")[1]); // Choose folder…
    expect(tauri.has("chat_choose_folder")).toBe(true);
    await tauri.resolve("chat_choose_folder", "/Users/x/link");
    expect(tauri.last("chat_refolder")).toEqual({ folder: "/Users/x/link" });
    await tauri.reject("chat_refolder", "folder_refused", { why: "symlink" });
    expect($(".folder-err")!.textContent).toBe(`link (/Users/x/link). ${T.folder.why.symlink}`);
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
    expect($(".folder-err")!.textContent).toBe(`.config (/Users/x/.config). ${T.folder.why.hidden_home}`);
    expect(tauri.count("chat_refolder")).toBe(2);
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

  test("a saved folder chat whose folder is refused now: the error says why and where; Try again (Tester, #76)", async () => {
    await mount("Old folder chat");
    await tauri.reject("chat_start", "folder_refused", { why: "symlink", path: DIR });
    const err = $(".err")!;
    expect(err.querySelector("h2")!.textContent).toBe(T.error.openTitle);
    expect(err.querySelector("p")!.textContent).toBe(`${T.error.folderRefused(T.folder.why.symlink)} ${DIR}`);
    expect(err.querySelector("button")!.textContent).toBe(T.error.retry);
    await click(err.querySelector("button"));
    expect(tauri.count("chat_start")).toBe(2);
  });

  test("after the first message the folder is plain text; a saved folder chat shows it fixed; a text-only one shows no chip", async () => {
    await folderChat();
    await send("hi");
    expect(chip()).toBeNull();
    expect($(".folder.fixed")!.textContent).toBe("demo-app");
    expect($(".folder.fixed")!.getAttribute("title")).toBe(DIR);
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
