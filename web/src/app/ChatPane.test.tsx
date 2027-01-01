// Web tests for the chat screen with a fake Tauri invoke/listen (never real Codex).
// One test per row and edge of the state machine in docs/stories/S4-chat-screen.md.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { readFileSync } from "node:fs";
import { ChatPane as App } from "./ChatPane.tsx";
import { type Api, type Seg, type BoxState, COMPACTED, PIECE, emptyBox, putBack, edited, queueLines, waitingText, startingText, restartingText, errorCopy, paragraphs, addPiece, applyParts, answerParts, answerText, joinBack } from "../features/chat/chat.ts";
import { T } from "../copy/strings.ts";
import { COPY_MS } from "../ui/Copy.tsx";
import { compactChat } from "../features/chat/compact.ts";
import { CONTEXT } from "../features/chat/ContextRing.tsx";

// S19, S25: the one place the box asks Rust to compact (either engine); tests set its answer
const slashMock = vi.hoisted(() => ({ fn: vi.fn(), plain: null as null | (() => Promise<unknown>) })); // `plain`: not a vi.fn, which reports its own rejected promise as an error of the test
vi.mock("../features/chat/compact.ts", () => ({ compactChat: () => (slashMock.plain ?? slashMock.fn)() }));

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void; turn?: number; args?: Record<string, unknown> };

/** A fake of the two Tauri calls: every invoke waits until the test settles it.
 *  Like Rust, each chat_send gets the next turn number; its result, its error and its pieces carry it. */
function fakeTauri() {
  const calls: [string, unknown][] = [];
  const pending: Record<string, Pending[]> = {};
  const listened: string[] = [];
  const handlers: Record<string, ((e: { payload: unknown }) => void)[]> = {};
  let onPiece: ((e: { payload: unknown }) => void) | null = null;
  let turns = 0;
  const api: Api = {
    invoke: <T,>(cmd: string, args?: Record<string, unknown>) => {
      if (cmd === "models_list" || cmd === "chat_model") return Promise.reject({ kind: "internal" }); // S14: these tests have no model list (the picker has its own tests)
      calls.push([cmd, args]);
      const turn = cmd === "chat_send" ? ++turns : undefined;
      return new Promise<T>((resolve, reject) => (pending[cmd] ??= []).push({ resolve: resolve as (v: unknown) => void, reject, turn, args }));
    },
    listen: async (event, handler) => {
      listened.push(event);
      if (event === PIECE) onPiece = handler as (e: { payload: unknown }) => void;
      (handlers[event] ??= []).push(handler as (e: { payload: unknown }) => void);
      return () => {
        handlers[event] = (handlers[event] ?? []).filter((h) => h !== handler);
        if (event === PIECE) onPiece = null;
      };
    },
  };
  const settle = async (cmd: string, how: "resolve" | "reject", value: unknown, at = 0) => {
    const next = pending[cmd]?.splice(at, 1)[0];
    if (!next) throw new Error(`no pending ${cmd}`);
    // like Rust (S7): `parts` are the turn's agent messages, `text` the last one; a string is a one-message answer
    const parts = Array.isArray(value) ? (value as string[]) : [value as string];
    if (next.turn !== undefined) value = how === "resolve" ? { turn: next.turn, text: parts.at(-1), parts } : { ...(value as object), turn: next.turn };
    await act(async () => next[how](value));
  };
  return {
    api,
    calls,
    listened,
    count: (cmd: string) => calls.filter(([c]) => c === cmd).length,
    pending,
    resolve: (cmd: string, value: unknown = null) => settle(cmd, "resolve", value),
    reject: (cmd: string, kind: string, at = 0, extra: object = {}) => settle(cmd, "reject", { kind, message: `SECRET english text for ${kind}`, ...extra }, at),
    /** A piece of the last chat_send, or of the given turn */
    piece: async (item: string, text: string, turn = turns) => act(async () => onPiece?.({ payload: { turn, item, text } })),
    /** Any other event Rust sends (`chat://context`, `chat://compacted`) */
    emit: async (event: string, payload: unknown) => act(async () => (handlers[event] ?? []).forEach((h) => h({ payload }))),
  };
}

let root: Root;
let host: HTMLDivElement;
let tauri: ReturnType<typeof fakeTauri>;
/** Set by `mount`: tests that only read CSS never mount, and must not clean up an earlier test's screen */
let mounted = false;

const $ = <T extends Element = HTMLElement>(sel: string) => host.querySelector<T>(sel);
const box = () => $<HTMLTextAreaElement>("textarea")!;
const status = () => $("header .status")!.textContent;
/** Each answer as read (`.codex`; its reply actions come after it), without the code copy icon and its status line */
const answers = () =>
  [...host.querySelectorAll(".codex")].map((c) => {
    const copy = c.cloneNode(true) as Element;
    copy.querySelectorAll("button.code-copy, .code-copy + [role=status]").forEach((e) => e.remove());
    return copy.textContent;
  });
const alerts = () => [...host.querySelectorAll('[role="alert"]')];

async function mount(allowClaude = false) {
  tauri = fakeTauri();
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  mounted = true;
  await act(async () => root.render(<App api={tauri.api} allowClaude={allowClaude} />));
}
async function ready(allowClaude = false) {
  await mount(allowClaude);
  await tauri.resolve("chat_start");
}
const modelButton = () => $(".pick-in[aria-haspopup=menu]");
const chooseHaiku = () => [...host.querySelectorAll('[role="menuitemradio"]')].find((row) => row.textContent?.includes("Haiku")) ?? null;
async function choose() {
  await click(modelButton());
  await tauri.resolve("claude_status", "ready");
  await click($('[role="tab"][data-provider="claude"]')); // S16: Claude's models are under its mark
  await click(chooseHaiku());
  expect(tauri.calls.at(-1)).toEqual(["chat_new_claude", { model: "claude-haiku-5-5" }]);
}
async function type(value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!;
  await act(async () => {
    set.call(box(), value);
    box().dispatchEvent(new Event("input", { bubbles: true }));
  });
}
async function key(target: Element, init: KeyboardEventInit & { keyCode?: number }) {
  const e = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  if (init.keyCode !== undefined) Object.defineProperty(e, "keyCode", { value: init.keyCode });
  await act(async () => target.dispatchEvent(e));
  return e;
}
async function click(el: Element | null) {
  expect(el).not.toBeNull();
  await act(async () => (el as HTMLElement).click());
}
async function sendText(text: string) {
  await type(text);
  await key(box(), { key: "Enter" });
}

beforeEach(() => vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "Date"] }));
afterEach(async () => {
  if (mounted) {
    mounted = false;
    await act(async () => root.unmount());
    host.remove();
  }
  vi.useRealTimers();
});

describe("start", () => {
  test("starting: listens for pieces first, then chat_start; you can type while it starts", async () => {
    await mount();
    expect(tauri.listened).toEqual([PIECE, "chat://activity", "chat://approval", "chat://approval-closed", "chat://folder-restarted", "chat://suggestion", "chat://context", "chat://compacted", "chat://rules-unread"]);
    expect(tauri.calls.filter(([c]) => c !== "chat_capabilities")).toEqual([["chat_start", undefined]]);
    expect(tauri.count("chat_capabilities")).toBe(1); // S24: once per pane, asks Rust what a message sent in a running turn does
    expect(status()).toBe(`Codex · ${T.status.starting}`);
    expect($("main h2")!.textContent).toBe(T.startingTitle);
    expect(box().disabled).toBe(false);
    expect(box().placeholder).toBe(T.placeholder.ready);
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(true); // nothing to send yet
    await type("hi");
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(false);
  });

  test("ready and empty: the empty screen, focus in the box", async () => {
    await ready();
    expect(status()).toBe(`Codex · ${T.status.ready}`);
    expect($("main h2")!.textContent).toBe(T.emptyTitle);
    expect($("main")!.textContent).toContain(T.emptyTextOnly);
    expect(document.activeElement).toBe(box());
    expect(box().placeholder).toBe(T.placeholder.ready);
    expect($("button.send")!.getAttribute("aria-label")).toBe(T.send);
  });

  test.each([
    ["not_installed", T.error.not_installed.title, T.error.retryStart],
    ["not_signed_in", T.error.not_signed_in.title, T.error.retryStart],
    ["wrong_version", T.error.wrong_version.title, T.error.retryStart],
    ["rpc", T.error.other.title, T.error.restart],
    ["something_new", T.error.other.title, T.error.restart],
  ])("start error %s: Thai copy, focus on the action, which starts again", async (kind, title, label) => {
    await mount();
    await tauri.reject("chat_start", kind);
    expect(status()).toBe(`Codex · ${T.status.start_error}`);
    expect(alerts()).toHaveLength(1);
    expect(alerts()[0].querySelector("h2")!.textContent).toBe(title);
    expect(host.textContent).not.toContain("SECRET");
    expect(box().disabled).toBe(true);
    expect(box().placeholder).toBe(T.placeholder.startFailed);
    const action = alerts()[0].querySelector("button")!;
    expect(action.textContent).toBe(label);
    expect(document.activeElement).toBe(action);
    await click(action);
    await click(action); // the second press does nothing while starting
    expect(tauri.count("chat_start")).toBe(2);
    expect(status()).toBe(`Codex · ${T.status.starting}`);
    await tauri.resolve("chat_start");
    expect(alerts()).toHaveLength(0);
    expect(document.activeElement).toBe(box());
  });

  test("a background sign-in failure uses the startup screen and keeps the draft", async () => {
    await mount();
    await tauri.resolve("chat_start", { chat: "one", turns: [] });
    expect(box().disabled).toBe(false);
    await type("unfinished draft");
    await tauri.reject("chat_check_account", "not_signed_in");
    expect($(".err code")!.textContent).toBe("codex login");
    expect(box().value).toBe("unfinished draft");
    await click($(".err button"));
    expect(tauri.calls.at(-1)).toEqual(["chat_start", { retrySignIn: true }]);
    await tauri.resolve("chat_start", { chat: "one", turns: [] });
    await tauri.resolve("chat_check_account");
    expect(box().disabled).toBe(false);
    expect(box().value).toBe("unfinished draft");
  });

  test("Send during sign-in restores the unsent message and shows the login command", async () => {
    await mount();
    await tauri.resolve("chat_start", { chat: "one", turns: [] });
    await sendText("my first message");
    await tauri.reject("chat_check_account", "not_signed_in");
    await tauri.reject("chat_send", "not_signed_in");
    expect($(".err code")!.textContent).toBe("codex login");
    expect(box().value).toBe("my first message");
  });

  test.each(["account first", "send first"])("Stop before sign-in keeps the login card and unsent text (%s)", async (order) => {
    await mount();
    await tauri.resolve("chat_start", { chat: "one", turns: [] });
    await sendText("unsent question");
    await click($("button.stop"));
    if (order === "account first") await tauri.reject("chat_check_account", "not_signed_in");
    await tauri.reject("chat_send", "not_sent");
    if (order === "send first") await tauri.reject("chat_check_account", "not_signed_in");
    expect(box().value).toBe("unsent question");
    expect($(".err code")?.textContent).toBe("codex login");
    expect(tauri.count("chat_send")).toBe(1);
  });

  test("not signed in shows the command as code", async () => {
    await mount();
    await tauri.reject("chat_start", "not_signed_in");
    expect($(".err code")!.textContent).toBe("codex login");
  });
});

describe("a turn", () => {
  test("send with Enter: your message, the box is cleared, waiting line counts seconds", async () => {
    await ready();
    await sendText("สวัสดี\nบรรทัดสอง");
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "สวัสดี\nบรรทัดสอง" }]);
    expect(box().value).toBe("");
    expect(document.activeElement).toBe(box());
    expect($(".you")!.textContent).toBe(`${T.you}สวัสดี\nบรรทัดสอง`);
    expect(status()).toBe(`Codex · ${T.status.working}`);
    expect($(".wait")!.textContent).toBe(T.waiting(0));
    await act(async () => vi.advanceTimersByTime(3000));
    expect($(".wait")!.textContent).toBe(T.waiting(3000));
    expect($("button.send")).toBeNull();
    expect($("button.stop")!.getAttribute("aria-label")).toBe(T.stop);
    expect($(".hint")!.textContent).toBe(T.hint.working.join(""));
  });

  test("send with the button", async () => {
    await ready();
    await type("hi");
    await click($("button.send"));
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "hi" }]);
  });

  test("stream: pieces are deltas, a new item starts a paragraph, the mark sits at the end until done", async () => {
    await ready();
    await sendText("q");
    await tauri.piece("m0", "Let ");
    expect($(".wait")).toBeNull();
    await tauri.piece("m0", "me");
    await tauri.piece("m1", "It is ");
    await tauri.piece("m1", "12:00.");
    const ps = [...host.querySelectorAll(".codex p")].map((p) => p.textContent);
    expect(ps).toEqual(["Let me", "It is 12:00."]);
    expect(host.querySelectorAll(".mark")).toHaveLength(1);
    expect($(".codex p:last-child .mark")).not.toBeNull();
    await tauri.resolve("chat_send", ["Let me", "It is 12:00."]);
    expect($(".mark")).toBeNull();
    // S7: Rust's parts (one per agent message) match the shown parts, so the whole answer stays
    expect(ps).toEqual([...host.querySelectorAll(".codex p")].map((p) => p.textContent));
    expect(status()).toBe(`Codex · ${T.status.ready}`);
    expect($("button.send")).not.toBeNull();
  });

  test("the shown text stays when it matches the resolved text", async () => {
    await ready();
    await sendText("q");
    await tauri.piece("m1", "Hello\n\nworld");
    await tauri.resolve("chat_send", "Hello\n\nworld");
    expect([...host.querySelectorAll(".codex p")].map((p) => p.textContent)).toEqual(["Hello", "world"]);
  });

  test("the next turn goes under the first, in the same chat", async () => {
    await ready();
    await sendText("one");
    await tauri.resolve("chat_send", "first");
    await sendText("two");
    await tauri.piece("m1", "second");
    await tauri.resolve("chat_send", "second");
    expect(answers()).toEqual(["Codex: first", "Codex: second"]);
    expect(tauri.count("chat_start")).toBe(1);
  });

  test("Codex text is Markdown, and its HTML is never HTML (S6); your text is plain text", async () => {
    await ready();
    await sendText("<b>me</b> **plain**");
    await tauri.piece("m1", '<img src=x onerror="alert(1)"> **bold** ```code```');
    expect(host.querySelector("img, b")).toBeNull();
    expect($(".codex p")!.textContent).toBe('<img src=x onerror="alert(1)"> bold code');
    expect($(".codex strong")!.textContent).toBe("bold");
    expect($(".codex p code")!.textContent).toBe("code");
    expect($(".you")!.textContent).toBe(`${T.you}<b>me</b> **plain**`);
  });

  test("a link in an answer opens through the opener command with the checked URL; a refused open does nothing more (S6)", async () => {
    await ready();
    await sendText("q");
    await tauri.resolve("chat_send", "see [docs](https://v2.tauri.app) and [bad](javascript:alert(1))");
    expect(host.querySelectorAll(".codex a")).toHaveLength(1);
    await click($(".codex a"));
    const page = location.href;
    expect(tauri.calls.at(-1)).toEqual(["plugin:opener|open_url", { url: "https://v2.tauri.app/" }]);
    await tauri.reject("plugin:opener|open_url", "denied"); // no fallback: the window stays where it is
    expect(location.href).toBe(page);
    expect(tauri.calls.filter(([c]) => c === "plugin:opener|open_url")).toHaveLength(1);
    expect(alerts()).toHaveLength(0);
  });

  test("pieces after the turn ended change nothing", async () => {
    await ready();
    await sendText("q");
    await tauri.resolve("chat_send", "done text");
    await tauri.piece("m9", "late piece");
    expect(answers()).toEqual(["Codex: done text"]);
  });
});

describe("stop", () => {
  test("Stop: one chat_stop however often it is pressed; partial text stays with the stopped line", async () => {
    await ready();
    await sendText("count");
    await tauri.piece("m1", "1 2 3");
    await click($("button.stop"));
    await click($("button.stop"));
    await key(document.body, { key: "Escape" });
    expect(tauri.count("chat_stop")).toBe(1);
    expect($("button.stop")).not.toBeNull(); // stays until the turn ends
    await tauri.reject("chat_send", "stopped");
    expect($(".after")!.textContent).toBe(T.stoppedKept);
    expect($(".codex p")!.textContent).toBe("1 2 3");
    expect(alerts()).toHaveLength(0); // stopped is not an error
    expect(status()).toBe(`Codex · ${T.status.ready}`);
    expect(document.activeElement).toBe(box()); // focus was on Stop, which is gone
  });

  test("Esc anywhere stops; stopped before any piece shows only the stopped line", async () => {
    await ready();
    await sendText("q");
    await key(document.body, { key: "Escape" });
    expect(tauri.count("chat_stop")).toBe(1);
    await tauri.reject("chat_send", "stopped");
    expect(answers()).toEqual([`Codex: ${T.stopped}`]);
  });

  test("Stop names its turn, and a Stop before Codex got the message gives the message back (Security and Tester, #53 round 2)", async () => {
    await ready();
    await sendText("first question");
    await key(document.body, { key: "Escape" });
    expect(tauri.calls.at(-1)).toEqual(["chat_stop", { turn: 1 }]);
    await type("a new draft");
    await tauri.reject("chat_send", "not_sent");
    expect(answers()).toEqual([]); // nothing was sent, nothing is saved: no turn stays on screen only
    expect(box().value).toBe("first question\n\na new draft"); // the message first, then what was typed since
    expect(alerts()).toHaveLength(0);
    expect(status()).toBe(`Codex · ${T.status.ready}`);
    await sendText("second");
    await key(document.body, { key: "Escape" });
    expect(tauri.calls.at(-1)).toEqual(["chat_stop", { turn: 2 }]);
  });

  test("Esc when nothing runs does nothing", async () => {
    await ready();
    await key(document.body, { key: "Escape" });
    expect(tauri.count("chat_stop")).toBe(0);
  });

  test("stop pressed while the answer finishes: the promise decides (done, no stopped line)", async () => {
    await ready();
    await sendText("q");
    await tauri.piece("m1", "full answer");
    await click($("button.stop"));
    await tauri.resolve("chat_send", "full answer");
    expect($(".after")).toBeNull();
    expect(answers()).toEqual(["Codex: full answer"]);
    // the next turn gets its own stop
    await sendText("again");
    await click($("button.stop"));
    expect(tauri.count("chat_stop")).toBe(2);
  });

  test("a stop sent for one turn never stops the next: the old turn's result is ignored", async () => {
    await ready();
    await sendText("a");
    await tauri.reject("chat_send", "stopped");
    await sendText("b");
    await tauri.piece("m1", "b answer");
    expect($(".mark")).not.toBeNull();
    expect(status()).toBe(`Codex · ${T.status.working}`);
  });
});

describe("busy and long text", () => {
  test("while working: Enter does not send a new turn (S7: it steers instead, see below)", async () => {
    await ready();
    await sendText("first");
    await type("next one");
    await key(box(), { key: "Enter" });
    expect(tauri.count("chat_send")).toBe(1);
    expect(tauri.calls.at(-1)).toEqual(["chat_steer", { text: "next one", turn: 1 }]);
    expect(box().disabled).toBe(false);
  });

  test("busy from Rust: the turn is removed, its text goes back in the box, busy hint", async () => {
    await ready();
    await sendText("hello");
    await tauri.reject("chat_send", "busy");
    expect(host.querySelectorAll(".you")).toHaveLength(0);
    expect(box().value).toBe("hello");
    expect($(".hint")!.textContent).toBe(T.hint.busy);
    expect($(".hint")!.className).toBe("hint"); // a warning: shown, not screen-reader only
    expect(alerts()).toHaveLength(0);
  });

  test("text over 64 KB: Send off, hint, Enter does not send", async () => {
    await ready();
    await type("ก".repeat(21846)); // 3 bytes each: 65,538 bytes
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(true);
    expect($(".hint")!.textContent).toBe(T.hint.tooLong);
    expect($(".hint")!.className).toBe("hint"); // a warning: shown
    await key(box(), { key: "Enter" });
    expect(tauri.count("chat_send")).toBe(0);
    await type("ก".repeat(21845)); // 65,535 bytes: fine
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(false);
    expect($(".hint")!.textContent).toBe(T.hint.ready.join(""));
    expect($(".hint")!.className).toBe("hint sr"); // key hint: screen readers only
  });

  test("text_too_long from Rust (backup): error in the turn, no action, text back in the box", async () => {
    await ready();
    await sendText("long");
    await tauri.reject("chat_send", "text_too_long");
    expect(alerts()[0].querySelector("h2")!.textContent).toBe(T.error.text_too_long.title);
    expect(alerts()[0].querySelector("button")).toBeNull();
    expect(box().value).toBe("long");
  });
});

describe("turn errors", () => {
  test.each(["process_died", "closed"])("%s during the stream (S8 decision 4): partial text stays, the message goes back in the box, the next send restarts", async (kind) => {
    await ready();
    await sendText("question");
    await tauri.piece("m1", "partial");
    await tauri.reject("chat_send", kind);
    expect($(".codex p")!.textContent).toBe("partial");
    expect(alerts()).toHaveLength(1);
    expect(alerts()[0].querySelector("h2")!.textContent).toBe(T.error.process_died.title);
    expect(alerts()[0].textContent).toContain(T.error.process_died.body);
    expect(alerts()[0].querySelector("button")).toBeNull(); // nothing to press: the next send restarts
    expect(box().value).toBe("question");
    expect(status()).toBe(`Codex · ${T.status.ready}`);
    const starts = tauri.count("chat_start");
    await key(box(), { key: "Enter" });
    expect(tauri.count("chat_start")).toBe(starts); // Rust restarts and resumes inside this one send
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "question" }]);
    const notes = [...host.querySelectorAll(".note")].map((n) => n.textContent);
    expect(notes).toEqual([T.restarted]);
    await tauri.resolve("chat_send", "fine");
    expect(answers().at(-1)).toBe("Codex: fine");
    await sendText("next");
    expect(host.querySelectorAll(".note")).toHaveLength(1); // only the send right after
  });

  test.each([
    ["timeout", T.error.timeout.title, T.error.resend, "chat_send"],
    ["turn_failed", T.error.turn_failed.title, T.error.resend, "chat_send"],
    ["not_started", T.error.other.title, T.error.restart, "chat_start"],
    ["protocol", T.error.other.title, T.error.restart, "chat_start"],
    ["unsafe", T.error.other.title, T.error.restart, "chat_start"],
    ["internal", T.error.other.title, T.error.restart, "chat_start"],
  ])("%s during the stream: partial text stays, Thai copy, the action works once", async (kind, title, label, calls) => {
    await ready();
    await sendText("question");
    await tauri.piece("m1", "partial");
    await tauri.reject("chat_send", kind);
    expect($(".codex p")!.textContent).toBe("partial");
    expect(alerts()).toHaveLength(1);
    expect(alerts()[0].querySelector("h2")!.textContent).toBe(title);
    expect(host.textContent).not.toContain("SECRET");
    expect(document.activeElement).not.toBe(alerts()[0].querySelector("button")); // turn errors do not take focus
    expect(status()).toBe(`Codex · ${T.status.ready}`);
    const before = tauri.count(calls);
    const action = alerts()[0].querySelector("button")!;
    expect(action.textContent).toBe(label);
    await click(action);
    expect(tauri.count(calls)).toBe(before + 1);
    expect(alerts()[0].querySelector("button")).toBeNull(); // used: gone
    if (calls === "chat_send") {
      expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "question" }]);
      expect(host.querySelectorAll(".you")).toHaveLength(2);
    } else {
      expect(status()).toBe(`Codex · ${T.status.starting}`);
      expect(host.querySelectorAll(".you")).toHaveLength(1); // the transcript stays
      await tauri.resolve("chat_start");
      expect(status()).toBe(`Codex · ${T.status.ready}`);
    }
  });

  test("an error action does nothing while another turn runs", async () => {
    await ready();
    await sendText("a");
    await tauri.reject("chat_send", "timeout");
    await sendText("b");
    const action = alerts()[0].querySelector<HTMLButtonElement>("button")!;
    expect(action.disabled).toBe(true);
    await click(action);
    expect(tauri.count("chat_send")).toBe(2);
  });
});

describe("closing the window", () => {
  test("mid-stream: chat_close, and the closed result that follows shows nothing", async () => {
    await ready();
    await sendText("q");
    await tauri.piece("m1", "part");
    await act(async () => window.dispatchEvent(new Event("pagehide")));
    expect(tauri.count("chat_close")).toBe(1);
    await tauri.reject("chat_send", "closed");
    expect(alerts()).toHaveLength(0);
  });
});

describe("keys", () => {
  test("Shift+Enter is a new line, not a send", async () => {
    await ready();
    await type("a");
    const e = await key(box(), { key: "Enter", shiftKey: true });
    expect(e.defaultPrevented).toBe(false);
    expect(tauri.count("chat_send")).toBe(0);
  });

  test("Enter while composing Thai (isComposing, or keyCode 229 in WebKit) does not send", async () => {
    await ready();
    await type("สวัสดี");
    expect((await key(box(), { key: "Enter", isComposing: true })).defaultPrevented).toBe(false);
    expect((await key(box(), { key: "Enter", keyCode: 229 })).defaultPrevented).toBe(false);
    expect(tauri.count("chat_send")).toBe(0);
    await key(box(), { key: "Enter" });
    expect(tauri.count("chat_send")).toBe(1);
  });

  test("Enter with only spaces does not send", async () => {
    await ready();
    await type("   \n ");
    await key(box(), { key: "Enter" });
    expect(tauri.count("chat_send")).toBe(0);
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(true);
  });
});

describe("scrolling while streaming", () => {
  /** Gives main a fake layout: content height and view height */
  function layout(content: number, view = 400) {
    const m = $("main")!;
    Object.defineProperty(m, "scrollHeight", { configurable: true, get: () => content });
    Object.defineProperty(m, "clientHeight", { configurable: true, get: () => view });
    return m;
  }
  async function scrollTo(m: HTMLElement, top: number) {
    await act(async () => {
      m.scrollTop = top;
      m.dispatchEvent(new Event("scroll"));
    });
  }

  test("at the bottom: pieces keep the view pinned and the jump button never shows", async () => {
    await ready();
    const m = layout(1000);
    await sendText("q");
    expect(m.scrollTop).toBe(1000);
    await scrollTo(m, 1000 - 400 - 48); // within 48px of the end: still following
    layout(1200);
    await tauri.piece("m1", "more");
    expect(m.scrollTop).toBe(1200);
    expect($(".jump")).toBeNull();
  });

  test("scrolled up: the view stays, the jump button shows; jump goes back down and follows again", async () => {
    await ready();
    const m = layout(1000);
    await sendText("q");
    await scrollTo(m, 100);
    expect($(".jump")!.textContent).toBe(T.jump);
    layout(1500);
    await tauri.piece("m1", "more text");
    expect(m.scrollTop).toBe(100); // never pulled down while reading
    await click($(".jump"));
    expect(m.scrollTop).toBe(1500);
    expect($(".jump")).toBeNull();
    layout(1800);
    await tauri.piece("m1", " and more");
    expect(m.scrollTop).toBe(1800);
  });

  test("scrolling back near the end turns follow on; the jump button hides when the turn ends", async () => {
    await ready();
    const m = layout(1000);
    await sendText("q");
    await scrollTo(m, 0);
    expect($(".jump")).not.toBeNull();
    await tauri.resolve("chat_send", "x");
    expect($(".jump")).toBeNull();
    expect(m.scrollTop).toBe(0); // the view stays where you are
  });

  test("send turns follow back on and jumps to your message", async () => {
    await ready();
    const m = layout(1000);
    await sendText("a");
    await tauri.resolve("chat_send", "x");
    await scrollTo(m, 0);
    layout(1300);
    await sendText("b");
    expect(m.scrollTop).toBe(1300);
  });

  test("a narrower window or a taller text box keeps the bottom in view while following, never when scrolled up", async () => {
    await ready();
    const m = layout(1000);
    await sendText("q");
    await tauri.resolve("chat_send", "x");
    layout(1400, 300); // narrower window: the same text wraps into more lines
    await act(async () => window.dispatchEvent(new Event("resize")));
    expect(m.scrollTop).toBe(1400);
    layout(1450, 250); // the text box grew, the transcript got shorter
    await type("line 1\nline 2\nline 3");
    expect(m.scrollTop).toBe(1450);
    await scrollTo(m, 0);
    layout(1600, 300);
    await act(async () => window.dispatchEvent(new Event("resize")));
    expect(m.scrollTop).toBe(0); // scrolled up: a resize never pulls you down
  });
});

describe("helpers and style rules", () => {
  test("waiting and starting time format", () => {
    expect(waitingText(0)).toBe(T.waiting(0));
    expect(waitingText(59_999)).toBe(T.waiting(59000));
    expect(waitingText(65_000)).toBe(T.waiting(65000));
    expect(T.waiting(65_000)).not.toBe(T.waiting(5_000)); // minutes and seconds, not 65 s cut to 5
    expect(startingText(3_400)).toBe(T.starting(3000));
    expect(startingText(61_000)).toBe(T.starting(61000));
    expect(restartingText(3_400)).toBe(T.restarting(3000));
  });

  test("paragraphs split on blank lines and keep single line breaks", () => {
    expect(paragraphs("a\nb\n\nc\n \n\nd")).toEqual(["a\nb", "c", "d"]);
  });

  test("stopped and busy are not error copy; closed reads as process_died", () => {
    expect(errorCopy("closed")).toBe(errorCopy("process_died"));
    expect(errorCopy("toString").title).toBe(T.error.other.title);
  });

  test("colors, fonts and sizes live only in tokens.css (a theme changes one file)", () => {
    const read = (f: string) => readFileSync(new URL(f, import.meta.url), "utf8");
    for (const f of ["../styles/app.css", "./ChatPane.tsx", "../ui/Brand.tsx", "../ui/icons.tsx", "../features/folder/Steps.tsx", "../features/folder/AskCard.tsx", "../features/memory/SuggestCard.tsx", "../features/chat/ContextRing.tsx", "../features/chat/SlashMenu.tsx", "../features/folder/FolderChip.tsx", "../features/claude/ClaudeLook.tsx"]) {
      const src = read(f);
      expect(src, f).not.toMatch(/#[0-9a-fA-F]{3,8}\b|rgba?\(|hsla?\(/);
      expect(src, f).not.toMatch(/Noto|Oswald|Plex|system-ui|sans-serif/);
    }
    expect(read("./ChatPane.tsx")).not.toMatch(/dangerouslySetInnerHTML|innerHTML|outerHTML|insertAdjacentHTML/);
    expect(read("../styles/tokens.css")).toMatch(/--font-text: "Noto Sans Thai", system-ui, sans-serif;/);
    expect(read("../styles/tokens.css")).toMatch(/--font-display: "Oswald", "Noto Sans Thai Title", "Noto Sans Thai", sans-serif;/);
    expect(read("../styles/tokens.css")).toMatch(/--font-label: "Oswald", "Noto Sans Thai Label", "Noto Sans Thai", sans-serif;/);
    expect(read("../styles/tokens.css")).toMatch(/--font-name: Futura, "Avenir Next", sans-serif;/);
    const css = read("../styles/app.css"); // the brand face is only the header's name
    expect(css.match(/var\(--font-name\)/g)).toHaveLength(1);
    expect(css).toMatch(/header h1 \{[^}]*var\(--font-name\)/);
    // S10 card (owner, #76): 28 px buttons, 8 px under "Codex says" (p.why beats .codex p:last-child, which had made it 0)
    expect(css).toMatch(/\n\.ask-card \.act \{ min-height: var\(--control-small\);/);
    expect(css).toMatch(/\n\.ask-card p\.why \{ margin: 0 0 var\(--s2\);/);
  });

  test("the header shows the brand: the Pylon mark (decorative, 16 px) and the name Thoth in the brand face only", async () => {
    await mount();
    const h1 = $("header h1")!;
    expect(h1.textContent).toBe("Thoth");
    const mark = h1.querySelector("svg.mark-brand")!;
    expect(mark.getAttribute("aria-hidden")).toBe("true");
    expect([mark.getAttribute("width"), mark.getAttribute("height")]).toEqual(["16", "16"]);
  });

  test("buttons that cannot be pressed look it; Stop is a soft square in a white circle (theme-gray)", () => {
    const read = (f: string) => readFileSync(new URL(f, import.meta.url), "utf8");
    const css = read("../styles/app.css");
    const rule = (sel: string) => css.match(new RegExp(sel.replaceAll(".", "\\.") + "\\s*\\{([^}]*)\\}"))?.[1];
    expect(rule(".act:disabled"), ".act:disabled").toMatch(/background: var\(--hover\);.*color: var\(--ink-2\);.*box-shadow: none;/); // direction A: no outlined buttons, off = faint fill
    expect(rule(".send:disabled"), ".send:disabled").toMatch(/background: var\(--soft\);.*color: var\(--ink-2\);/);
    expect(rule(".btn")).toMatch(/width: var\(--round\);.*height: var\(--round\);.*border-radius: var\(--r-round\);/);
    expect(read("./ChatPane.tsx")).toMatch(/<rect x="5" y="5" width="8" height="8" rx="1.5"/);
    expect(css).toMatch(/@media \(prefers-reduced-motion: reduce\) \{[\s\S]*?\*::after \{ animation: none !important; \}/); // the steps' spinner stops (the context ring never moves)
  });
});

describe("found in review (Tester, ab5e3cf and 853b28f)", () => {
  test("A's first piece arrives only after A ended and B started: B shows only its own text, also after B fails", async () => {
    await ready();
    await sendText("A");
    await tauri.resolve("chat_send", "answer A"); // A ended before any of its pieces arrived
    await sendText("B");
    await tauri.piece("a1", "LATE A", 1);
    await tauri.piece("b1", "answer B", 2);
    await tauri.reject("chat_send", "turn_failed");
    expect(answers()[0]).toBe("Codex: answer A");
    expect(answers()[1]).toContain("answer B");
    expect(answers()[1]).not.toContain("LATE A");
    expect(status()).toBe(`Codex · ${T.status.ready}`); // not stuck
  });

  test("Stop during a resend, and Rust closes Codex: the turn ends with its text, nothing starts or sends by itself", async () => {
    await ready();
    await sendText("hello");
    await tauri.reject("chat_send", "turn_failed");
    await click($(".act"));
    await tauri.piece("m1", "partial");
    await key(window.document.body, { key: "Escape" });
    await tauri.reject("chat_send", "closed"); // Codex did not confirm the stop, so Rust closed it
    expect(answers().at(-1)).toContain("partial");
    expect(tauri.count("chat_start")).toBe(1);
    expect(tauri.count("chat_send")).toBe(2);
    expect(host.querySelector(".note")).toBeNull();
  });

  test("Stop during a resend before any text, and Rust closes Codex: nothing starts or sends by itself", async () => {
    await ready();
    await sendText("hello");
    await tauri.reject("chat_send", "timeout");
    await click($(".act"));
    await key(window.document.body, { key: "Escape" });
    await tauri.reject("chat_send", "closed");
    expect([tauri.count("chat_start"), tauri.count("chat_send")]).toEqual([1, 2]);
    expect(alerts().length).toBe(2);
  });

  test("a resend that showed text and then gets closed keeps its text and shows the error, no restart", async () => {
    await ready();
    await sendText("hello");
    await tauri.reject("chat_send", "timeout");
    await click($(".act"));
    await tauri.piece("m1", "partial");
    await tauri.reject("chat_send", "closed");
    expect(answers().at(-1)).toContain("partial");
    expect([tauri.count("chat_start"), tauri.count("chat_send")]).toEqual([1, 2]);
  });

  test("a resend after starting Codex again is not resent again: a second closed shows the error", async () => {
    await ready();
    await sendText("hello");
    await tauri.reject("chat_send", "timeout");
    await click($(".act"));
    await tauri.reject("chat_send", "closed");
    await tauri.resolve("chat_start");
    expect(tauri.count("chat_send")).toBe(3);
    await tauri.reject("chat_send", "closed");
    expect(tauri.count("chat_start")).toBe(2);
    expect(tauri.count("chat_send")).toBe(3);
    expect(status()).toBe(`Codex · ${T.status.ready}`);
    expect(alerts().length).toBe(2); // the timeout, then the closed process
  });

  test("a late piece from the last turn never shows in the next turn, also when the next turn fails", async () => {
    await ready();
    await sendText("A");
    await tauri.piece("a1", "answer A");
    await tauri.resolve("chat_send", "answer A");
    await sendText("B");
    await tauri.piece("b1", "answer B");
    await tauri.piece("a1", " LATE A", 1); // A's piece arrives after B started
    await tauri.reject("chat_send", "turn_failed");
    expect(answers()[1]).toContain("answer B");
    expect(answers()[1]).not.toContain("LATE A");
    expect(answers()[0]).toBe("Codex: answer A");
  });

  test("resend after a timeout that closed Codex: starts Codex again and sends the same text once", async () => {
    await ready();
    await sendText("hello");
    await tauri.reject("chat_send", "timeout");
    await click($(".act"));
    expect(tauri.count("chat_send")).toBe(2);
    await tauri.reject("chat_send", "closed"); // Rust closed the process after the timeout
    expect(alerts()).toHaveLength(1); // no second error box
    expect(status()).toBe(`Codex · ${T.status.starting}`);
    expect(tauri.count("chat_start")).toBe(2);
    await tauri.resolve("chat_start");
    expect(tauri.count("chat_send")).toBe(3);
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "hello" }]);
    expect(status()).toBe(`Codex · ${T.status.working}`);
    await tauri.resolve("chat_send", "hi");
    expect(host.querySelectorAll(".you")).toHaveLength(2); // the failed turn and the one that worked
    expect(answers().at(-1)).toBe("Codex: hi");    const notes = [...host.querySelectorAll(".note")];
    expect(notes.map((n) => n.textContent)).toEqual([T.restarted]); // UX/UI: one line, before the resent turn, stays
    expect(notes[0].getAttribute("role")).toBe("status");
    expect(notes[0].nextElementSibling?.className).toBe("you");
    expect(host.querySelectorAll(".you")[1].previousElementSibling).toBe(notes[0]);
  });

  test("resend after a timeout, and Codex cannot start again: the start error shows, nothing is sent", async () => {
    await ready();
    await sendText("hello");
    await tauri.reject("chat_send", "timeout");
    await click($(".act"));
    await tauri.reject("chat_send", "closed");
    await tauri.reject("chat_start", "not_installed");
    expect(status()).toBe(`Codex · ${T.status.start_error}`);
    expect(tauri.count("chat_send")).toBe(2);
    expect(host.querySelector(".note")).toBeNull(); // the start error says it instead
  });

  test("Send pressed with the keyboard: focus goes back to the text box, not to Stop", async () => {
    await ready();
    await type("hello");
    const send = $<HTMLButtonElement>(".send")!;
    send.focus();
    await click(send);
    expect(tauri.count("chat_send")).toBe(1);
    expect(document.activeElement).toBe(box());
  });
});

describe("S5 polish (docs/stories/S5-polish.md, items from design/S5-polish/audit.md)", () => {
  const read = (f: string) => readFileSync(new URL(f, import.meta.url), "utf8");
  /** The body of one CSS rule, by its exact selector */
  const rule = (sel: string) => {
    const m = read("../styles/app.css").match(new RegExp("(?:^|\\n|\\}\\s*)" + sel.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "\\s*\\{([^}]*)\\}"));
    expect(m, sel).not.toBeNull();
    return m![1];
  };
  /** Gives an element a fake box on screen */
  const rect = (el: Element, top: number, height: number) =>
    Object.defineProperty(el, "getBoundingClientRect", { configurable: true, value: () => ({ top, bottom: top + height, height, left: 0, right: 0, width: 0, x: 0, y: top }) });
  const scroll = async () => act(async () => $("main")!.dispatchEvent(new Event("scroll")));

  test("1: the error title is not a flex row, so WebKit wraps it like text; the icon sits in the line", () => {
    expect(rule(".err h2")).not.toMatch(/display:\s*flex/);
    expect(rule(".err h2 svg")).toMatch(/display: inline-block;/);
  });

  test("2: the jump button floats over the footer, so showing it never moves the text (measured: docs/stories/S5-polish.md)", () => {
    expect(rule("footer")).toMatch(/position: relative;/);
    expect(rule(".jump-wrap")).toMatch(/position: absolute;.*bottom: 100%;/);
    expect(rule(".jump-wrap")).toMatch(/pointer-events: none;/); // the empty sides never block a click on the text
    expect(rule(".jump")).toMatch(/pointer-events: auto;/);
  });

  test("2: the jump button stays before the text box in Tab order", async () => {
    await ready();
    await sendText("q");
    await act(async () => {
      Object.defineProperty($("main")!, "scrollHeight", { configurable: true, get: () => 1000 });
      Object.defineProperty($("main")!, "clientHeight", { configurable: true, get: () => 400 });
    });
    $("main")!.scrollTop = 0;
    await scroll();
    const order = [...host.querySelectorAll("footer button, footer textarea")].map((e) => e.className || e.tagName);
    expect(order).toEqual(["jump", "TEXTAREA", "btn stop"]);
  });

  test("4: one row: text box and button together; the hint under the box; the box label is for screen readers", async () => {
    await ready();
    const inBox = [...$(".box")!.children].map((e) => e.tagName + "." + e.className);
    expect(inBox).toEqual(["LABEL.sr", "TEXTAREA.", "BUTTON.btn send"]);
    const label = $<HTMLLabelElement>(".box label")!;
    expect(label.textContent).toBe(T.boxLabel);
    expect(label.htmlFor).toBe(box().id);
    const hint = $(".box")!.nextElementSibling!;
    expect(hint.className).toBe("hint sr"); // theme-gray: key hints are for screen readers; the button title shows them
    expect(hint.textContent).toBe(T.hint.ready.join(""));
    expect(box().getAttribute("aria-describedby")).toBe(hint.id);
    expect(host.querySelector(".row")).toBeNull();
    await sendText("q");
    // no spinner beside Stop any more (S13): Stop is first until Codex reports the context, then the ring comes before it
    expect([...$(".box")!.children].map((e) => e.className).slice(-2)).toEqual(["", "btn stop"]);
    expect($(".box .spin")).toBeNull();
    expect($(".box")!.nextElementSibling!.textContent).toBe(T.hint.working.join(""));
  });

  test("5: empty and starting sit just above the text box; one title size at every width", () => {
    expect(rule(".col.blank")).toMatch(/justify-content: flex-end;/);
    expect(rule(".blank > h2")).toMatch(/var\(--title-size\)/);
  });

  test("6: the new empty-view copy", async () => {
    await ready();
    expect([...host.querySelectorAll(".blank > p")].map((p) => p.textContent)).toEqual([
      T.emptyTextOnly,
      T.emptySaved,
    ]);
  });

  test("7: a text box you cannot type in looks it (start error), not while starting, ready or working", async () => {
    await mount();
    expect($(".box")!.className).toBe("box");
    await tauri.reject("chat_start", "not_installed");
    expect($(".box")!.className).toBe("box off");
    await click(alerts()[0].querySelector("button"));
    await tauri.resolve("chat_start");
    expect($(".box")!.className).toBe("box");
    await sendText("q");
    expect($(".box")!.className).toBe("box");
    expect(rule(".box.off")).toMatch(/background: transparent;.*border: 1px dashed var\(--edge\);/);
  });

  test("8: the status names its phase for the square: working = ink, start error = err, others = ink-2", async () => {
    await mount();
    const phase = () => $("header .status")!.getAttribute("data-phase");
    expect(phase()).toBe("starting");
    await tauri.reject("chat_start", "not_installed");
    expect(phase()).toBe("start_error");
    await click(alerts()[0].querySelector("button"));
    await tauri.resolve("chat_start");
    expect(phase()).toBe("ready");
    await sendText("q");
    expect(phase()).toBe("working");
    expect(rule(".status::before")).toMatch(/width: var\(--status-mark\);.*height: var\(--status-mark\);.*background: var\(--ink-2\);/);
    expect(rule('.status[data-phase="working"]::before')).toMatch(/background: var\(--ink\);/);
    expect(rule('.status[data-phase="start_error"]::before')).toMatch(/background: var\(--err\);/);
    expect(rule(".status")).toMatch(/color: var\(--ink\);/);
    expect(rule("header h1")).toMatch(/color: var\(--ink-2\);/);
    expect(read("../styles/tokens.css")).toMatch(/--status-mark: 8px;/);
  });

  test("9: starting counts seconds like waiting, and starts from 0 again on each start", async () => {
    await mount();
    const line = () => $(".blank > p")!.textContent;
    expect(line()).toBe(T.starting(0));
    await act(async () => vi.advanceTimersByTime(3000));
    expect(line()).toBe(T.starting(3000));
    await tauri.reject("chat_start", "not_installed");
    await act(async () => vi.advanceTimersByTime(5000));
    await click(alerts()[0].querySelector("button"));
    expect(line()).toBe(T.starting(0));
    await act(async () => vi.advanceTimersByTime(65_000));
    expect(line()).toBe(T.starting(65000));
  });

  test("9: starting again in a chat (after an internal error) counts seconds under the transcript", async () => {
    await ready();
    await sendText("q");
    await tauri.reject("chat_send", "internal");
    expect($(".starting")).toBeNull();
    await click(alerts()[0].querySelector("button"));
    expect($(".starting")!.textContent).toBe(T.restarting(0)); // no title in the chat, so the line says it (S5 note)
    await act(async () => vi.advanceTimersByTime(3000));
    expect($(".starting")!.textContent).toBe(T.restarting(3000));
    expect($(".col")!.lastElementChild).toBe($(".starting")); // under the last turn
    await tauri.resolve("chat_start");
    expect($(".starting")).toBeNull();
  });

  test("10: the question of the turn being read sticks under the header once it scrolled out of view", async () => {
    await ready();
    await sendText("first question\nwith a second line");
    await tauri.resolve("chat_send", "a1");
    await sendText("second question");
    await tauri.resolve("chat_send", "a2");
    const [q1, q2] = [...host.querySelectorAll(".you")];
    const [a1, a2] = [...host.querySelectorAll(".reply")];
    /** A turn on screen: its question (30 px) at `top`, then its answer */
    const place = (q: Element, a: Element, top: number, answer: number) => (rect(q, top, 30), rect(a, top + 30, answer));
    const ask = () => $(".ask");
    rect($("main")!, 50, 400); // the bar is 34 px: it covers 50..84
    place(q1, a1, 60, 200); // both questions in view
    place(q2, a2, 320, 200);
    await scroll();
    expect(ask()).toBeNull();
    place(q1, a1, -200, 400); // the first one scrolled away, its answer is at the top
    place(q2, a2, 260, 200);
    await scroll();
    expect(ask()!.textContent).toBe("first question\nwith a second line");
    expect(ask()!.getAttribute("aria-hidden")).toBe("true"); // the question is in the transcript already
    place(q1, a1, -400, 470); // the first answer's ⋯ reaches the bar: nothing sticks
    place(q2, a2, 130, 200);
    rect(a1.querySelector("button.reply-more")!, 68, 28);
    await scroll();
    expect(ask()).toBeNull();
    place(q1, a1, -450, 470); // the second question is under the bar: nothing sticks, so it is never covered
    place(q2, a2, 70, 200);
    rect(a1.querySelector("button.reply-more")!, 18, 28); // ⋯ is above the view now
    await scroll();
    expect(ask()).toBeNull();
    place(q1, a1, -600, 470); // reading the second answer
    place(q2, a2, -100, 400);
    await scroll();
    expect(ask()!.textContent).toBe("second question");
    place(q1, a1, 60, 200); // back at the top
    place(q2, a2, 320, 200);
    await scroll();
    expect(ask()).toBeNull();
  });

  test("10: the stuck question never covers a button of its answer, such as a turn error's action (Tester, 12487ff)", async () => {
    await ready();
    await sendText("question");
    await tauri.piece("m1", "a long partial answer");
    await tauri.reject("chat_send", "timeout");
    rect($("main")!, 50, 400); // the bar covers 50..84
    rect($(".you")!, -400, 30);
    rect($(".reply")!, -370, 500); // the answer ends at 130, below the bar
    const action = $(".act")!;
    rect(action, 70, 44); // the action is half under the bar
    await scroll();
    expect($(".ask")).toBeNull();
    rect(action, 84, 44); // just below the bar
    await scroll();
    expect($(".ask")!.textContent).toBe("question");
    rect(action, 20, 44); // only partly scrolled away: still covered
    await scroll();
    expect($(".ask")).toBeNull();
    rect(action, -10, 44); // gone above the view: nothing to cover
    await scroll();
    expect($(".ask")!.textContent).toBe("question");
  });

  test("10: the stuck question never covers a steer you sent while Codex answered, partly or fully (Tester, PR #42)", async () => {
    await ready();
    await sendText("question");
    await tauri.piece("m1", "part one");
    await sendText("shorter please");
    await tauri.resolve("chat_steer", { turn: 1, after: 1 });
    await tauri.piece("m2", "part two");
    rect($("main")!, 50, 400); // the bar covers 50..84
    rect($(".you")!, -400, 30);
    rect($(".reply")!, -370, 600); // the answer ends at 230, below the bar
    const steer = $(".steer")!;
    expect(steer.closest(".codex")).not.toBeNull(); // the steer sits in the answer, like a button would
    const at = async (top: number, height: number) => (rect(steer, top, height), scroll());
    await at(300, 50); // below the bar
    expect($(".ask")!.textContent).toBe("question");
    await at(70, 50); // partly under the bar (70..120)
    expect($(".ask")).toBeNull();
    await at(55, 24); // fully under the bar (55..79)
    expect($(".ask")).toBeNull();
    await at(30, 50); // its bottom is still under the bar (30..80)
    expect($(".ask")).toBeNull();
    await at(84, 50); // just below the bar
    expect($(".ask")!.textContent).toBe("question");
    await at(-60, 50); // scrolled away above the view: nothing to cover
    expect($(".ask")!.textContent).toBe("question");
  });

  test("10: the stuck question never covers the start error's action in a chat", async () => {
    await ready();
    await sendText("question");
    await tauri.reject("chat_send", "internal");
    await click($(".act"));
    await tauri.reject("chat_start", "not_installed");
    rect($("main")!, 50, 400);
    rect($(".you")!, -400, 30);
    rect($(".reply")!, -370, 500);
    const action = alerts().at(-1)!.querySelector("button")!;
    expect(action.closest(".reply")).toBeNull(); // the start error sits after the turns, not in an answer
    rect(action, 60, 44);
    await scroll();
    expect($(".ask")).toBeNull();
    rect(action, 300, 44);
    await scroll();
    expect($(".ask")!.textContent).toBe("question");
  });

  test("10: the stuck question also follows a resize and new text, and is one short line over the text", async () => {
    await ready();
    await sendText("a question");
    rect($("main")!, 50, 400);
    rect($(".you")!, -500, 30);
    rect($(".reply")!, -470, 900);
    await tauri.piece("m1", "long answer"); // pinned to the bottom: the question went out of view
    expect($(".ask")!.textContent).toBe("a question");
    rect($(".you")!, 60, 30);
    await act(async () => window.dispatchEvent(new Event("resize")));
    expect($(".ask")).toBeNull();
    expect(rule(".ask")).toMatch(/position: absolute;.*top: 100%;/); // over the text: it never pushes the text down
    expect(rule(".ask p")).toMatch(/white-space: nowrap;.*overflow: hidden;.*text-overflow: ellipsis;/);
    expect(rule("header")).toMatch(/position: relative;/);
  });

  describe("11: reply actions (owner, S9: one ⋯ with a menu instead of the Copy text button; more items later)", () => {
    let writeText: ReturnType<typeof vi.fn>;
    beforeEach(() => {
      writeText = vi.fn(() => Promise.resolve());
      Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
    });
    const groups = () => [...host.querySelectorAll<HTMLElement>(".reply > .acts")];
    const mores = () => [...host.querySelectorAll<HTMLButtonElement>(".acts button.reply-more")];
    const menu = () => $(".acts .menu");
    const items = () => [...host.querySelectorAll<HTMLButtonElement>(".menu button.mi[role=menuitem]")];
    /** A mouse click as WebKit does it: mousedown first, which moves focus to the page unless the button prevents it */
    async function mouseClick(el: HTMLElement) {
      const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
      await act(async () => {
        el.dispatchEvent(down);
        if (!down.defaultPrevented) (document.activeElement as HTMLElement | null)?.blur();
      });
      await click(el);
      return down;
    }
    async function answered(...answers: string[]) {
      await ready();
      for (const a of answers) {
        await sendText("q");
        await tauri.resolve("chat_send", a);
      }
    }

    test("not while waiting or streaming; under each finished answer one button only: ⋯ (More, a menu)", async () => {
      await ready();
      await sendText("q");
      expect(groups()).toHaveLength(0);
      await tauri.piece("m1", "Hello");
      expect(groups()).toHaveLength(0);
      await tauri.resolve("chat_send", "Hello\n\nworld");
      await sendText("q2");
      await tauri.resolve("chat_send", "second");
      expect(groups().map((g) => [g.getAttribute("role"), g.getAttribute("aria-label")])).toEqual([["group", T.reply.group], ["group", T.reply.group]]);
      for (const g of groups()) {
        const buttons = [...g.querySelectorAll("button")];
        expect(buttons.map((b) => [b.className, b.getAttribute("aria-label"), b.title, b.textContent])).toEqual([["ib reply-more", T.reply.more, T.reply.more, ""]]); // no copy icon (owner)
        expect([buttons[0].getAttribute("aria-haspopup"), buttons[0].getAttribute("aria-expanded")]).toEqual(["menu", "false"]);
        expect(buttons[0].querySelector("svg")!.getAttribute("aria-hidden")).toBe("true");
      }
      expect($(".reply-copy")).toBeNull();
      expect(tauri.calls.filter(([c]) => !["chat_start", "chat_send", "chat_capabilities"].includes(c))).toEqual([]); // no Tauri command
    });

    test("after a copy from the menu ⋯ shows ✓ and a Copied tip for 1.5 s, said by the status line; a refused copy says so", async () => {
      vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "setTimeout", "clearTimeout", "Date"] });
      await answered("**Hello**\n\n- one\n- two", "second");
      const copyText = async (i: number) => (await click(mores()[i]), await click(items()[0]));
      await copyText(0);
      expect(writeText).toHaveBeenCalledWith("Hello\n\n• one\n• two"); // as shown: no Markdown marks
      expect(mores()[0].dataset.result).toBe("done");
      expect(mores()[0].className).toBe("ib reply-more done");
      expect(mores()[0].querySelector(".tip")!.textContent).toBe(T.copy.done);
      expect(mores()[0].querySelector(".tip")!.getAttribute("aria-hidden")).toBe("true");
      expect(mores()[0].getAttribute("aria-label")).toBe(T.reply.more); // the name stays; the status line says what happened
      expect(mores()[1].dataset.result).toBeUndefined();
      expect(groups()[0].querySelector("[role=status]")!.textContent).toBe(T.copy.done);
      await act(async () => vi.advanceTimersByTime(COPY_MS - 300));
      await copyText(0); // copied again before the tip went: it stays 1.5 s after the last copy
      await act(async () => vi.advanceTimersByTime(COPY_MS - 1));
      expect(mores()[0].dataset.result).toBe("done");
      await act(async () => vi.advanceTimersByTime(1));
      expect(mores()[0].dataset.result).toBeUndefined();
      expect(mores()[0].querySelector(".tip")).toBeNull();
      expect(groups()[0].querySelector("[role=status]")!.textContent).toBe("");
      writeText.mockImplementationOnce(() => Promise.reject(new Error("denied")));
      await copyText(0);
      expect(mores()[0].dataset.result).toBe("failed");
      expect(mores()[0].querySelector(".tip")!.textContent).toBe(T.copy.failed);
      expect(groups()[0].querySelector("[role=status]")!.textContent).toBe(T.copy.failed);
    });

    test("⋯ opens the menu: Copy text (as shown) and Copy as Markdown (as Codex wrote it); a pick closes it, ✓ on ⋯, focus on ⋯", async () => {
      await answered("**Hello** `x`");
      await click(mores()[0]);
      expect(menu()!.getAttribute("role")).toBe("menu");
      expect(menu()!.getAttribute("aria-label")).toBe(T.reply.menu);
      expect(mores()[0].getAttribute("aria-expanded")).toBe("true");
      expect(items().map((b) => [b.textContent, b.tabIndex])).toEqual([[T.reply.copyText, -1], [T.reply.copyMarkdown, -1]]);
      expect(document.activeElement).toBe(items()[0]);
      await click(items()[1]);
      expect(writeText).toHaveBeenLastCalledWith("**Hello** `x`");
      expect(menu()).toBeNull();
      expect(mores()[0].getAttribute("aria-expanded")).toBe("false");
      expect(document.activeElement).toBe(mores()[0]);
      expect(mores()[0].dataset.result).toBe("done");
      await click(mores()[0]);
      await click(items()[0]);
      expect(writeText).toHaveBeenLastCalledWith("Hello x");
      await click(mores()[0]);
      await click(mores()[0]); // ⋯ again closes it
      expect(menu()).toBeNull();
      expect(document.activeElement).toBe(mores()[0]);
    });

    test("the menu by keyboard: ↓ ↑ Home End move and wrap, Tab stays inside, Esc closes it to ⋯ and never stops a running turn", async () => {
      await answered("first");
      await key(mores()[0], { key: "ArrowUp" }); // ↑ on ⋯ opens it on the last item, ↓ on the first
      expect(document.activeElement).toBe(items()[1]);
      const steps: [KeyboardEventInit, number][] = [
        [{ key: "ArrowDown" }, 0], [{ key: "ArrowDown" }, 1], [{ key: "ArrowDown" }, 0], [{ key: "ArrowUp" }, 1],
        [{ key: "Home" }, 0], [{ key: "End" }, 1], [{ key: "Tab" }, 0], [{ key: "Tab", shiftKey: true }, 1],
      ];
      for (const [init, at] of steps) {
        const e = await key(document.activeElement!, init);
        expect(e.defaultPrevented, JSON.stringify(init)).toBe(true);
        expect(document.activeElement, JSON.stringify(init)).toBe(items()[at]);
      }
      await sendText("next"); // a turn runs while the earlier answer's menu is open
      await key(mores()[0], { key: "ArrowDown" });
      expect(document.activeElement).toBe(items()[0]);
      await key(items()[0], { key: "Escape" });
      expect(menu()).toBeNull();
      expect(document.activeElement).toBe(mores()[0]);
      expect(tauri.count("chat_stop")).toBe(0);
      await key(document.body, { key: "Escape" }); // Esc outside the menu stops the turn, as before
      expect(tauri.count("chat_stop")).toBe(1);
    });

    test("a click outside closes the menu and focus goes back to ⋯; a click inside it does not", async () => {
      await answered("first");
      await click(mores()[0]);
      await act(async () => items()[0].dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true })));
      expect(menu()).not.toBeNull();
      // as WebKit does it: the press on empty space moves focus to the page after mousedown; focus comes back to ⋯ after
      await act(async () => {
        $("main")!.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
        (document.activeElement as HTMLElement | null)?.blur();
      });
      expect(menu()).toBeNull();
      expect(mores()[0].getAttribute("aria-expanded")).toBe("false");
      await act(async () => new Promise((done) => setTimeout(done, 0)));
      expect(document.activeElement).toBe(mores()[0]);
      // a press that puts focus in a text box (the chat's box) leaves it there
      await click(mores()[0]);
      await act(async () => {
        box().dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }));
        box().focus();
      });
      await act(async () => new Promise((done) => setTimeout(done, 0)));
      expect(menu()).toBeNull();
      expect(document.activeElement).toBe(box());
    });

    test("a mouse press never takes focus (mousedown → blur → click): ⋯ and the menu items still work", async () => {
      await answered("**a**");
      box().focus();
      expect((await mouseClick(mores()[0])).defaultPrevented).toBe(true);
      expect(document.activeElement).toBe(items()[0]); // the open menu takes focus, as a menu does
      expect((await mouseClick(items()[1])).defaultPrevented).toBe(true);
      expect(writeText).toHaveBeenLastCalledWith("**a**");
      expect(menu()).toBeNull();
      expect(document.activeElement).toBe(mores()[0]);
      expect((await mouseClick(mores()[0])).defaultPrevented).toBe(true);
      expect((await mouseClick(items()[0])).defaultPrevented).toBe(true);
      expect(writeText).toHaveBeenLastCalledWith("a");
    });

    test("each reply is .reply: .codex then .acts; .latest on the last one keeps them shown, the others on hover or focus (app.css)", async () => {
      await answered("one", "two");
      const replies = () => [...host.querySelectorAll<HTMLElement>(".reply")];
      expect(replies().map((r) => [r.className, [...r.children].map((c) => c.className)])).toEqual([
        ["reply", ["codex", "acts"]],
        ["reply latest", ["codex", "acts"]],
      ]);
      await sendText("three");
      expect(replies().map((r) => r.className)).toEqual(["reply", "reply", "reply latest"]); // the latest turn runs: no icons yet
      expect(groups()).toHaveLength(2);
      await click(mores()[0]);
      expect(groups()[0].className).toBe("acts open");
      expect(rule(".acts")).toMatch(/opacity: 0;/); // hidden ones keep their room, and Tab reaches them
      expect(rule(".reply:hover .acts, .reply:focus-within .acts, .reply.latest .acts, .acts.open")).toMatch(/opacity: 1;/);
      expect(rule(".ib")).toMatch(/width: var\(--control-small\);.*height: var\(--control-small\);/);
      expect(read("../styles/tokens.css")).toMatch(/--control-small: 28px;/);
    });

    test("the menu opens upward (.menu.up) when there is no room for it below ⋯ in the chat", async () => {
      await answered("one");
      const box = (top: number, height: number) => ({ top, bottom: top + height, height, left: 0, right: 0, width: 0, x: 0, y: top, toJSON: () => ({}) }) as DOMRect;
      const rects = vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function (this: Element) {
        if (this.tagName === "MAIN") return box(50, 400);
        if (this.classList.contains("reply-more")) return box(roomBelow ? 100 : 380, 28);
        if (this.classList.contains("menu")) return box(0, 80);
        return box(0, 0);
      });
      let roomBelow = true;
      await click(mores()[0]);
      expect(menu()!.className).toBe("menu");
      await click(mores()[0]);
      roomBelow = false; // 408 + 80 > 450
      await click(mores()[0]);
      expect(menu()!.className).toBe("menu up");
      rects.mockRestore();
    });

    test("a stopped answer with text has them; a stop with no text, an error or busy has none", async () => {
      await ready();
      await sendText("a");
      await tauri.piece("m1", "part");
      await key(document.body, { key: "Escape" });
      await tauri.reject("chat_send", "stopped");
      expect(groups()).toHaveLength(1);
      await sendText("b");
      await key(document.body, { key: "Escape" });
      await tauri.reject("chat_send", "stopped");
      await sendText("c");
      await tauri.piece("m1", "partial");
      await tauri.reject("chat_send", "turn_failed");
      expect(groups()).toHaveLength(1);
    });
  });

  test("12: your message block is a soft block through tokens (theme-gray: the box gray)", () => {
    expect(rule(".you")).toMatch(/background: var\(--you-bg\);.*color: var\(--you-ink\);/);
    const tokens = read("../styles/tokens.css");
    for (const t of ["--you-soft: #2c2c2e;", "--you-bg: var(--you-soft);", "--you-ink: var(--ink);"]) expect(tokens).toContain(t);
  });
});

describe("S7 queue and steer while Codex answers (option B, docs/design/S7-queue-steer/spec.md)", () => {
  const strip = () => $(".queued");
  const stripText = () => $(".q-edit")!.textContent;
  const steers = () => [...host.querySelectorAll(".steer")].map((e) => e.textContent);
  async function working(answer = "Part one.") {
    await ready();
    await sendText("q");
    if (answer) await tauri.piece("m1", answer);
  }

  test("box has text while Codex answers: soft Stop + steer icon button, the hint shown, the new placeholder", async () => {
    await working();
    expect(box().placeholder).toBe(T.placeholder.working);
    expect([...$(".box")!.children].map((e) => e.className).slice(-2)).toEqual(["", "btn stop"]);
    expect($(".hint")!.className).toBe("hint sr");
    await type("shorter please");
    expect([...$(".box")!.children].map((e) => e.className).slice(-2)).toEqual(["btn stop soft", "btn steer-btn"]);
    const b = $<HTMLButtonElement>(".steer-btn")!;
    expect(b.getAttribute("aria-label")).toBe(T.steer);
    expect(b.title).toBe(T.steerTitle);
    expect(b.querySelector("svg path")!.getAttribute("d")).toBe("M5 3v6.5a2.5 2.5 0 0 0 2.5 2.5H14M10.5 8.5L14 12l-3.5 3.5");
    expect($(".hint")!.className).toBe("hint"); // shown, not screen-reader only
    expect($(".hint")!.textContent).toBe(T.hint.steer.join(""));
    expect($(".hint .key")!.textContent).toBe("Tab");
    await type("   ");
    expect($(".btn.stop:not(.soft)")).not.toBeNull(); // only spaces is an empty box: the plain Stop, no steer
  });

  test("S24: Codex follows what Rust says: `queue` means Tab queues and Enter adds nothing", async () => {
    await ready();
    await tauri.resolve("chat_capabilities", { codex: "queue", claude: "queue" });
    await sendText("q");
    await tauri.piece("m1", "Part one.");
    await type("go on");
    await key(box(), { key: "Enter" });
    expect(tauri.count("chat_steer")).toBe(0);
    expect($(".steer-btn")).toBeNull();
    expect((await key(box(), { key: "Tab" })).defaultPrevented).toBe(true);
    expect($(".q-act")).toBeNull();
  });

  test("Enter steers: chat_steer, box cleared, the block sits where the answer was; the answer goes on below it", async () => {
    await working();
    await sendText("shorter please");
    expect(tauri.calls.at(-1)).toEqual(["chat_steer", { text: "shorter please", turn: 1 }]);
    expect(tauri.count("chat_send")).toBe(1);
    expect(box().value).toBe("");
    expect(steers()).toEqual([`${T.steerLabel}${T.youSteered}shorter please`]);
    expect($(".steer")!.hasAttribute("data-pending")).toBe(true);
    await tauri.piece("m1", " still part one"); // the old message goes on above the block
    await tauri.resolve("chat_steer", { turn: 1 });
    expect($(".steer")!.hasAttribute("data-pending")).toBe(false);
    await tauri.piece("m2", "Short.");
    const order = [...$(".codex")!.children].map((e) => e.className || e.tagName);
    expect(order.indexOf("steer")).toBeGreaterThan(0);
    expect($(".codex")!.textContent).toMatch(new RegExp(`Part one\\. still part one.*${T.steerLabel}.*Short\\.`));
    expect(host.querySelectorAll(".mark")).toHaveLength(1);
    expect($(".steer + .md .mark, .steer ~ * .mark")).not.toBeNull(); // the mark is with the answer after the steer
    await tauri.resolve("chat_send", ["Part one. still part one", "Short."]);
    // done keeps the answer from before the steer (the S4 rule would have kept only "Short.")
    expect($(".codex")!.textContent).toMatch(new RegExp(`Part one\\. still part one.*${T.steerLabel}.*Short\\.`));
    expect(steers()).toHaveLength(1);
    expect(tauri.count("chat_send")).toBe(1);
  });

  test("a steer refused for the chat's folder says it is the folder; the message is back in the box", async () => {
    await working();
    await sendText("shorter please");
    await tauri.reject("chat_steer", "folder_refused");
    expect(steers()).toHaveLength(0);
    expect(box().value).toBe("shorter please");
    expect($(".hint")!.textContent).toBe("Not added: this chat’s folder can’t be used. Your message is back in the box.");
  });

  test("copy under the answer copies Codex's text only, not your steer", async () => {
    const writes: string[] = [];
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async (t: string) => void writes.push(t) } });
    await working();
    await sendText("shorter please");
    await tauri.resolve("chat_steer", { turn: 1 });
    await tauri.piece("m2", "Short.");
    await tauri.resolve("chat_send", ["Part one.", "Short."]);
    await click($("button.reply-more"));
    await click($(".menu .mi")); // Copy text
    expect(writes).toEqual(["Part one.\n\nShort."]);
  });

  test("Copy text reads each answer block as the screen draws it: an unclosed fence before a steer never swallows the next block (Tester, #61)", async () => {
    const writes: string[] = [];
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async (t: string) => void writes.push(t) } });
    await working("~~~js\nconst a = 1");
    await sendText("shorter please");
    await tauri.resolve("chat_steer", { turn: 1 });
    await tauri.piece("m2", "# Heading");
    await tauri.resolve("chat_send", ["~~~js\nconst a = 1", "# Heading"]);
    expect($(".codex h3")!.textContent).toBe("Heading"); // drawn as a heading
    await click($("button.reply-more"));
    await click($(".menu .mi")); // Copy text
    expect(writes).toEqual(["const a = 1\n\nHeading"]);
    await click($("button.reply-more"));
    await click([...host.querySelectorAll(".menu .mi")][1]); // Copy as Markdown: as written, the steer left out
    expect(writes[1]).toBe("~~~js\nconst a = 1\n\n# Heading");
  });

  test("a steer before any text: the block shows, then the answer under it with the mark", async () => {
    await working("");
    await sendText("in Thai");
    expect($(".wait")).not.toBeNull(); // still waiting for the first piece
    expect(steers()).toHaveLength(1);
    await tauri.resolve("chat_steer", { turn: 1 });
    await tauri.piece("m2", "ตอบ");
    expect($(".wait")).toBeNull();
    expect($(".codex")!.textContent).toMatch(new RegExp(`${T.steerLabel}.*ตอบ`));
  });

  test("Enter does not steer: while composing Thai, only spaces, over 64 KB, or after Stop was pressed", async () => {
    await working();
    await type("ไทย");
    await key(box(), { key: "Enter", isComposing: true });
    await key(box(), { key: "Enter", keyCode: 229 });
    await type("   ");
    await key(box(), { key: "Enter" });
    await type("x".repeat(64 * 1024 + 1));
    await key(box(), { key: "Enter" });
    expect($<HTMLButtonElement>(".steer-btn")!.disabled).toBe(true);
    await type("after stop");
    await click($("button.stop"));
    await key(box(), { key: "Enter" });
    expect(tauri.count("chat_steer")).toBe(0);
    expect(box().value).toBe("after stop");
  });

  test("the steer button steers like Enter", async () => {
    await working();
    await type("go on");
    await click($(".steer-btn"));
    expect(tauri.calls.at(-1)).toEqual(["chat_steer", { text: "go on", turn: 1 }]);
    expect(box().value).toBe("");
  });

  test("Tab queues only while Codex answers and the box has text; again joins the same message on a new line", async () => {
    await working();
    await type("next question");
    const tab = await key(box(), { key: "Tab" });
    expect(tab.defaultPrevented).toBe(true);
    expect(box().value).toBe("");
    expect(strip()!.getAttribute("role")).toBe("group");
    expect(strip()!.getAttribute("aria-label")).toBe(T.queue.group);
    expect(stripText()).toBe(`${T.queue.label}next question`);
    expect($(".q-edit")!.getAttribute("aria-label")).toBe(T.queue.edit("next question"));
    expect($(".q-edit")!.title).toBe(T.queue.editTitle);
    expect(status()).toBe(`Codex · ${T.status.working} · ${T.queuedSaid}`);
    expect($("header .status .sr")!.textContent).toBe(` · ${T.queuedSaid}`);
    // empty box: Tab moves focus as usual (no trap)
    expect((await key(box(), { key: "Tab" })).defaultPrevented).toBe(false);
    await type("and this");
    expect((await key(box(), { key: "Tab", shiftKey: true })).defaultPrevented).toBe(false); // Shift+Tab never queues
    expect((await key(box(), { key: "Tab", isComposing: true })).defaultPrevented).toBe(false);
    expect((await key(box(), { key: "Tab", keyCode: 229 })).defaultPrevented).toBe(false);
    expect(box().value).toBe("and this");
    await key(box(), { key: "Tab" });
    expect(stripText()).toBe(`${T.queue.label}next question\nand this`);
    expect(host.querySelectorAll(".queued")).toHaveLength(1);
    expect(tauri.count("chat_send")).toBe(1);
  });

  test("Tab when Codex is not answering moves focus (nothing queues)", async () => {
    await ready();
    await type("hello");
    expect((await key(box(), { key: "Tab" })).defaultPrevented).toBe(false);
    expect(strip()).toBeNull();
    expect(box().value).toBe("hello");
  });

  test("the strip's buttons: bare steer icon and ✕ with their labels; ✕ is last", async () => {
    await working();
    await type("next");
    await key(box(), { key: "Tab" });
    const buttons = [...strip()!.querySelectorAll("button")];
    expect(buttons.map((b) => b.className)).toEqual(["q-edit", "q-act", "q-x"]);
    expect(buttons[1].getAttribute("aria-label")).toBe(T.steer);
    expect(buttons[1].title).toBe(T.steer);
    expect(buttons[2].getAttribute("aria-label")).toBe(T.queue.drop);
    expect(buttons.every((b) => b.type === "button")).toBe(true);
  });

  test("done: the queued message is sent by itself as the next turn and the strip goes away", async () => {
    await working();
    await type("next question");
    await key(box(), { key: "Tab" });
    await tauri.resolve("chat_send", "Part one.");
    expect(tauri.calls.filter(([c]) => c === "chat_send").map(([, a]) => a)).toEqual([{ text: "q" }, { text: "next question" }]);
    expect(strip()).toBeNull();
    expect([...host.querySelectorAll(".you[data-turn]")].map((e) => e.textContent)).toEqual([`${T.you}q`, `${T.you}next question`]);
    expect(status()).toBe(`Codex · ${T.status.working}`);
    await tauri.resolve("chat_send", "Answer two.");
    expect(tauri.count("chat_send")).toBe(2); // sent once
  });

  for (const [how, end] of [
    ["Stop", async () => (await click($("button.stop")), await tauri.reject("chat_send", "stopped"))],
    ["timeout", async () => tauri.reject("chat_send", "timeout")],
    ["a failed turn", async () => tauri.reject("chat_send", "turn_failed")],
    ["Codex closed", async () => tauri.reject("chat_send", "process_died")],
  ] as const) {
    test(`${how}: the queued message is not sent; it goes back in the box before what you typed`, async () => {
      await working();
      await type("queued text");
      await key(box(), { key: "Tab" });
      await type("typed after");
      await end();
      expect(tauri.count("chat_send")).toBe(1);
      expect(strip()).toBeNull();
      // S8 decision 4: after Codex closed, the sent message comes back too, first (it is the oldest)
      expect(box().value).toBe(how === "Codex closed" ? "q\n\nqueued text\n\ntyped after" : "queued text\n\ntyped after");
      expect($(".hint")!.className).toBe("hint");
      expect($(".hint")!.textContent).toBe(T.notice.queue_back);
      await sendText("again");
      expect($(".hint")!.className).toBe("hint sr"); // the notice goes with the next send
    });
  }

  test("click the queued text to edit: it moves into the box first, a blank line before what the box held", async () => {
    await working();
    await type("queued text");
    await key(box(), { key: "Tab" });
    await type("draft");
    await click($(".q-edit"));
    expect(strip()).toBeNull();
    expect(box().value).toBe("queued text\n\ndraft");
    expect(document.activeElement).toBe(box());
  });

  test("✕ removes the queued message; nothing is sent after done", async () => {
    await working();
    await type("queued text");
    await key(box(), { key: "Tab" });
    await click($(".q-x"));
    expect(strip()).toBeNull();
    expect(document.activeElement).toBe(box());
    await tauri.resolve("chat_send", "Part one.");
    expect(tauri.count("chat_send")).toBe(1);
  });

  test("the strip's steer icon steers the queued text instead", async () => {
    await working();
    await type("queued text");
    await key(box(), { key: "Tab" });
    await click($(".q-act"));
    expect(tauri.calls.at(-1)).toEqual(["chat_steer", { text: "queued text", turn: 1 }]);
    expect(strip()).toBeNull();
    expect(steers()).toHaveLength(1);
  });

  test("a steer that misses the turn (not_running) goes first in the queue and is sent after done", async () => {
    await working();
    await type("queued");
    await key(box(), { key: "Tab" });
    await sendText("too late");
    await tauri.reject("chat_steer", "not_running");
    expect(steers()).toHaveLength(0);
    expect(stripText()).toBe(`${T.queue.label}too late\nqueued`);
    expect($(".hint")!.className).toBe("hint sr"); // nothing went wrong from the owner's side
    await tauri.resolve("chat_send", "Part one.");
    expect(tauri.calls.filter(([c]) => c === "chat_send").at(-1)).toEqual(["chat_send", { text: "too late\nqueued" }]);
  });

  test("the turn is done before its steer settles: the queue waits for the steer, then sends it first, once", async () => {
    await working();
    await type("queued");
    await key(box(), { key: "Tab" });
    await sendText("too late");
    await tauri.resolve("chat_send", "Part one.");
    expect(tauri.count("chat_send")).toBe(1); // waits: the steer may still need to go first
    expect(strip()).not.toBeNull();
    await tauri.reject("chat_steer", "not_running");
    expect(tauri.calls.filter(([c]) => c === "chat_send").map(([, a]) => a)).toEqual([{ text: "q" }, { text: "too late\nqueued" }]);
    expect(strip()).toBeNull();
  });

  test("the turn is done before its accepted steer resolves: the steer stays, the queue goes after it", async () => {
    await working();
    await type("queued");
    await key(box(), { key: "Tab" });
    await sendText("shorter");
    await tauri.resolve("chat_send", ["Part one.", "Short."]);
    expect(tauri.count("chat_send")).toBe(1);
    await tauri.resolve("chat_steer", { turn: 1 });
    expect(steers()).toHaveLength(1);
    expect(tauri.calls.filter(([c]) => c === "chat_send").at(-1)).toEqual(["chat_send", { text: "queued" }]);
  });

  test("a steer that misses the turn alone, then done: sent by itself as the next turn", async () => {
    await working();
    await sendText("too late");
    await tauri.reject("chat_steer", "not_running");
    await tauri.resolve("chat_send", "Part one.");
    expect(tauri.calls.filter(([c]) => c === "chat_send").at(-1)).toEqual(["chat_send", { text: "too late" }]);
  });

  test("Stop and a steer cross: Stop wins; the steer goes back in the box before the queued text", async () => {
    await working();
    await type("queued");
    await key(box(), { key: "Tab" });
    await sendText("steer text");
    await click($("button.stop"));
    await tauri.reject("chat_send", "stopped");
    expect(box().value).toBe(""); // waits for the steer still in flight, so the order is fixed
    await tauri.reject("chat_steer", "stopping");
    expect(box().value).toBe("steer text\n\nqueued");
    expect(steers()).toHaveLength(0);
    expect(tauri.count("chat_send")).toBe(1);
    expect($(".hint")!.textContent).toBe(T.notice.queue_back);
  });

  test("a steer that misses a turn that then fails goes back in the box, not to the queue", async () => {
    await working();
    await sendText("too late");
    await tauri.reject("chat_send", "timeout");
    await tauri.reject("chat_steer", "not_running");
    expect(box().value).toBe("too late");
    expect(strip()).toBeNull();
  });

  for (const kind of ["rpc", "timeout", "process_died", "protocol"]) {
    test(`Codex refuses a steer (${kind}): back in the box with the steer notice; the turn goes on`, async () => {
      await working();
      await type("draft");
      await key(box(), { key: "Tab" });
      await sendText("steer text");
      await type("typed");
      await tauri.reject("chat_steer", kind);
      expect(box().value).toBe("steer text\n\ntyped");
      expect($(".hint")!.className).toBe("hint");
      expect($(".hint")!.textContent).toBe(T.notice.steer_back);
      expect(stripText()).toBe(`${T.queue.label}draft`); // the queue is untouched
      expect(status()).toBe(`Codex · ${T.status.working}`);
      expect(alerts()).toHaveLength(0);
    });
  }

  test("two steers in a row: two blocks in order, one answer part after them", async () => {
    await working();
    await sendText("one");
    await sendText("two");
    expect(tauri.calls.filter(([c]) => c === "chat_steer").map(([, a]) => a)).toEqual([{ text: "one", turn: 1 }, { text: "two", turn: 1 }]);
    await tauri.resolve("chat_steer", { turn: 1 });
    await tauri.resolve("chat_steer", { turn: 1 });
    await tauri.piece("m2", "Both.");
    await tauri.resolve("chat_send", ["Part one.", "Both."]);
    expect(steers()).toEqual([`${T.steerLabel}${T.youSteered}one`, `${T.steerLabel}${T.youSteered}two`]);
    expect($(".codex")!.textContent).toMatch(/Part one\..*one.*two.*Both\./);
  });

  test("busy for a queued send: the strip keeps waiting, the box keeps what you typed", async () => {
    await working();
    await type("queued");
    await key(box(), { key: "Tab" });
    await tauri.resolve("chat_send", "Part one.");
    await type("typed");
    await tauri.reject("chat_send", "busy");
    expect(stripText()).toBe(`${T.queue.label}queued`);
    expect(box().value).toBe("typed");
    expect($<HTMLButtonElement>(".q-act")!.disabled).toBe(true); // nothing runs to steer into
  });

  test("a queue that would pass 64 KB is not joined: Tab moves focus and the text stays", async () => {
    await working();
    await type("x".repeat(40 * 1024));
    await key(box(), { key: "Tab" });
    await type("y".repeat(30 * 1024));
    expect((await key(box(), { key: "Tab" })).defaultPrevented).toBe(false);
    expect(box().value).toHaveLength(30 * 1024);
  });

  // Review round 2 (Security and Tester at 345c2a6)
  test("Stop pressed, then done comes first: the answer shows, the queue goes back in the box, nothing is sent", async () => {
    await working();
    await type("queued");
    await key(box(), { key: "Tab" });
    await key(box(), { key: "Escape" });
    await tauri.resolve("chat_send", "Part one.");
    expect(tauri.count("chat_send")).toBe(1);
    expect(answers()[0]).toContain("Part one.");
    expect(box().value).toBe("queued");
    expect(strip()).toBeNull();
    expect($(".hint")!.textContent).toBe(T.notice.queue_back);
  });

  for (const order of ["done first", "steer result first"] as const) {
    test(`Stop with a steer in flight, ${order}: a missed steer and the queue go back in the box, nothing is sent`, async () => {
      await working();
      await type("queued");
      await key(box(), { key: "Tab" });
      await sendText("steer text");
      await key(box(), { key: "Escape" });
      if (order === "done first") {
        await tauri.resolve("chat_send", "Part one.");
        await tauri.reject("chat_steer", "not_running");
      } else {
        await tauri.reject("chat_steer", "not_running");
        await tauri.resolve("chat_send", "Part one.");
      }
      expect(tauri.count("chat_send")).toBe(1);
      expect(box().value).toBe("steer text\n\nqueued");
      expect(strip()).toBeNull();
    });
  }

  test("busy for a queued send settled in the same act as the turn before: the strip keeps the text (Tester 2)", async () => {
    await working();
    await type("queued");
    await key(box(), { key: "Tab" });
    await type("draft");
    await act(async () => {
      // the turn ends and the queued send gets busy before React renders in between
      tauri.pending.chat_send.shift()!.resolve({ turn: 1, text: "Part one.", parts: ["Part one."] });
      await Promise.resolve();
      await Promise.resolve();
      tauri.pending.chat_send.shift()!.reject({ kind: "busy", message: "x", turn: 2 });
    });
    expect(stripText()).toBe(`${T.queue.label}queued`);
    expect(box().value).toBe("draft");
  });

  for (const order of ["stopping first", "stopped first"] as const) {
    test(`Stop and a steer cross, ${order}: the box gets steer, then queue, then the draft (Tester 3)`, async () => {
      await working();
      await type("queued");
      await key(box(), { key: "Tab" });
      await sendText("steer text");
      await type("draft");
      await click($("button.stop"));
      if (order === "stopping first") {
        await tauri.reject("chat_steer", "stopping");
        expect(box().value).toBe("draft"); // held until the turn ends
        await tauri.reject("chat_send", "stopped");
      } else {
        await tauri.reject("chat_send", "stopped");
        await tauri.reject("chat_steer", "stopping");
      }
      expect(box().value).toBe("steer text\n\nqueued\n\ndraft");
    });
  }

  test("A stopped with a slow steer, then B stopped first: neither queue is lost; A's text comes before B's (Security round 2)", async () => {
    await working();
    await type("queue A");
    await key(box(), { key: "Tab" });
    await sendText("steer A");
    await key(box(), { key: "Escape" });
    await tauri.reject("chat_send", "stopped"); // A ends; its steer has not answered yet
    expect(status()).toBe(`Codex · ${T.status.ready}`);
    expect(box().value).toBe("");
    await sendText("question B");
    await type("queue B");
    await key(box(), { key: "Tab" });
    await key(box(), { key: "Escape" });
    await tauri.reject("chat_send", "stopped"); // B ends before A's steer answers
    expect(box().value).toBe("queue B"); // B goes back at once; A's text will go in front of it
    await tauri.reject("chat_steer", "stopping"); // A's steer finally answers
    expect(box().value).toBe("steer A\n\nqueue A\n\nqueue B");
    expect(strip()).toBeNull();
    expect(tauri.count("chat_send")).toBe(2);
  });

  test("A stopped with a slow steer, then B fails: B's queue waits for A and nothing is overwritten", async () => {
    await working();
    await type("queue A");
    await key(box(), { key: "Tab" });
    await sendText("steer A");
    await key(box(), { key: "Escape" });
    await tauri.reject("chat_send", "stopped");
    await sendText("question B");
    await type("queue B");
    await key(box(), { key: "Tab" });
    await tauri.reject("chat_send", "timeout");
    await tauri.resolve("chat_steer", { turn: 1, after: 1 }); // A's steer was accepted after all: nothing of it comes back
    expect(box().value).toBe("queue A\n\nqueue B");
  });

  /** A: queue + steer, Stop, A ends with its steer still waiting; then B starts with its own queue */
  async function aStoppedThenB(bSteer: boolean) {
    await working();
    await type("queue A");
    await key(box(), { key: "Tab" });
    await sendText("steer A");
    await key(box(), { key: "Escape" });
    await tauri.reject("chat_send", "stopped");
    await sendText("question B");
    await type("queue B");
    await key(box(), { key: "Tab" });
    if (bSteer) await sendText("steer B");
  }

  test("A's steer settles while B still answers, then B stops: A's text, then B's, then the draft (Tester round 3, 1)", async () => {
    await aStoppedThenB(false);
    await type("draft");
    await tauri.reject("chat_steer", "stopping"); // A goes back while B runs
    expect(box().value).toBe("steer A\n\nqueue A\n\ndraft");
    await key(box(), { key: "Escape" });
    await tauri.reject("chat_send", "stopped");
    expect(box().value).toBe("steer A\n\nqueue A\n\nqueue B\n\ndraft");
  });

  for (const first of ["A", "B"] as const) {
    test(`A and B both stopped with steers waiting, ${first}'s steer settles first: A before B, then the draft (Tester round 3, 2)`, async () => {
      await aStoppedThenB(true);
      await key(box(), { key: "Escape" });
      await tauri.reject("chat_send", "stopped");
      await type("draft");
      if (first === "A") {
        await tauri.reject("chat_steer", "stopping", 0);
        await tauri.reject("chat_steer", "stopping", 0);
      } else {
        await tauri.reject("chat_steer", "stopping", 1);
        await tauri.reject("chat_steer", "stopping", 0);
      }
      expect(box().value).toBe("steer A\n\nqueue A\n\nsteer B\n\nqueue B\n\ndraft");
    });
  }

  test("once you send or steer what came back, it no longer counts as put back: your new draft stays last", async () => {
    await aStoppedThenB(false);
    await tauri.reject("chat_steer", "stopping"); // box: "steer A\n\nqueue A"
    await key(box(), { key: "Enter" }); // steers it into B: the box empties
    await type("steer A\n\nqueue A\n\nmore"); // starts with the same words, but it is a draft now
    await key(box(), { key: "Escape" });
    await tauri.reject("chat_send", "stopped");
    await tauri.reject("chat_steer", "stopping"); // B's steer
    expect(box().value).toBe("steer A\n\nqueue A\n\nqueue B\n\nsteer A\n\nqueue A\n\nmore");
  });

  test("text put back for an earlier turn that you edited: a later turn's text simply goes first", async () => {
    await aStoppedThenB(false);
    await tauri.reject("chat_steer", "stopping");
    await type("edited");
    await key(box(), { key: "Escape" });
    await tauri.reject("chat_send", "stopped");
    expect(box().value).toBe("queue B\n\nedited");
  });

  test("B's strip ↳ refused (rpc) while B answers, after A's text came back: A's text stays first (Tester round 4)", async () => {
    await aStoppedThenB(false);
    await type("draft");
    await tauri.reject("chat_steer", "stopping"); // A comes back while B runs
    await click($(".q-act")); // B's queue becomes a steer
    await tauri.reject("chat_steer", "rpc");
    expect(box().value).toBe("steer A\n\nqueue A\n\nqueue B\n\ndraft");
    expect(status()).toBe(`Codex · ${T.status.working}`);
  });

  test("A's queue waits through A's busy end, B's refused steer came back first: A's queue still goes first (seeds 20261324, 20261476)", async () => {
    await working();
    await type("queue A");
    await key(box(), { key: "Tab" });
    await tauri.reject("chat_send", "busy"); // A's message comes back; A's queue keeps waiting
    expect(box().value).toBe("q");
    await sendText("question B");
    await sendText("steer B");
    await tauri.reject("chat_steer", "rpc");
    expect(box().value).toBe("steer B");
    await type("");
    await type("queue B");
    await key(box(), { key: "Tab" });
    expect(stripText()).toBe(`${T.queue.label}queue A\nqueue B`);
    await type("draft");
    await tauri.reject("chat_send", "timeout"); // each queue line goes back under the turn it came from
    expect(box().value).toBe("queue A\n\nqueue B\n\ndraft");
    await sendText("question C");
    await sendText("steer C");
    await type("queue C");
    await key(box(), { key: "Tab" });
    await tauri.reject("chat_send", "stopped");
    await tauri.reject("chat_steer", "not_running"); // C's steer settles after C ended: before C's queue
    expect(box().value).toBe("steer C\n\nqueue C");
  });

  test("a turn ends busy with a steer held after Stop: your message first, then the steer", async () => {
    await working();
    await sendText("steer");
    await tauri.reject("chat_steer", "stopping"); // held until the turn ends
    await tauri.reject("chat_send", "busy");
    expect(box().value).toBe("q\n\nsteer");
  });

  test("clicking a queue with lines from two turns: each line goes back under its own turn", async () => {
    await working();
    await type("queue A");
    await key(box(), { key: "Tab" });
    await tauri.reject("chat_send", "busy"); // A's queue keeps waiting
    await sendText("question B");
    await type("queue B");
    await key(box(), { key: "Tab" });
    await sendText("steer B");
    await tauri.reject("chat_steer", "rpc"); // B's text in the box
    expect(box().value).toBe("steer B");
    await click($(".q-edit"));
    expect(box().value).toBe("queue A\n\nsteer B\n\nqueue B");
  });

  test("the queued send ends busy: its text keeps the turn it was typed in, before a later steer of that send", async () => {
    await working();
    await type("queue A");
    await key(box(), { key: "Tab" });
    await tauri.resolve("chat_send", "Part one."); // the queue is sent as turn 2
    await sendText("steer 2");
    await tauri.reject("chat_send", "busy"); // back into the queue
    expect(stripText()).toBe(`${T.queue.label}queue A`);
    await tauri.reject("chat_steer", "rpc"); // turn 2's steer comes back
    expect(box().value).toBe("steer 2");
    await click($(".q-edit"));
    expect(box().value).toBe("queue A\n\nsteer 2");
  });

  test("put-back model: by turn whatever the order; edited text drops out of the put-back list at once", () => {
    let b: BoxState = { text: "draft", returned: [] };
    b = putBack(b, "B", 2, 1);
    b = putBack(b, "A", 1, 2);
    b = putBack(b, "B2", 2, 3);
    b = putBack(b, "C", 3, 4);
    expect(b.text).toBe("A\n\nB\n\nB2\n\nC\n\ndraft");
    expect(edited(b, b.text + " more").returned).toHaveLength(4); // typing in your draft keeps them
    const e = edited(b, "A\n\nBx\n\nB2\n\nC\n\ndraft"); // you edited B
    expect(e.returned.map((r) => r.text)).toEqual(["A"]); // B and what follows it are yours now
    expect(putBack(e, "A2", 1, 5).text).toBe("A\n\nA2\n\nBx\n\nB2\n\nC\n\ndraft");
    expect(putBack(emptyBox, "", 1, 1)).toBe(emptyBox);
    // the queue keeps which turn each line came from; lines of one turn next to each other stay one block
    const q = queueLines(queueLines([{ turn: 1, text: "S1" }], [{ turn: 1, text: "Q1" }]), [{ turn: 2, text: "Q2" }, { turn: 2, text: "" }]);
    expect(q).toEqual([{ turn: 1, text: "S1\nQ1" }, { turn: 2, text: "Q2" }]);
  });

  test.each(["Codex", "Claude"] as const)("every order of events in 2–3 turns (seeded, %s): put-back text by (turn, order sent), nothing lost, nothing sent by itself", async (who) => {
    // S24: Claude only queues (Tab): no steers, no "send now"; its queue follows the same put-back rules. Both engines draw the same seeds.
    // mulberry32: a fixed seed, so a failure always comes back the same way (the seed is in the message)
    const random = (seed: number) => () => {
      seed = (seed + 0x6d2b79f5) | 0;
      let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
      t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
      return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
    };
    const RUNS = Number(process.env.S7_RUNS ?? 250);
    for (let run = 0; run < RUNS; run++) {
      const r = random(20261203 + run);
      const pick = <T,>(xs: readonly T[]) => xs[Math.floor(r() * xs.length)];
      const N = 2 + Math.floor(r() * 2);
      const plans = Array.from({ length: N }, () => ({
        queue: r() < 0.6,
        steers: Array.from({ length: pick([0, 1, 2, 2, 3]) }, () => pick(["ok", "not_running", "stopping", "rpc"] as const)),
        strip: pick([null, null, "ok", "not_running", "rpc"] as const),
        end: pick(["done", "stopped", "stopDone", "timeout", "busy"] as const),
      })).map((p) => (who === "Claude" ? { ...p, steers: [] as typeof p.steers, strip: null as typeof p.strip } : p));
      const why = `seed ${20261203 + run}: ${JSON.stringify(plans)}`;
      if (run > 0) {
        await act(async () => root.unmount());
        host.remove();
      }
      await ready(who === "Claude");
      if (who === "Claude") {
        await tauri.resolve("chat_capabilities", { codex: "midturn", claude: "queue" });
        await choose();
        await tauri.resolve("chat_new_claude", { chat: "claude-1" });
      }
      const origin = new Map<string, number>(); // token → the turn it was typed in
      // token → its place within the turn: 0 the turn's message, 1 a steer (`rank` = the order sent), 2 a queue line
      const kind = new Map<string, number>();
      const rank = new Map<string, number>();
      let sentCount = 0;
      const tokens = (text: string) => text.split(/\n+/).filter(Boolean);
      const mark = (text: string, turn: number, k: number) => {
        const n = ++sentCount;
        for (const t of tokens(text)) (origin.set(t, turn), kind.set(t, k), rank.set(t, k === 1 ? n : 0));
      };
      const stripNow = () => (strip() ? tokens($(".q-edit")!.textContent!.replace(T.queue.label, "")) : []);
      const userSent = new Set<string>(); // tokens you sent yourself (not by the app)
      const busySends = new Set<number>(); // chat_send calls (by index) that got busy, or queued sends that failed (S8: their text went back to the box)
      const accepted = new Set<string>(); // texts of accepted steers
      const later: { text: string; result: string; after: number }[] = [];
      const sends = () => tauri.calls.filter(([c]) => c === "chat_send").map(([, a]) => (a as { text: string }).text);
      const settleSteer = async (text: string, result: string) => {
        const list = tauri.pending.chat_steer ?? [];
        const at = list.findIndex((p) => p.args?.text === text);
        if (at < 0) return;
        if (result === "ok") {
          accepted.add(text);
          await act(async () => list.splice(at, 1)[0].resolve({ turn: 1, after: 1 }));
        } else await tauri.reject("chat_steer", result, at);
        const queued = stripNow();
        for (const t of tokens(text)) if (queued.includes(t)) (kind.set(t, 2), rank.set(t, 0)); // went to the queue
      };
      let during: { text: string; result: string }[] = [];
      const steerNow = async (text: string, result: string, i: number) => {
        // delivered during the turn (in any order, before it ends), after a later turn, or at the very end
        const when = Math.floor(r() * (N - i + 1)) - 1; // -1 = during
        if (when < 0) during.push({ text, result });
        else later.push({ text, result, after: i + when });
      };
      const deliverAfter = async (i: number) => {
        for (const x of later.filter((x) => x.after === i)) await settleSteer(x.text, x.result);
      };
      for (let i = 0; i < N; i++) {
        const p = plans[i];
        const byQueue = status() !== `${who} · ${T.status.ready}`; // the app sent the queue as this turn
        if (status() === `${who} · ${T.status.ready}`) {
          // you send turn i; what came back into the box goes with it (your choice, so it is yours)
          const before = box().value;
          tokens(before).forEach((t) => userSent.add(t)); // now part of turn i's message
          mark(`${before}\nU${i}`, i, 0);
          await type(before === "" ? `U${i}` : `${before}\n\nU${i}`);
          await key(box(), { key: "Enter" });
        }
        if (status() !== `${who} · ${T.status.working}`) continue;
        await tauri.piece("m1", "x");
        if (p.queue && box().value === "") {
          mark(`Q${i}`, i, 2);
          await type(`Q${i}`);
          await key(box(), { key: "Tab" });
        }
        if (p.strip && strip() && !$<HTMLButtonElement>(".q-act")!.disabled) {
          const text = $(".q-edit")!.textContent!.replace(T.queue.label, "");
          mark(text, i, 1); // you sent it into turn i as a steer: part of it now
          await click($(".q-act"));
          await steerNow(text, p.strip, i);
        }
        for (const [n, result] of p.steers.entries()) {
          if (box().value !== "") break;
          const text = `S${i}${"abc"[n]}`;
          mark(text, i, 1);
          await type(text);
          await key(box(), { key: "Enter" });
          await steerNow(text, result, i);
        }
        const now = during;
        during = [];
        while (now.length > 0) {
          const x = now.splice(Math.floor(r() * now.length), 1)[0];
          await settleSteer(x.text, x.result);
        }
        const call = sends().length - 1;
        if (p.end === "stopped" || p.end === "stopDone") await key(box(), { key: "Escape" });
        if (p.end === "done" || p.end === "stopDone") await tauri.resolve("chat_send", "a");
        else if (p.end === "busy") {
          busySends.add(call);
          await tauri.reject("chat_send", "busy");
        } else {
          // S8 table: a failed queued send gives its text back (Codex). Claude had the message (it is in the saved chat and shows
          // as a turn with its error), so its text stays sent: only busy and Stop-before-send hand a text back
          if (who === "Codex" && byQueue && p.end !== "stopped") busySends.add(call);
          await tauri.reject("chat_send", p.end);
        }
        await deliverAfter(i);
      }
      for (const x of later.filter((x) => x.after >= N)) await settleSteer(x.text, x.result);
      for (const x of tauri.pending.chat_steer?.map((p) => p.args?.text as string) ?? []) await settleSteer(x, "not_running");
      if (box().value !== "") await type(`${box().value}\n\nD`); // a draft typed at the end, after what came back
      for (let guard = 0; status() === `${who} · ${T.status.working}` && guard < 5; guard++) await tauri.resolve("chat_send", "z");
      // the rules
      const boxTokens = box().value.split(/\n+/).filter(Boolean);
      const stripTokens = strip() ? $(".q-edit")!.textContent!.replace(T.queue.label, "").split(/\n+/).filter(Boolean) : [];
      const sent = sends().flatMap((t, n) => (busySends.has(n) ? [] : t.split(/\n+/)));
      const steered = [...accepted].flatMap((t) => t.split(/\n+/));
      for (const token of origin.keys()) {
        const found = [...boxTokens, ...stripTokens, ...sent, ...steered].filter((t) => t === token).length;
        const expected = userSent.has(token) || token.startsWith("U") ? [1, 2] : [1]; // yours may be sent again by you
        expect(expected, `${token} found ${found} times · ${why}`).toContain(found);
      }
      for (const token of origin.keys()) {
        const end = plans[origin.get(token)!].end;
        if (token.startsWith("U") || userSent.has(token) || !["stopped", "stopDone", "timeout"].includes(end)) continue;
        expect(sent.includes(token), `${token} was sent by itself after its turn ended ${end} · ${why}`).toBe(false);
      }
      const at = (t: string) => [origin.get(t) ?? -1, kind.get(t) ?? -1, rank.get(t) ?? -1];
      const back = boxTokens.filter((t) => t !== "D").map(at);
      const byOrder = (a: number[], z: number[]) => a[0] - z[0] || a[1] - z[1] || a[2] - z[2];
      expect(back, `box order ${boxTokens.join(" | ")} · ${why}`).toEqual([...back].sort(byOrder));
      if (boxTokens.includes("D")) expect(boxTokens.at(-1), why).toBe("D");
    }
  }, 120_000);

  test("second steer refused (rpc) before Stop, first settles stopping after the turn ended: first, second, queue, draft (Tester round 5)", async () => {
    await working();
    await type("queue");
    await key(box(), { key: "Tab" });
    await sendText("first");
    await sendText("second");
    await type("draft");
    await tauri.reject("chat_steer", "rpc", 1); // the second comes back first
    expect(box().value).toBe("second\n\ndraft");
    await key(box(), { key: "Escape" });
    await tauri.reject("chat_send", "stopped");
    await tauri.reject("chat_steer", "stopping");
    expect(box().value).toBe("first\n\nsecond\n\nqueue\n\ndraft");
  });

  test("two steers back after Stop keep the order they were sent in, whatever order they settle", async () => {
    await working();
    await sendText("one");
    await sendText("two");
    await click($("button.stop"));
    await tauri.reject("chat_send", "stopped");
    const pending = tauri.calls.filter(([c]) => c === "chat_steer").length;
    expect(pending).toBe(2);
    await tauri.reject("chat_steer", "stopping", 1); // "two" settles first
    await tauri.reject("chat_steer", "stopping");
    expect(box().value).toBe("one\n\ntwo");
  });

  test("Rust's turn number in a result or a piece wins over the screen's count", async () => {
    await working();
    await act(async () => tauri.pending.chat_send.shift()!.resolve({ turn: 5, text: "a", parts: ["a"] }));
    await sendText("next");
    await sendText("steer it");
    expect(tauri.calls.at(-1)).toEqual(["chat_steer", { text: "steer it", turn: 6 }]);
    await tauri.piece("m1", "x", 9);
    await sendText("again");
    expect(tauri.calls.at(-1)).toEqual(["chat_steer", { text: "again", turn: 9 }]);
  });

  test("the text before a steer whose pieces came late goes above the steer at done (Tester 4)", async () => {
    await working("");
    await sendText("shorter");
    await tauri.resolve("chat_steer", { turn: 1, after: 1 }); // Rust: one message came before the steer
    await tauri.piece("m2", "after");
    await tauri.resolve("chat_send", ["before", "after"]);
    expect($(".codex")!.textContent).toMatch(new RegExp(`before.*${T.steerLabel}.*after`));
  });

  test("an accepted steer that resolves after done moves to where Rust saw it", async () => {
    await working("");
    await sendText("shorter");
    await tauri.piece("m2", "after");
    await tauri.resolve("chat_send", ["before", "after"]);
    await tauri.resolve("chat_steer", { turn: 1, after: 1 });
    expect($(".codex")!.textContent).toMatch(new RegExp(`before.*${T.steerLabel}.*after`));
  });

  test("chat_steer names the turn it means: Rust's number of the running chat_send (Security 2)", async () => {
    await working();
    await tauri.resolve("chat_send", "a");
    await sendText("second");
    await sendText("steer it");
    expect(tauri.calls.at(-1)).toEqual(["chat_steer", { text: "steer it", turn: 2 }]);
    await tauri.reject("chat_send", "busy"); // a busy send also took a number in Rust
    await sendText("third");
    await sendText("steer again");
    expect(tauri.calls.at(-1)).toEqual(["chat_steer", { text: "steer again", turn: 3 }]);
  });

  test("helpers: pieces per item, Rust parts by index, Codex text only, joining back", () => {
    let segs: Seg[] = addPiece([], "m1", "a");
    segs = addPiece(segs, "m1", "b");
    segs = [...segs, { kind: "steer", key: 1, text: "s", pending: false }];
    segs = addPiece(segs, "m1", "c"); // a late piece of the old message stays above the steer
    segs = addPiece(segs, "m2", "d");
    expect(segs.map((s) => s.text)).toEqual(["abc", "s", "d"]);
    expect(answerText(segs)).toBe("abc\n\nd");
    // no `after` from Rust yet: the steer keeps its place among the shown text
    expect(applyParts(segs, ["ABC", "D"]).map((s) => s.text)).toEqual(["ABC", "s", "D"]);
    expect(applyParts(segs, ["ABC", "D", "E"]).map((s) => s.text)).toEqual(["ABC", "s", "D", "E"]); // a missed message
    expect(applyParts([], ["x"]).map((s) => s.text)).toEqual(["x"]); // no pieces came
    // Rust's `after` wins over the order pieces came in (Tester case 4: only the text after the steer had arrived)
    const late: Seg[] = [{ kind: "steer", key: 1, text: "s", pending: false, after: 1 }, { kind: "answer", item: "m2", text: "after" }];
    expect(applyParts(late, ["before", "after"]).map((s) => s.text)).toEqual(["before", "s", "after"]);
    expect(applyParts([{ kind: "steer", key: 1, text: "s", pending: false, after: 0 }], ["x"]).map((s) => s.text)).toEqual(["s", "x"]);
    const done = applyParts(late, ["before", "after"]);
    expect(applyParts(done, answerParts(done))[0]).toBe(done[0]); // laying out again keeps the same objects
    expect([joinBack("a", "", "\n"), joinBack("", "b", "\n"), joinBack("a", "b", "\n\n")]).toEqual(["a", "b", "a\n\nb"]);
  });

  test("the S7 classes have their working CSS in app.css, tokens only", () => {
    const read = (f: string) => readFileSync(new URL(f, import.meta.url), "utf8");
    const css = read("../styles/app.css");
    for (const sel of [".queued", ".q-edit", ".q-act", ".q-x", ".steer", ".s-label", ".btn.steer-btn", ".stop.soft", ".key"]) expect(css).toContain(`${sel} {`);
    const s7 = css.slice(css.indexOf("/* S7"));
    // UX/UI at 345c2a6: the steer bubble lines up with its label; narrow windows cap it after the base rule
    expect(s7).toContain(".steer .you { margin: 0 0 0 auto; max-width: none; }");
    expect(s7).toContain(".q-act:disabled { color: var(--ink-2); }");
    expect(s7.lastIndexOf("@media (max-width: 560px) { .steer { max-width: var(--you-width-narrow); } }")).toBeGreaterThan(s7.indexOf(".steer {"));
    expect(s7).not.toMatch(/#[0-9a-f]{3,8}\b|rgb\(/i);
  });
});

describe("Claude text chat", () => {

  test("selects Claude, streams a reply, and stops the same session's next turn", async () => {
    await ready(true);
    await choose();
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    expect(status()).toContain("Claude ·");
    expect(host.textContent).toContain(T.emptySaved);
    await sendText("First");
    await tauri.piece("one", "First reply");
    expect(answers()).toEqual(["Claude: First reply"]);
    await tauri.resolve("chat_send", "First reply");
    await sendText("Second");
    await tauri.piece("two", "Partial");
    await key(box(), { key: "Escape" });
    expect(tauri.calls.at(-1)).toEqual(["chat_stop", { turn: 2 }]);
    await tauri.reject("chat_send", "stopped");
    expect(answers()).toHaveLength(2);
    expect(answers()[1]).toContain("Claude: Partial");
  });

  describe("S24: Tab queues while Claude answers; Enter does not add (Rust says `queue`)", () => {
    const strip = () => $(".queued");
    async function claudeWorking(modes: unknown = { codex: "midturn", claude: "queue" }) {
      await ready(true);
      if (modes !== null) await tauri.resolve("chat_capabilities", modes);
      await choose();
      await tauri.resolve("chat_new_claude", { chat: "claude-1" });
      await sendText("First");
      await tauri.piece("one", "Part one.");
    }

    test("the hint names only the keys that work: a bare Esc / Tab line, and Tab alone once the box has text", async () => {
      await claudeWorking();
      expect($(".hint")!.className).toBe("hint sr");
      expect($(".hint")!.textContent).toBe(T.hint.workingQueue.join(""));
      expect($(".hint")!.textContent).not.toContain("Enter");
      await type("next");
      expect($(".hint")!.className).toBe("hint");
      expect($(".hint")!.textContent).toBe(T.hint.queue.join(""));
      expect($(".hint .key")!.textContent).toBe("Tab");
      expect($(".steer-btn")).toBeNull(); // no steer button: it queues, it cannot add
      expect($("button.stop")!.className).toBe("btn stop");
    });

    test("Tab queues into the strip (edit and remove, no send now); Enter does nothing and the text stays", async () => {
      await claudeWorking();
      await type("next question");
      expect((await key(box(), { key: "Tab" })).defaultPrevented).toBe(true);
      expect(box().value).toBe("");
      expect(strip()!.getAttribute("aria-label")).toBe(T.queue.group);
      expect($(".q-edit")!.textContent).toBe(`${T.queue.label}next question`);
      expect([...strip()!.querySelectorAll("button")].map((b) => b.className)).toEqual(["q-edit", "q-x"]);
      expect(status()).toBe(`Claude · ${T.status.working} · ${T.queuedSaid}`);
      await type("more");
      await key(box(), { key: "Enter" });
      expect(tauri.count("chat_steer")).toBe(0);
      expect(box().value).toBe("more");
      await key(box(), { key: "Tab" });
      expect($(".q-edit")!.textContent).toBe(`${T.queue.label}next question\nmore`);
      await click($(".q-x"));
      expect(strip()).toBeNull();
      expect(tauri.count("chat_send")).toBe(1);
    });

    test("when the answer is done the queued message is sent by itself as the next turn", async () => {
      await claudeWorking();
      await type("next question");
      await key(box(), { key: "Tab" });
      await tauri.resolve("chat_send", "Part one.");
      expect(tauri.calls.filter(([c]) => c === "chat_send").map(([, a]) => a)).toEqual([{ text: "First" }, { text: "next question" }]);
      expect(strip()).toBeNull();
      expect(status()).toBe(`Claude · ${T.status.working}`);
      await tauri.resolve("chat_send", "Answer two.");
      expect(tauri.count("chat_send")).toBe(2);
    });

    test.each(["stopped", "timeout", "claude_answer_failed"])("%s: the queued message is not sent; it goes back in the box before what you typed", async (kind) => {
      await claudeWorking();
      await type("queued text");
      await key(box(), { key: "Tab" });
      await type("typed after");
      await tauri.reject("chat_send", kind);
      expect(tauri.count("chat_send")).toBe(1);
      expect(strip()).toBeNull();
      expect(box().value).toBe("queued text\n\ntyped after");
    });

    test("busy: the turn comes back to the box before what you typed; the queue keeps waiting in the strip and sends nothing", async () => {
      await claudeWorking();
      await type("queued text");
      await key(box(), { key: "Tab" });
      await type("typed after");
      await tauri.reject("chat_send", "busy");
      expect(tauri.count("chat_send")).toBe(1);
      expect($(".queued")!.textContent).toContain("queued text");
      expect(box().value).toBe("First\n\ntyped after");
      expect($(".hint")!.textContent).toBe(T.hint.busy);
    });

    test("until Rust has answered (or if it fails) Claude does neither: Tab moves focus, Enter does nothing", async () => {
      await claudeWorking(null);
      await type("next");
      expect((await key(box(), { key: "Tab" })).defaultPrevented).toBe(false);
      await key(box(), { key: "Enter" });
      expect(strip()).toBeNull();
      expect(tauri.count("chat_steer")).toBe(0);
      expect(box().value).toBe("next");
      expect($(".hint")!.textContent).toBe(T.hint.working[0]); // only what is certain
      await tauri.reject("chat_capabilities", "internal");
      expect((await key(box(), { key: "Tab" })).defaultPrevented).toBe(false);
    });
  });

  describe("S18 L4: a Codex chat with talk in it moves to Claude from the menu", () => {
    const options = async (value: unknown) => {
      while (tauri.pending["chat_engine_options"]?.length) await tauri.resolve("chat_engine_options", value);
    };
    async function talked() {
      await ready(true);
      await sendText("Seed the table");
      await tauri.piece("a", "Done");
      await tauri.resolve("chat_send", "Done");
    }
    async function openMenu(options_: unknown) {
      await options(options_);
      await click(modelButton());
      await options(options_);
      await tauri.resolve("claude_status", "ready");
      await click($('[role="tab"][data-provider="claude"]'));
    }
    const dividers = () => [...host.querySelectorAll('[role="separator"]')].map((d) => d.querySelector(".mid > span")?.textContent);

    test("when Rust disables switching the pane keeps the current engine", async () => {
      await talked();
      await options({ claude: false, why: "off", busy: false });
      expect(modelButton()).toBeNull();
      expect(tauri.count("chat_engine_switch")).toBe(0);
    });

    test("the menu asks Rust, then one tap moves the chat: no new chat, a divider, Claude answers the next message", async () => {
      await talked();
      expect(tauri.calls.some(([c]) => c === "chat_engine_options")).toBe(true);
      await openMenu({ claude: true, busy: false });
      expect($(".eng-note")!.textContent).toContain(T.model.switchNow);
      await click(chooseHaiku());
      expect(tauri.calls.at(-1)).toEqual(["chat_engine_switch", { engine: "claude", model: "claude-haiku-5-5" }]);
      await tauri.resolve("chat_engine_switch", { chat: "c", engine: "claude", model: "claude-haiku-5-5", changed: true });
      expect(tauri.count("chat_new_claude")).toBe(0);
      expect(status()).toContain("Claude ·");
      expect(dividers()).toEqual([T.switched.divider("Claude")]);
      expect(answers()).toEqual(["Codex: Done"]); // the talk so far is still Codex's
      await sendText("More");
      await tauri.piece("b", "Added");
      expect(answers()).toEqual(["Codex: Done", "Claude: Added"]);
      expect(dividers()).toEqual([T.switched.divider("Claude")]); // one divider, between the two
    });

    test("the divider's link shows what Claude got, asks Rust each time it opens, and hides it again", async () => {
      await talked();
      await openMenu({ claude: true, busy: false });
      await click(chooseHaiku());
      await tauri.resolve("chat_engine_switch", { chat: "c", engine: "claude", model: "claude-haiku-5-5", changed: true });
      const link = () => $(".sw-link") as HTMLButtonElement;
      expect(link().textContent).toBe(T.switched.show);
      expect(link().getAttribute("aria-expanded")).toBe("false");
      expect($(".sw-got")).toBeNull();
      expect(tauri.count("chat_handoff")).toBe(0); // nothing is asked until the owner asks to see it
      await click(link());
      expect(tauri.calls.at(-1)).toEqual(["chat_handoff", undefined]);
      await tauri.resolve("chat_handoff", { text: "<thoth_handoff>\nUser: Seed the table\n</thoth_handoff>\n", bytes: 2048 });
      expect(link().textContent).toBe(T.switched.hide);
      expect(link().getAttribute("aria-expanded")).toBe("true");
      const got = $('.sw-got[role="region"]')!;
      expect(got.getAttribute("aria-label")).toBe(T.switched.got);
      expect(got.querySelector("h5")!.textContent).toBe("What Claude got · 2.0 KB");
      expect(got.querySelector("pre")!.textContent).toContain("User: Seed the table");
      await click(link());
      expect($(".sw-got")).toBeNull();
      expect(link().getAttribute("aria-expanded")).toBe("false");
      // opened again: Rust is asked again, and a failure says so in the region
      await click(link());
      await tauri.reject("chat_handoff", "handoff_failed");
      expect($(".sw-got [role=\"alert\"]")!.textContent).toBe(T.switched.gotFailed);
    });

    test("a move Rust refuses leaves the chat on Codex and says why under the talk", async () => {
      await talked();
      await openMenu({ claude: true, busy: false });
      await click(chooseHaiku());
      await tauri.reject("chat_engine_switch", "engine_not_allowed");
      expect(status()).toContain("Codex ·");
      expect(dividers()).toEqual([]);
      expect(alerts().map((a) => a.textContent)).toContain(T.switched.failed);
    });

    test("a move refused for a note that isn’t listed says so, with no name and no “only Codex”", async () => {
      await talked();
      await openMenu({ claude: true, busy: false });
      await click(chooseHaiku());
      await tauri.reject("chat_engine_switch", "engine_not_allowed", 0, { why: "note_unlisted" });
      expect(status()).toContain("Codex ·");
      const said = alerts().map((a) => a.textContent).join(" ");
      expect(said).toContain("Claude can’t join this chat: a note it used isn’t listed, so Thoth can’t check who may see it. Start a new chat to use Claude, or fix the Notes folder first.");
      expect(said).not.toContain("only Codex");
    });

    test("while Codex answers the move waits for the reply, then runs once", async () => {
      await talked();
      await options({ claude: true, busy: false });
      await sendText("More");
      await tauri.piece("b", "Part");
      await click(modelButton());
      await options({ claude: true, busy: true });
      await tauri.resolve("claude_status", "ready");
      await click($('[role="tab"][data-provider="claude"]'));
      expect($(".eng-note")!.textContent).toBe(T.model.switchWait);
      await click(chooseHaiku());
      expect(tauri.count("chat_engine_switch")).toBe(0); // Codex is still answering
      await tauri.resolve("chat_send", "Part and the rest");
      expect(tauri.calls.filter(([c]) => c === "chat_engine_switch")).toEqual([["chat_engine_switch", { engine: "claude", model: "claude-haiku-5-5" }]]);
      await tauri.resolve("chat_engine_switch", { chat: "c", engine: "claude", model: "claude-haiku-5-5", changed: true });
      expect(status()).toContain("Claude ·");
      expect(tauri.count("chat_engine_switch")).toBe(1);
    });

    test("a saved chat from the list (its name stays on the pane) asks once it has opened", async () => {
      tauri = fakeTauri();
      host = document.createElement("div");
      document.body.append(host);
      root = createRoot(host);
      mounted = true;
      await act(async () => root.render(<App api={tauri.api} allowClaude opening="A saved chat" />));
      expect(tauri.count("chat_engine_options")).toBe(0); // still opening
      await tauri.resolve("chat_start", { chat: "c", loaded: true, lastTurn: 1, turns: [{ status: "completed", items: [{ kind: "user", text: "Seed" }, { kind: "answer", text: "Seeded" }] }] });
      expect(tauri.count("chat_engine_options")).toBe(1);
    });

    test("a chat that moved opens whole: its earlier talk first, then a divider, then Claude's", async () => {
      await mount(true);
      await tauri.resolve("chat_start", {
        chat: "c", loaded: true, lastTurn: 1, engine: "claude", model: "claude-haiku-5-5",
        earlier: [{ engine: "codex", turns: [{ status: "completed", items: [{ kind: "user", text: "Seed" }, { kind: "answer", text: "Seeded" }] }] }],
        turns: [{ status: "completed", items: [{ kind: "user", text: "Add a column" }, { kind: "answer", text: "Added" }] }],
      });
      expect(answers()).toEqual(["Codex: Seeded", "Claude: Added"]);
      expect(dividers()).toEqual([T.switched.divider("Claude")]);
    });
  });

  const codexMark = () => $('[role="tab"][data-provider="codex"]');

  test("S16: an empty Claude chat goes back to Codex in the same pane, and the box keeps its text", async () => {
    await ready(true);
    await type("Keep this");
    await choose();
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    expect(status()).toContain("Claude ·");
    await click(modelButton());
    expect($('[role="tab"][data-provider="claude"]')!.getAttribute("aria-selected")).toBe("true"); // it opens on the chat's own engine
    expect(codexMark()!.getAttribute("aria-disabled")).toBeNull();
    await click(codexMark());
    expect(tauri.calls.at(-1)).toEqual(["chat_new_codex", undefined]);
    expect($('[role="menu"]')).toBeNull(); // the menu closed
    await tauri.resolve("chat_new_codex", { chat: "codex-2" });
    expect(status()).not.toContain("Claude");
    expect(tauri.count("chat_check_account")).toBeGreaterThan(0);
    expect(box().value).toBe("Keep this");
    // it is a Codex chat again: its picker offers both marks, and a first send goes to the new chat
    await sendText("Hello");
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "Hello" }]);
  });

  const chooseModel = (word: string) => [...host.querySelectorAll('[role="menuitemradio"]')].find((row) => row.textContent?.includes(word)) ?? null;

  test("S37: an empty chat on an earlier model keeps that row, to go back to, until a message goes out on another one", async () => {
    await mount(true);
    await tauri.resolve("chat_start", { chat: "claude-0", engine: "claude", model: "claude-opus-5-5", loaded: false, turns: [], lastTurn: 0 });
    const rows = () => [...host.querySelectorAll('[role="menuitemradio"]')].map((r) => [r.querySelector(".txt")!.firstChild!.textContent, r.getAttribute("aria-checked")]);
    await click(modelButton() ?? $(".pick-in"));
    await tauri.resolve("claude_status", "ready");
    expect(rows()).toEqual([["Claude Fable 5.2", "false"], ["Claude Opus 5.6", "false"], ["Claude Sonnet 5.6", "false"], ["Claude Haiku 5.5", "false"], ["Claude Opus 5.5", "true"]]);
    expect(chooseModel("Fable")!.querySelector("small")!.textContent).toBe("May cost extra on some Claude plans");
    await click(chooseModel("Sonnet 5.6"));
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    await click(modelButton());
    await click(chooseModel("Opus 5.5")); // nothing was sent on the new model: the old one can be taken again
    expect(tauri.calls.at(-1)).toEqual(["chat_new_claude", { model: "claude-opus-5-5", swap: true }]);
    await tauri.resolve("chat_new_claude", { chat: "claude-2" });
    await click(modelButton());
    await click(chooseModel("Sonnet 5.6"));
    await tauri.resolve("chat_new_claude", { chat: "claude-3" });
    await sendText("Hello");
    await tauri.resolve("chat_send", "done");
    await click(modelButton() ?? $(".pick-in"));
    expect(rows().map(([name]) => name)).not.toContain("Claude Opus 5.5");
  });

  test("an empty Claude chat takes another Claude model in the same pane: the menu marks the model in use, and the box keeps its text", async () => {
    await ready(true);
    await type("Keep this");
    await choose();
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    await click(modelButton());
    expect(chooseModel("Haiku")!.getAttribute("aria-checked")).toBe("true");
    expect(chooseModel("Sonnet")!.getAttribute("aria-checked")).toBe("false");
    expect(chooseModel("Sonnet")!.hasAttribute("disabled")).toBe(false);
    await click(chooseModel("Haiku")); // the model in use: nothing happens
    expect(tauri.count("chat_new_claude")).toBe(1);
    await click(modelButton());
    await click(chooseModel("Sonnet"));
    expect(tauri.calls.at(-1)).toEqual(["chat_new_claude", { model: "claude-sonnet-5-6", swap: true }]);
    expect($('[role="menu"]')).toBeNull(); // the menu closed
    await tauri.resolve("chat_new_claude", { chat: "claude-2" });
    expect(modelButton()!.textContent).toContain("Claude Sonnet 5.6");
    expect(box().value).toBe("Keep this");
    await click(modelButton());
    expect(chooseModel("Sonnet")!.getAttribute("aria-checked")).toBe("true");
    expect(chooseModel("Haiku")!.getAttribute("aria-checked")).toBe("false");
    await click(chooseModel("Sonnet"));
    await sendText("Hello");
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "Hello" }]);
  });

  test("changing the model of an empty Claude chat fails: the chat stays as it was, with one line saying so", async () => {
    await ready(true);
    await choose();
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    await click(modelButton());
    await click(chooseModel("Sonnet"));
    await tauri.reject("chat_new_claude", "claude_start_failed");
    expect(alerts().length).toBeGreaterThan(0);
    expect(modelButton()!.textContent).toContain("Claude Haiku 5.5");
    expect(box().disabled).toBe(false);
    await sendText("Still Haiku");
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "Still Haiku" }]);
  });

  test("changing the model with three Claude sessions open does not show the send-again card (Tester, PR #146)", async () => {
    await ready(true);
    await choose();
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    await click(modelButton());
    await click(chooseModel("Sonnet"));
    await tauri.reject("chat_new_claude", "claude_max_chats");
    expect(alerts().length).toBeGreaterThan(0);
    expect(alerts().map((x) => x.textContent).join()).not.toContain(T.claude.closed.full.title);
    expect(modelButton()!.textContent).toContain("Claude Haiku 5.5");
    expect(box().disabled).toBe(false);
  });

  test("a Claude chat that has a message keeps its model: the picker is gone and no other model can be asked for", async () => {
    await ready(true);
    await choose();
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    await sendText("First");
    await tauri.piece("one", "First reply");
    await tauri.resolve("chat_send", "First reply");
    expect(modelButton()).toBeNull();
    expect(tauri.count("chat_new_claude")).toBe(1);
  });

  test("S16: arrow keys over the marks only move focus; they never move the chat back to Codex", async () => {
    await ready(true);
    await choose();
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    await click(modelButton());
    const claudeTab = $('[role="tab"][data-provider="claude"]')!;
    claudeTab.focus();
    await key(claudeTab, { key: "ArrowUp" });
    expect(document.activeElement).toBe(codexMark());
    expect(tauri.count("chat_new_codex")).toBe(0);
    expect($('[role="menu"]')).not.toBeNull();
  });

  test("S16: going back to Codex fails: the Claude chat stays as it was, with one line saying so", async () => {
    await ready(true);
    await choose();
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    await click(modelButton());
    await click(codexMark());
    await tauri.reject("chat_new_codex", "codex_unavailable");
    expect(alerts().length).toBeGreaterThan(0);
    expect(status()).toContain("Claude ·");
    expect(box().disabled).toBe(false);
    await sendText("Still Claude");
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "Still Claude" }]);
  });

  test("S16: a Claude chat that has a message does not offer Codex any more", async () => {
    await ready(true);
    await choose();
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    await sendText("First");
    await tauri.piece("one", "First reply");
    await tauri.resolve("chat_send", "First reply");
    expect(modelButton()).toBeNull();
    expect($(".pick-in[data-locked]")).not.toBeNull();
    expect(tauri.count("chat_new_codex")).toBe(0);
  });

  test("preserves the composer when three sessions are already open", async () => {
    await ready(true);
    await type("Keep this");
    await choose();
    await tauri.reject("chat_new_claude", "claude_max_chats");
    expect(box().value).toBe("Keep this");
    expect(alerts().map((x) => x.textContent).join()).toContain(T.claude.closed.full.title);
    expect(tauri.count("chat_send")).toBe(0);
  });

  test("opens the browser only after an explicit click on the sign-in card", async () => {
    await ready(true);
    await click(modelButton());
    await tauri.resolve("claude_status", "signed_out");
    await click($('[role="tab"][data-provider="claude"]')); // S16: Claude's models are under its mark
    await key($('.pick-in')!, { key: "ArrowDown" });
    await key($('[role="menuitem"]')!, { key: "Home" });
    expect(document.activeElement).toBe($('[role="menuitem"]'));
    await click($('[role="menuitem"]'));
    expect(tauri.count("claude_sign_in")).toBe(0);
    await click($('[data-sign-in] .act'));
    expect(tauri.count("claude_sign_in")).toBe(1);
    await click($('[data-sign-in] .act.quiet'));
    expect(tauri.count("claude_cancel_sign_in")).toBe(1);
    await tauri.resolve("claude_cancel_sign_in");
    await tauri.resolve("claude_sign_in", "signed_out");
    expect($('[data-sign-in]')).toBeNull();
  });
});

describe("S19 the / command menu (owner decision 2026-12-13, direction A)", () => {
  const compact = vi.mocked(slashMock.fn as typeof compactChat);
  const menu = () => $('[role="listbox"]');
  const row = () => $<HTMLElement>('[role="option"]');
  const hint = () => $(".hint")!;
  /** What a real press does: mousedown (the box keeps focus unless it is cancelled), then blur, then click */
  async function press(el: Element) {
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    await act(async () => el.dispatchEvent(down));
    if (!down.defaultPrevented) await act(async () => (document.activeElement as HTMLElement | null)?.blur());
    await act(async () => (el as HTMLElement).click());
    return down;
  }
  const sentTexts = () => tauri.calls.filter(([c]) => c === "chat_send" || c === "chat_steer").map(([, a]) => (a as { text: string }).text);
  beforeEach(() => {
    slashMock.plain = null;
    compact.mockReset().mockResolvedValue({ ok: false, kind: "busy" });
  });
  async function claudeChat() {
    await ready(true);
    await click($(".pick-in[aria-haspopup=menu]"));
    await tauri.resolve("claude_status", "ready");
    await click($('[role="tab"][data-provider="claude"]'));
    await click([...host.querySelectorAll('[role="menuitemradio"]')].find((r) => r.textContent?.includes("Haiku")) ?? null);
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    expect(status()).toContain("Claude ·");
  }

  test("/ as the first character opens the menu with /compact chosen; focus stays in the box", async () => {
    await ready();
    expect(menu()).toBeNull();
    await type("/");
    expect(menu()!.getAttribute("aria-label")).toBe(T.slash.label);
    expect($(".menu-label")!.textContent).toBe(T.slash.label);
    expect(row()!.getAttribute("aria-selected")).toBe("true");
    expect(row()!.getAttribute("aria-disabled")).toBeNull();
    expect(row()!.textContent).toBe(`/compact${T.slash.compact}`);
    expect($(".pick-keys")!.textContent).toBe(T.slash.keys);
    expect(box().getAttribute("aria-activedescendant")).toBe(row()!.id);
    expect(box().getAttribute("aria-controls")).toBe(menu()!.id);
    expect(document.activeElement).toBe(box());
  });

  test("/com filters by prefix and underlines the typed part; no match, a space, text before it or a second slash: no menu", async () => {
    await ready();
    await type("/com");
    expect(row()).not.toBeNull();
    expect($("[role=option] mark")!.textContent).toBe("com");
    for (const t of ["/x", "/compactx", "/usr/bin/env ls", "/compact now", " /", "see /co", "hello", ""]) {
      await type(t);
      expect(menu(), JSON.stringify(t)).toBeNull();
      expect(box().getAttribute("aria-activedescendant")).toBeNull();
    }
  });

  test("a path or an unknown command is sent as a normal message", async () => {
    await ready();
    await sendText("/usr/bin/env ls");
    expect(sentTexts()).toEqual(["/usr/bin/env ls"]);
    await tauri.resolve("chat_send", "ok");
    await sendText("/unknown");
    expect(sentTexts()).toEqual(["/usr/bin/env ls", "/unknown"]);
    expect(compact).not.toHaveBeenCalled();
  });

  test("↑ and ↓ move the chosen row without leaving the box", async () => {
    await ready();
    await type("/");
    const e = await key(box(), { key: "ArrowDown" });
    expect(e.defaultPrevented).toBe(true);
    expect(row()!.getAttribute("aria-selected")).toBe("true"); // one command: it wraps to itself
    await key(box(), { key: "ArrowUp" });
    expect(row()!.getAttribute("aria-selected")).toBe("true");
    expect(document.activeElement).toBe(box());
  });

  test("Esc closes only the menu: the text stays and the menu stays closed until the box is empty and / is typed again", async () => {
    await ready();
    await type("/com");
    const e = await key(box(), { key: "Escape" });
    expect(e.defaultPrevented).toBe(true);
    expect(menu()).toBeNull();
    expect(box().value).toBe("/com");
    await type("/comp");
    expect(menu()).toBeNull();
    await type("");
    await type("/");
    expect(menu()).not.toBeNull();
  });

  test("an Esc that does not come from the box still stops a running reply, menu or not", async () => {
    await ready();
    await sendText("q");
    await tauri.piece("m1", "Part one.");
    await type("/");
    expect(menu()).not.toBeNull();
    await act(async () => { window.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape" })); }); // not from the box: Stop as before
    expect(tauri.count("chat_stop")).toBe(1);
    await tauri.reject("chat_send", "stopped");
  });

  test("Esc in the box on the menu is handled before the window's Esc (no Stop)", async () => {
    await ready();
    await sendText("q");
    await tauri.piece("m1", "Part one.");
    await type("/");
    await key(box(), { key: "Escape" });
    expect(tauri.count("chat_stop")).toBe(0);
    expect(menu()).toBeNull();
    await key(box(), { key: "Escape" });
    expect(tauri.count("chat_stop")).toBe(1);
  });

  test("Enter on the chosen row asks Codex to compact and sends nothing; done: the box is empty, no line", async () => {
    compact.mockResolvedValue({ ok: true });
    await ready();
    await type("/");
    await key(box(), { key: "Enter" });
    expect(compact).toHaveBeenCalledTimes(1);
    expect(sentTexts()).toEqual([]);
    expect(box().value).toBe("");
    expect(menu()).toBeNull();
    expect(host.textContent).not.toContain("/compact isn’t");
  });

  test("typing the whole /compact (menu closed by Esc) and Enter runs it too; with arguments it is a normal message", async () => {
    compact.mockResolvedValue({ ok: true });
    await ready();
    await type("/compact");
    await key(box(), { key: "Escape" });
    await key(box(), { key: "Enter" });
    expect(compact).toHaveBeenCalledTimes(1);
    expect(sentTexts()).toEqual([]);
    await type("/compact keep the notes");
    await key(box(), { key: "Enter" });
    expect(compact).toHaveBeenCalledTimes(1);
    expect(sentTexts()).toEqual(["/compact keep the notes"]);
  });

  test("the send button never sends /compact as a message", async () => {
    compact.mockResolvedValue({ ok: true });
    await ready();
    await type("/compact");
    await click($("button.send"));
    expect(sentTexts()).toEqual([]);
    expect(compact).toHaveBeenCalledTimes(1);
    await type("/");
    await click($("button.send")); // the arrow sends the text "/": only Enter (or a click on the row) runs the chosen row
    expect(compact).toHaveBeenCalledTimes(1);
    expect(sentTexts()).toEqual(["/"]);
  });

  test("compact is blocked, not queued, while Codex answers (busy): the line says so as a status, nothing is sent, the text stays", async () => {
    await ready();
    await type("/compact");
    await key(box(), { key: "Enter" });
    expect(sentTexts()).toEqual([]);
    expect(box().value).toBe("/compact");
    expect(hint().textContent).toBe(T.notice.compact_busy);
    expect(hint().className).toBe("hint");
    expect(hint().getAttribute("role")).toBe("status");
    await type("/compact ");
    expect(hint().className).toBe("hint sr"); // typing on clears the line
  });

  test("not open: a status line, the text stays", async () => {
    compact.mockResolvedValue({ ok: false, kind: "not_open" });
    await ready();
    await type("/compact");
    await key(box(), { key: "Enter" });
    expect(hint().textContent).toBe(T.notice.compact_not_open);
    expect(hint().getAttribute("role")).toBe("status");
    expect(box().value).toBe("/compact");
  });

  test("Rust says it is a Claude chat (unsupported): the Claude line, the text stays", async () => {
    compact.mockResolvedValue({ ok: false, kind: "unsupported" });
    await ready();
    await type("/compact");
    await key(box(), { key: "Enter" });
    expect(hint().textContent).toBe(T.notice.compact_claude);
    expect(box().value).toBe("/compact");
  });

  test.each([
    ["rpc", "compact_failed"],
    ["turn_failed", "compact_failed"],
    ["compaction_not_started", "compact_failed"],
    ["failed", "compact_failed"],
    ["stopped", "compact_stopped"],
  ] as const)("%s: an alert line, the box is empty, nothing is sent", async (kind, line) => {
    compact.mockResolvedValue({ ok: false, kind });
    await ready();
    await type("/compact");
    await key(box(), { key: "Enter" });
    expect(hint().textContent).toBe(T.notice[line]);
    expect(hint().getAttribute("role")).toBe("alert");
    expect(box().value).toBe("");
    expect(sentTexts()).toEqual([]);
    await type("x");
    expect(hint().getAttribute("role")).toBeNull();
  });

  test("a compact that throws counts as failed", async () => {
    slashMock.plain = () => Promise.reject(new Error("boom"));
    await ready();
    await type("/");
    await key(box(), { key: "Enter" });
    expect(hint().textContent).toBe(T.notice.compact_failed);
    expect(box().value).toBe("");
  });

  test("while compact runs (spec 4): the box is empty, the menu is closed, the line shows; a second /compact and a message are blocked; the end takes the line away", async () => {
    let done: (r: { ok: true }) => void = () => {};
    compact.mockReturnValue(new Promise<{ ok: true }>((r) => (done = r)));
    await ready();
    await type("/compact");
    await key(box(), { key: "Enter" });
    expect(compact).toHaveBeenCalledTimes(1);
    expect(box().value).toBe("");
    expect(menu()).toBeNull();
    const line = () => $(".col > p.compacted");
    expect(line()!.textContent).toBe(T.compacting);
    expect(line()!.getAttribute("role")).toBe("status");
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(true);
    await type("/compact");
    await key(box(), { key: "Enter" }); // another /compact: not asked again
    expect(compact).toHaveBeenCalledTimes(1);
    expect(box().value).toBe("/compact");
    await type("hello");
    await key(box(), { key: "Enter" }); // a message waits like it waits for a reply: blocked, the text stays, the busy line says why
    expect(sentTexts()).toEqual([]);
    expect(box().value).toBe("hello");
    expect(hint().textContent).toBe(T.notice.compact_busy);
    await type("/");
    expect(row()!.getAttribute("aria-disabled")).toBe("true");
    await type("hello later");
    await act(async () => done({ ok: true }));
    expect(line()).toBeNull();
    expect(box().value).toBe("hello later");
    expect(hint().className).toBe("hint sr");
    await key(box(), { key: "Enter" });
    expect(sentTexts()).toEqual(["hello later"]); // free again
  });

  test("a refused compact (busy) puts the text back before what you typed meanwhile and removes the line", async () => {
    let fail: (r: { ok: false; kind: "busy" }) => void = () => {};
    compact.mockReturnValue(new Promise((r) => (fail = r)));
    await ready();
    await type("/compact");
    await key(box(), { key: "Enter" });
    expect(box().value).toBe("");
    await type("note");
    await act(async () => fail({ ok: false, kind: "busy" }));
    expect($(".col > p.compacted")).toBeNull();
    expect(box().value).toBe("/compact\n\nnote");
    expect(hint().textContent).toBe(T.notice.compact_busy);
  });

  test("a failed compact removes the line and leaves the box empty", async () => {
    let fail: (r: { ok: false; kind: "turn_failed" }) => void = () => {};
    compact.mockReturnValue(new Promise((r) => (fail = r)));
    await ready();
    await type("/compact");
    await key(box(), { key: "Enter" });
    expect($(".col > p.compacted")).not.toBeNull();
    await act(async () => fail({ ok: false, kind: "turn_failed" }));
    expect($(".col > p.compacted")).toBeNull();
    expect(box().value).toBe("");
    expect(hint().getAttribute("role")).toBe("alert");
  });

  test("a click on the row keeps focus in the box: mousedown is cancelled, so no blur comes before the click", async () => {
    compact.mockResolvedValue({ ok: true });
    await ready();
    await type("/");
    const blurred = vi.fn();
    box().addEventListener("blur", blurred);
    const down = await press(row()!);
    expect(down.defaultPrevented).toBe(true);
    expect(blurred).not.toHaveBeenCalled();
    expect(document.activeElement).toBe(box());
    expect(compact).toHaveBeenCalledTimes(1); // the click still ran the command
    expect(box().value).toBe("");
  });

  test("the press helper itself blurs when mousedown is not cancelled (so the test above can fail)", async () => {
    await ready();
    const other = document.createElement("button");
    host.append(other);
    const blurred = vi.fn();
    box().addEventListener("blur", blurred);
    await press(other);
    expect(blurred).toHaveBeenCalledTimes(1);
  });

  test("while Codex answers the row is dimmed with the reason; Enter, the arrow, Tab and a click send, steer and queue nothing", async () => {
    await ready();
    await sendText("q");
    await tauri.piece("m1", "Part one.");
    await type("/");
    expect(row()!.getAttribute("aria-disabled")).toBe("true");
    expect(row()!.getAttribute("aria-selected")).toBe("false");
    expect(row()!.textContent).toBe(`/compact${T.slash.busy}`);
    expect($(".pick-keys")!.textContent).toBe(T.slash.keysOff);
    await key(box(), { key: "Enter" });
    await press(row()!);
    expect(box().value).toBe("/");
    await type("/compact");
    await key(box(), { key: "Enter" });
    const tab = await key(box(), { key: "Tab" });
    expect(tab.defaultPrevented).toBe(true);
    await click($(".steer-btn"));
    expect(tauri.count("chat_steer")).toBe(0);
    expect(tauri.count("chat_send")).toBe(1);
    expect($(".queued")).toBeNull();
    expect(compact).not.toHaveBeenCalled();
    expect(box().value).toBe("/compact");
    await type("shorter");
    await key(box(), { key: "Enter" }); // a normal steer still works
    expect(tauri.count("chat_steer")).toBe(1);
  });

  test("not while the chat starts: /compact is held, not sent as a message", async () => {
    await mount();
    await type("/");
    expect(menu()).not.toBeNull(); // the menu opens, the row is dimmed with its own reason (UX/UI)
    expect(row()!.getAttribute("aria-disabled")).toBe("true");
    expect(row()!.textContent).toBe(`/compact${T.slash.starting}`);
    expect($(".pick-keys")!.textContent).toBe(T.slash.keysOff);
    await type("/compact");
    await key(box(), { key: "Enter" });
    await click(row()!);
    expect(tauri.count("chat_send")).toBe(0);
    expect(box().value).toBe("/compact");
    expect(compact).not.toHaveBeenCalled();
    await tauri.resolve("chat_start");
    expect(tauri.count("chat_send")).toBe(0);
  });

  test("Enter that confirms Thai IME text does not run the command", async () => {
    compact.mockResolvedValue({ ok: true });
    await ready();
    await type("/");
    await key(box(), { key: "Enter", isComposing: true });
    await key(box(), { key: "Enter", keyCode: 229 });
    expect(compact).not.toHaveBeenCalled();
    expect(box().value).toBe("/");
  });

  test("Claude: the row is open like Codex's; Enter on it, the typed command and the send button ask Rust to compact and send nothing (S25)", async () => {
    compact.mockResolvedValue({ ok: true });
    await claudeChat();
    await type("/");
    expect(row()!.getAttribute("aria-disabled")).toBeNull();
    expect(row()!.getAttribute("aria-selected")).toBe("true");
    expect(row()!.textContent).toBe(`/compact${T.slash.compact}`);
    expect($(".pick-keys")!.textContent).toBe(T.slash.keys);
    await key(box(), { key: "Enter" });
    expect(compact).toHaveBeenCalledTimes(1);
    expect(box().value).toBe("");
    await type("/compact");
    await key(box(), { key: "Escape" });
    await key(box(), { key: "Enter" });
    expect(compact).toHaveBeenCalledTimes(2);
    await type("/compact  ");
    await click($("button.send"));
    expect(compact).toHaveBeenCalledTimes(3);
    await type("/");
    await press(row()!); // a click on the row runs it too
    expect(compact).toHaveBeenCalledTimes(4);
    expect(tauri.count("chat_send")).toBe(0);
    expect(hint().className).toBe("hint sr");
  });

  test("Claude: /compact with text after it, or after spaces or a newline, sends nothing and says to type it alone (D1); the text stays", async () => {
    await claudeChat();
    for (const text of ["/compact with notes", " /compact", "\n/compact", "  \n /COMPACT", " /compact with notes"]) {
      await type(text);
      await key(box(), { key: "Enter" });
      expect(hint().textContent, text).toBe(T.notice.compact_args);
      expect(hint().getAttribute("role")).toBe("status");
      expect(box().value).toBe(text);
      await type("hi"); // a change clears the line
      expect(hint().className).toBe("hint sr");
    }
    await type(" /compact");
    await click($("button.send"));
    expect(hint().textContent).toBe(T.notice.compact_args);
    await type("/compact with notes");
    await key(box(), { key: "Escape" });
    await click($("button.send"));
    expect(hint().textContent).toBe(T.notice.compact_args);
    expect(tauri.count("chat_send")).toBe(0);
    expect(compact).not.toHaveBeenCalled();
    await type(" /compacted");
    await key(box(), { key: "Enter" }); // another word: stopped too, with the general line
    expect(hint().textContent).toBe(T.notice.slash_claude);
    expect(tauri.count("chat_send")).toBe(0);
  });

  test("Claude: while a reply runs the row says the same as Codex's, and Enter, a click and Tab send, steer, queue and compact nothing (S25)", async () => {
    await claudeChat();
    await tauri.resolve("chat_capabilities", { codex: "midturn", claude: "queue" });
    await sendText("q");
    await tauri.piece("m1", "Part one.");
    await type("/");
    expect(row()!.getAttribute("aria-disabled")).toBe("true");
    expect(row()!.getAttribute("aria-selected")).toBe("false");
    expect(row()!.textContent).toBe(`/compact${T.slash.busy}`);
    expect($(".pick-keys")!.textContent).toBe(T.slash.keysOff);
    await key(box(), { key: "Enter" });
    await press(row()!);
    expect(box().value).toBe("/");
    for (const text of ["/compact", "/compact with notes", " /compact"]) {
      await type(text);
      await key(box(), { key: "Enter" });
      expect((await key(box(), { key: "Tab" })).defaultPrevented, text).toBe(true); // Tab keeps the text and queues nothing
      expect($(".queued"), text).toBeNull();
      expect(box().value).toBe(text);
    }
    expect(tauri.count("chat_send")).toBe(1);
    expect(tauri.count("chat_steer")).toBe(0);
    expect(compact).not.toHaveBeenCalled();
    await type("later");
    await key(box(), { key: "Tab" });
    expect($(".queued")).not.toBeNull(); // a normal message still queues
  });

  test("Claude folder chat: the row says folder chats are not there yet; Enter, the typed command and a click say so, send nothing and keep the text (R7)", async () => {
    await mount(true);
    await tauri.resolve("chat_start", { chat: "c", engine: "claude", model: "claude-haiku-5-5", loaded: false, turns: [], lastTurn: 0, folder: "/work/demo" });
    await type("/");
    expect(row()!.getAttribute("aria-disabled")).toBe("true");
    expect(row()!.textContent).toBe(`/compact${T.slash.claude}`);
    expect($(".pick-keys")!.textContent).toBe(T.slash.keysOff);
    await key(box(), { key: "Enter" });
    expect(hint().textContent).toBe(T.notice.compact_claude);
    expect(box().value).toBe("/");
    await press(row()!);
    expect(hint().textContent).toBe(T.notice.compact_claude);
    await type("/compact");
    await key(box(), { key: "Escape" });
    await key(box(), { key: "Enter" });
    await click($("button.send"));
    expect(hint().textContent).toBe(T.notice.compact_claude);
    expect(box().value).toBe("/compact");
    await type("/clear");
    await key(box(), { key: "Enter" });
    expect(hint().textContent).toBe(T.notice.slash_claude); // another word: the general line, as anywhere in Claude
    expect(tauri.count("chat_send")).toBe(0);
    expect(compact).not.toHaveBeenCalled();
  });

  test("a Codex folder chat compacts as before: the row is open", async () => {
    await mount();
    await tauri.resolve("chat_start", { chat: "c", loaded: false, turns: [], lastTurn: 0, folder: "/work/demo" });
    await type("/");
    expect(row()!.getAttribute("aria-disabled")).toBeNull();
    expect(row()!.textContent).toBe(`/compact${T.slash.compact}`);
  });

  test.each([
    ["compact_empty", "compact_empty", "", "status"],
    ["timeout", "compact_failed", "", "alert"],
    ["turn_failed", "compact_failed", "", "alert"],
    ["stopped", "compact_stopped", "", "alert"],
    ["busy", "compact_busy", "/compact", "status"],
    ["unsupported", "compact_claude", "/compact", undefined],
  ] as const)("Claude: Rust's %s says %s; the box ends up as %j", async (kind, notice, left, role) => {
    compact.mockResolvedValue({ ok: false, kind });
    await claudeChat();
    await type("/compact");
    await key(box(), { key: "Enter" });
    expect(hint().textContent).toBe(T.notice[notice]);
    expect(hint().getAttribute("role")).toBe(role ?? null);
    expect(box().value).toBe(left);
    expect($(".col > p.compacted")).toBeNull(); // the pending line is gone
    expect(tauri.count("chat_send")).toBe(0);
  });

  test.each(["codex", "claude"] as const)("%s: /compact in a chat with a message: the pending line, then one divider with no numbers in its place, and the ring comes from chat://context", async (engine) => {
    let done: (r: { ok: true }) => void = () => {};
    compact.mockReturnValue(new Promise<{ ok: true }>((r) => (done = r)));
    if (engine === "claude") await claudeChat();
    else await ready();
    await sendText("first question");
    await tauri.resolve("chat_send", "first answer");
    await tauri.emit(CONTEXT, { chat: "c", turn: 1, used: 100_000, window: 258_000 });
    expect($(".ctx")!.getAttribute("aria-label")).toBe("Context 39% used · 100k of 258k tokens");
    await type("/compact");
    await key(box(), { key: "Enter" });
    expect($(".col > p.compacted")!.textContent).toBe(T.compacting);
    expect($(".col > p.compacted")!.getAttribute("role")).toBe("status");
    expect($(".col > p.compacted > .spin-s")!.getAttribute("aria-hidden")).toBe("true"); // a decorative spinner while it works
    const lines = () => [...host.querySelectorAll("p.compacted")].map((e) => e.textContent);
    const place = (el: Element | null) => el?.previousElementSibling?.matches(".reply") && el.previousElementSibling.querySelector(".acts") !== null;
    expect(place($(".col > p.compacted"))).toBe(true); // the pending line sits after the whole reply, its actions included
    await tauri.emit(COMPACTED, { chat: "c", turn: 1 });
    expect(lines()).toEqual([T.compacted]); // the divider took the pending line's place
    expect($(".reply p.compacted")).toBeNull(); // not inside the reply, above its actions
    expect($(".compacted .spin-s")).toBeNull(); // the divider has no spinner
    expect(place($(".col > p.compacted"))).toBe(true); // the same place as the pending line: nothing jumps
    expect(lines()[0]).not.toMatch(/\d/);
    expect($(".ctx")).toBeNull(); // the old number is gone until the new one comes
    await tauri.emit(CONTEXT, { chat: "c", turn: 1, used: 20_000, window: 258_000 });
    expect($(".ctx")!.getAttribute("aria-label")).toBe("Context 8% used · 20k of 258k tokens");
    await act(async () => done({ ok: true }));
    expect(lines()).toEqual([T.compacted]);
    expect($(".ctx")).not.toBeNull();
    expect(answers().join("|")).toContain("first answer");
  });

  test("an engine change clears the ring: Codex's number never sits on a Claude chat", async () => {
    await ready(true);
    await tauri.emit(CONTEXT, { chat: "c", turn: 0, used: 100_000, window: 258_000 });
    expect($(".ctx")).not.toBeNull();
    await click($(".pick-in[aria-haspopup=menu]"));
    await tauri.resolve("claude_status", "ready");
    await click($('[role="tab"][data-provider="claude"]'));
    await click(chooseHaiku());
    await tauri.resolve("chat_new_claude", { chat: "claude-1" });
    expect(status()).toContain("Claude ·");
    expect($(".ctx")).toBeNull();
  });

  test("Codex: /compact after a space is a normal message (the menu and the command need the / first)", async () => {
    await ready();
    await sendText(" /compact");
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: " /compact" }]);
    expect(compact).not.toHaveBeenCalled();
  });

  test("Claude: any other /command (/clear, /model opus, after a space or a newline) sends nothing, keeps the text and says so; Rust's #216 rule", async () => {
    await claudeChat();
    for (const text of ["/clear", "/model opus", " /model opus", "\n/clear", "/add-dir ../x", "\u00a0/model opus", "\ufeff/model opus", "\u200b/add-dir x", "\u2060/clear", "/model\ufeffopus", "/1st"]) {
      await type(text);
      await key(box(), { key: "Enter" });
      expect(hint().textContent, text).toBe(T.notice.slash_claude);
      expect(box().value).toBe(text);
      await type(`${text}!`); // a change clears the line
      expect(hint().className).toBe("hint sr");
    }
    await type("/clear");
    await click($("button.send"));
    expect(hint().textContent).toBe(T.notice.slash_claude);
    await type("/compact notes");
    await key(box(), { key: "Enter" });
    expect(hint().textContent).toBe(T.notice.compact_args); // /compact keeps its own line
    expect(tauri.count("chat_send")).toBe(0);
    expect(compact).not.toHaveBeenCalled();
  });

  test("Claude: /usr/bin/x, a second slash, a slash and a space, or a command later in the text go out as a normal message", async () => {
    await claudeChat();
    const texts = ["/usr/bin/x", "//", "/ hi", "see /clear"];
    for (const text of texts) {
      await sendText(text);
      await tauri.resolve("chat_send", "ok"); // the reply ends, so the box is ready for the next one
    }
    expect(sentTexts()).toEqual(texts);
    expect(hint().textContent).not.toBe(T.notice.slash_claude);
  });

  test("Codex: /clear and /model opus are normal messages (the rule is Claude's only)", async () => {
    await ready();
    await sendText("/clear");
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "/clear" }]);
  });

  test("Claude: a path is a normal message", async () => {
    await claudeChat();
    await sendText("/usr/bin/env ls");
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "/usr/bin/env ls" }]);
  });
});

// the page loaded again while a saved chat was answering: Rust refuses the open until the reply ends
test("still_answering on open: says why and offers Try again", () => {
  expect(errorCopy("still_answering", true)).toEqual({ title: T.error.openTitle, body: T.error.stillAnswering, action: "start", label: T.error.retry });
});

// Security L1 (#322): after the page loaded again, the running turn's Stop is in this box
describe("still_answering: Stop", () => {
  const stopButton = () => [...host.querySelectorAll<HTMLButtonElement>(".err button")].find((b) => b.textContent === T.error.stop) ?? null;
  const saved = { chat: "c", loaded: false, lastTurn: 1, turns: [{ status: "interrupted", items: [{ kind: "user", text: "Seed" }, { kind: "answer", text: "Half an answer" }] }] };
  async function refused() {
    tauri = fakeTauri();
    host = document.createElement("div");
    document.body.append(host);
    root = createRoot(host);
    mounted = true;
    await act(async () => root.render(<App api={tauri.api} opening="A saved chat" />));
    await tauri.reject("chat_start", "still_answering");
  }

  test("click: stops without naming a turn, then opens the chat with its messages, also when the turn ends a moment later", async () => {
    await refused();
    expect(stopButton()!.className).toBe("act quiet label");
    vi.useFakeTimers();
    try {
      await click(stopButton());
      expect(tauri.calls.filter(([c]) => c === "chat_stop")).toEqual([["chat_stop", undefined]]);
      expect(tauri.count("chat_start")).toBe(1); // not before the stop worked
      await tauri.resolve("chat_stop");
      await tauri.reject("chat_start", "still_answering"); // the stopped turn has not ended yet
      expect(alerts()).toEqual([]);
      await act(async () => vi.advanceTimersByTime(250));
      await tauri.resolve("chat_start", saved);
    } finally {
      vi.useRealTimers();
    }
    expect(answers()).toEqual(["Codex: Half an answer"]);
    expect(alerts()).toEqual([]);
  });

  test("a turn that never ends: the box comes back with both buttons", async () => {
    await refused();
    vi.useFakeTimers();
    try {
      await click(stopButton());
      await tauri.resolve("chat_stop");
      await act(async () => vi.advanceTimersByTime(10_000));
      await tauri.reject("chat_start", "still_answering");
    } finally {
      vi.useRealTimers();
    }
    expect($(".err p")!.textContent).toBe(T.error.stillAnswering);
    expect(stopButton()).not.toBeNull();
  });

  test("stop fails: an error box with Try again, never an empty chat, and the chat is not opened", async () => {
    await refused();
    await click(stopButton());
    await tauri.reject("chat_stop", "not_open");
    expect($(".err h2")!.textContent).toBe(T.error.openTitle);
    expect($(".err p")!.textContent).toBe(T.error.openAgain);
    expect($(".err button")!.textContent).toBe(T.error.retry);
    expect(tauri.count("chat_start")).toBe(1);
    expect($("main")!.textContent).not.toContain(T.emptyTitle);
  });

  test("stop fails: focus goes from the Stop that is gone to Try again, and is not taken from another button", async () => {
    await refused();
    stopButton()!.focus();
    await click(stopButton());
    await tauri.reject("chat_stop", "not_open");
    expect(document.activeElement).toBe($(".err button"));

    await act(async () => root.unmount());
    host.remove();
    await refused();
    const other = document.body.appendChild(document.createElement("button"));
    await click(stopButton());
    other.focus();
    await tauri.reject("chat_stop", "not_open");
    expect(document.activeElement).toBe(other);
    other.remove();
  });

  test.each(["while Stop is running", "while the open waits to be tried again"])("the page closes %s: the chat is not opened again", async (when) => {
    await refused();
    vi.useFakeTimers();
    try {
      await click(stopButton());
      if (when === "while Stop is running") await act(async () => window.dispatchEvent(new Event("pagehide")));
      await tauri.resolve("chat_stop");
      if (when !== "while Stop is running") {
        await tauri.reject("chat_start", "still_answering");
        await act(async () => window.dispatchEvent(new Event("pagehide")));
      }
      const before = tauri.count("chat_start");
      await act(async () => vi.advanceTimersByTime(250));
      expect(tauri.count("chat_start")).toBe(before);
      expect(before).toBe(when === "while Stop is running" ? 1 : 2);
    } finally {
      vi.useRealTimers();
    }
  });

  test("no Stop on other open errors", async () => {
    await refused();
    await click($(".err button"));
    await tauri.reject("chat_start", "timeout");
    expect(stopButton()).toBeNull();
  });
});
