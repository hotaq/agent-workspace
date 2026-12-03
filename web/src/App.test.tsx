// Web tests for the chat screen with a fake Tauri invoke/listen (never real Codex).
// One test per row and edge of the state machine in docs/stories/S4-chat-screen.md.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { readFileSync, readdirSync } from "node:fs";
import { App } from "./App.tsx";
import { type Api, type Seg, type BoxState, PIECE, emptyBox, putBack, edited, queueLines, waitingText, startingText, restartingText, errorCopy, paragraphs, addPiece, applyParts, answerParts, answerText, joinBack } from "./chat.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void; turn?: number; args?: Record<string, unknown> };

/** A fake of the two Tauri calls: every invoke waits until the test settles it.
 *  Like Rust, each chat_send gets the next turn number; its result, its error and its pieces carry it. */
function fakeTauri() {
  const calls: [string, unknown][] = [];
  const pending: Record<string, Pending[]> = {};
  const listened: string[] = [];
  let onPiece: ((e: { payload: unknown }) => void) | null = null;
  let turns = 0;
  const api: Api = {
    invoke: <T,>(cmd: string, args?: Record<string, unknown>) => {
      calls.push([cmd, args]);
      const turn = cmd === "chat_send" ? ++turns : undefined;
      return new Promise<T>((resolve, reject) => (pending[cmd] ??= []).push({ resolve: resolve as (v: unknown) => void, reject, turn, args }));
    },
    listen: async (event, handler) => {
      listened.push(event);
      if (event === PIECE) onPiece = handler as (e: { payload: unknown }) => void;
      return () => (onPiece = null);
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
    reject: (cmd: string, kind: string, at = 0) => settle(cmd, "reject", { kind, message: `SECRET english text for ${kind}` }, at),
    /** A piece of the last chat_send, or of the given turn */
    piece: async (item: string, text: string, turn = turns) => act(async () => onPiece?.({ payload: { turn, item, text } })),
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
/** Each answer as read, without the copy button and its status line */
const answers = () =>
  [...host.querySelectorAll(".codex")].map((c) => {
    const copy = c.cloneNode(true) as Element;
    copy.querySelectorAll("button.copy, .copy + [role=status], button.code-copy, .code-copy + [role=status]").forEach((e) => e.remove());
    return copy.textContent;
  });
const alerts = () => [...host.querySelectorAll('[role="alert"]')];

async function mount() {
  tauri = fakeTauri();
  host = document.createElement("div");
  document.body.append(host);
  root = createRoot(host);
  mounted = true;
  await act(async () => root.render(<App api={tauri.api} />));
}
async function ready() {
  await mount();
  await tauri.resolve("chat_start");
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
  test("starting: listens for pieces first, then chat_start; the box waits", async () => {
    await mount();
    expect(tauri.listened).toEqual([PIECE]); // only pieces: done/error repeat the chat_send promise
    expect(tauri.calls).toEqual([["chat_start", undefined]]);
    expect(status()).toBe("Codex · กำลังเปิด");
    expect($("main h2")!.textContent).toBe("กำลังเปิด Codex");
    expect(box().disabled).toBe(true);
    expect(box().placeholder).toBe("รอ Codex เปิดเสร็จ");
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(true);
  });

  test("ready and empty: the empty screen, focus in the box", async () => {
    await ready();
    expect(status()).toBe("Codex · พร้อม");
    expect($("main h2")!.textContent).toBe("ถาม Codex ได้เลย");
    expect($("main")!.textContent).toContain("ยังรันคำสั่งหรือแก้ไฟล์ในเครื่องไม่ได้");
    expect(document.activeElement).toBe(box());
    expect(box().placeholder).toBe("ถาม Codex");
    expect($("button.send")!.getAttribute("aria-label")).toBe("ส่ง (Enter)");
  });

  test.each([
    ["not_installed", "ไม่พบ Codex ในเครื่องนี้", "ลองเปิด Codex อีกครั้ง"],
    ["not_signed_in", "Codex ยังไม่ได้ลงชื่อเข้าใช้", "ลองเปิด Codex อีกครั้ง"],
    ["wrong_version", "แอปยังไม่รองรับ Codex เวอร์ชันที่ติดตั้งอยู่", "ลองเปิด Codex อีกครั้ง"],
    ["rpc", "เกิดข้อผิดพลาดระหว่างคุยกับ Codex", "เปิด Codex ใหม่"],
    ["something_new", "เกิดข้อผิดพลาดระหว่างคุยกับ Codex", "เปิด Codex ใหม่"],
  ])("start error %s: Thai copy, focus on the action, which starts again", async (kind, title, label) => {
    await mount();
    await tauri.reject("chat_start", kind);
    expect(status()).toBe("Codex · เปิดไม่ได้");
    expect(alerts()).toHaveLength(1);
    expect(alerts()[0].querySelector("h2")!.textContent).toBe(title);
    expect(host.textContent).not.toContain("SECRET");
    expect(box().disabled).toBe(true);
    expect(box().placeholder).toBe("ส่งได้เมื่อเปิด Codex สำเร็จ");
    const action = alerts()[0].querySelector("button")!;
    expect(action.textContent).toBe(label);
    expect(document.activeElement).toBe(action);
    await click(action);
    await click(action); // the second press does nothing while starting
    expect(tauri.count("chat_start")).toBe(2);
    expect(status()).toBe("Codex · กำลังเปิด");
    await tauri.resolve("chat_start");
    expect(alerts()).toHaveLength(0);
    expect(document.activeElement).toBe(box());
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
    expect($(".you")!.textContent).toBe("คุณ: สวัสดี\nบรรทัดสอง");
    expect(status()).toBe("Codex · กำลังทำงาน");
    expect($(".wait")!.textContent).toBe("กำลังรอคำตอบ · 0 วิ");
    await act(async () => vi.advanceTimersByTime(3000));
    expect($(".wait")!.textContent).toBe("กำลังรอคำตอบ · 3 วิ");
    expect($("button.send")).toBeNull();
    expect($("button.stop")!.getAttribute("aria-label")).toBe("หยุด (Esc)");
    expect($(".hint")!.textContent).toBe("Esc หยุด · Enter แทรก · Tab ต่อคิว");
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
    expect(status()).toBe("Codex · พร้อม");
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
    expect($(".you")!.textContent).toBe("คุณ: <b>me</b> **plain**");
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
    expect($(".after")!.textContent).toBe("หยุดแล้ว คำตอบที่ได้มาแล้วยังอยู่");
    expect($(".codex p")!.textContent).toBe("1 2 3");
    expect(alerts()).toHaveLength(0); // stopped is not an error
    expect(status()).toBe("Codex · พร้อม");
    expect(document.activeElement).toBe(box()); // focus was on Stop, which is gone
  });

  test("Esc anywhere stops; stopped before any piece shows only หยุดแล้ว", async () => {
    await ready();
    await sendText("q");
    await key(document.body, { key: "Escape" });
    expect(tauri.count("chat_stop")).toBe(1);
    await tauri.reject("chat_send", "stopped");
    expect(answers()).toEqual(["Codex: หยุดแล้ว"]);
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
    expect(status()).toBe("Codex · กำลังทำงาน");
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
    expect($(".hint")!.textContent).toBe("Codex ยังตอบรอบก่อนอยู่ ส่งได้เมื่อตอบเสร็จ");
    expect($(".hint")!.className).toBe("hint"); // a warning: shown, not screen-reader only
    expect(alerts()).toHaveLength(0);
  });

  test("text over 64 KB: Send off, hint, Enter does not send", async () => {
    await ready();
    await type("ก".repeat(21846)); // 3 bytes each: 65,538 bytes
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(true);
    expect($(".hint")!.textContent).toBe("ข้อความยาวเกินไป ลองตัดให้สั้นลง");
    expect($(".hint")!.className).toBe("hint"); // a warning: shown
    await key(box(), { key: "Enter" });
    expect(tauri.count("chat_send")).toBe(0);
    await type("ก".repeat(21845)); // 65,535 bytes: fine
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(false);
    expect($(".hint")!.textContent).toBe("Enter ส่ง · Shift+Enter ขึ้นบรรทัดใหม่");
    expect($(".hint")!.className).toBe("hint sr"); // key hint: screen readers only
  });

  test("text_too_long from Rust (backup): error in the turn, no action, text back in the box", async () => {
    await ready();
    await sendText("long");
    await tauri.reject("chat_send", "text_too_long");
    expect(alerts()[0].querySelector("h2")!.textContent).toBe("ข้อความยาวเกินไป");
    expect(alerts()[0].querySelector("button")).toBeNull();
    expect(box().value).toBe("long");
  });
});

describe("turn errors", () => {
  test.each([
    ["process_died", "Codex ปิดตัวไปก่อนตอบเสร็จ", "เปิด Codex ใหม่", "chat_start"],
    ["closed", "Codex ปิดตัวไปก่อนตอบเสร็จ", "เปิด Codex ใหม่", "chat_start"],
    ["timeout", "Codex ไม่ตอบภายใน 2 นาที", "ส่งข้อความเดิมอีกครั้ง", "chat_send"],
    ["turn_failed", "Codex ตอบรอบนี้ไม่สำเร็จ", "ส่งข้อความเดิมอีกครั้ง", "chat_send"],
    ["not_started", "เกิดข้อผิดพลาดระหว่างคุยกับ Codex", "เปิด Codex ใหม่", "chat_start"],
    ["protocol", "เกิดข้อผิดพลาดระหว่างคุยกับ Codex", "เปิด Codex ใหม่", "chat_start"],
    ["unsafe", "เกิดข้อผิดพลาดระหว่างคุยกับ Codex", "เปิด Codex ใหม่", "chat_start"],
    ["internal", "เกิดข้อผิดพลาดระหว่างคุยกับ Codex", "เปิด Codex ใหม่", "chat_start"],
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
    expect(status()).toBe("Codex · พร้อม");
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
      expect(status()).toBe("Codex · กำลังเปิด");
      expect(host.querySelectorAll(".you")).toHaveLength(1); // the transcript stays
      await tauri.resolve("chat_start");
      expect(status()).toBe("Codex · พร้อม");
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
    expect($(".jump")!.textContent).toBe("↓ ไปคำตอบล่าสุด");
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
    expect(waitingText(0)).toBe("กำลังรอคำตอบ · 0 วิ");
    expect(waitingText(59_999)).toBe("กำลังรอคำตอบ · 59 วิ");
    expect(waitingText(65_000)).toBe("กำลังรอคำตอบ · 1 นาที 5 วิ");
    expect(startingText(3_400)).toBe("พิมพ์ได้เมื่อเปิดเสร็จ · 3 วิ");
    expect(startingText(61_000)).toBe("พิมพ์ได้เมื่อเปิดเสร็จ · 1 นาที 1 วิ");
    expect(restartingText(3_400)).toBe("กำลังเปิด Codex ใหม่ · 3 วิ");
  });

  test("paragraphs split on blank lines and keep single line breaks", () => {
    expect(paragraphs("a\nb\n\nc\n \n\nd")).toEqual(["a\nb", "c", "d"]);
  });

  test("stopped and busy are not error copy; closed reads as process_died", () => {
    expect(errorCopy("closed")).toBe(errorCopy("process_died"));
    expect(errorCopy("toString").title).toBe("เกิดข้อผิดพลาดระหว่างคุยกับ Codex");
  });

  test("colors, fonts and sizes live only in tokens.css (a theme changes one file)", () => {
    const read = (f: string) => readFileSync(new URL(f, import.meta.url), "utf8");
    for (const f of ["./app.css", "./App.tsx"]) {
      const src = read(f);
      expect(src, f).not.toMatch(/#[0-9a-fA-F]{3,8}\b|rgba?\(|hsla?\(/);
      expect(src, f).not.toMatch(/Noto|Oswald|Plex|system-ui|sans-serif/);
    }
    expect(read("./App.tsx")).not.toMatch(/dangerouslySetInnerHTML|innerHTML|outerHTML|insertAdjacentHTML/);
    expect(read("./tokens.css")).toMatch(/--font-text: "Noto Sans Thai", system-ui, sans-serif;/);
    expect(read("./tokens.css")).toMatch(/--font-display: "Oswald", "Noto Sans Thai Title", "Noto Sans Thai", sans-serif;/);
    expect(read("./tokens.css")).toMatch(/--font-label: "Oswald", "Noto Sans Thai Label", "Noto Sans Thai", sans-serif;/);
  });

  test("buttons that cannot be pressed look it; Stop is a soft square in a white circle (theme-gray)", () => {
    const read = (f: string) => readFileSync(new URL(f, import.meta.url), "utf8");
    const css = read("./app.css");
    const rule = (sel: string) => css.match(new RegExp(sel.replaceAll(".", "\\.") + "\\s*\\{([^}]*)\\}"))?.[1];
    expect(rule(".act:disabled"), ".act:disabled").toMatch(/background: transparent;.*color: var\(--ink-2\);.*box-shadow: inset 0 0 0 1px var\(--edge\)/);
    expect(rule(".send:disabled"), ".send:disabled").toMatch(/background: var\(--soft\);.*color: var\(--ink-2\);/);
    expect(rule(".btn")).toMatch(/width: var\(--round\);.*height: var\(--round\);.*border-radius: var\(--r-round\);/);
    expect(read("./App.tsx")).toMatch(/<rect x="5" y="5" width="8" height="8" rx="1.5"/);
    expect(css).toContain("@media (prefers-reduced-motion: reduce) { .spin::after { animation: none; } }"); // the one motion stops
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
    expect(status()).toBe("Codex · พร้อม"); // not stuck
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
    expect(status()).toBe("Codex · พร้อม");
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
    expect(status()).toBe("Codex · กำลังเปิด");
    expect(tauri.count("chat_start")).toBe(2);
    await tauri.resolve("chat_start");
    expect(tauri.count("chat_send")).toBe(3);
    expect(tauri.calls.at(-1)).toEqual(["chat_send", { text: "hello" }]);
    expect(status()).toBe("Codex · กำลังทำงาน");
    await tauri.resolve("chat_send", "hi");
    expect(host.querySelectorAll(".you")).toHaveLength(2); // the failed turn and the one that worked
    expect(answers().at(-1)).toBe("Codex: hi");    const notes = [...host.querySelectorAll(".note")];
    expect(notes.map((n) => n.textContent)).toEqual(["เปิด Codex ใหม่แล้ว Codex จะจำบทสนทนาก่อนหน้านี้ไม่ได้"]); // UX/UI: one line, before the resent turn, stays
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
    expect(status()).toBe("Codex · เปิดไม่ได้");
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
    const m = read("./app.css").match(new RegExp("(?:^|\\n|\\}\\s*)" + sel.replace(/[.*+?^${}()|[\]\\]/g, "\\$&") + "\\s*\\{([^}]*)\\}"));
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

  test("4: one row: text box and button together; the hint under the box; ถึง Codex is a screen reader label", async () => {
    await ready();
    const inBox = [...$(".box")!.children].map((e) => e.tagName + "." + e.className);
    expect(inBox).toEqual(["LABEL.sr", "TEXTAREA.", "BUTTON.btn send"]);
    const label = $<HTMLLabelElement>(".box label")!;
    expect(label.textContent).toBe("ถึง Codex");
    expect(label.htmlFor).toBe(box().id);
    const hint = $(".box")!.nextElementSibling!;
    expect(hint.className).toBe("hint sr"); // theme-gray: key hints are for screen readers; the button title shows them
    expect(hint.textContent).toBe("Enter ส่ง · Shift+Enter ขึ้นบรรทัดใหม่");
    expect(box().getAttribute("aria-describedby")).toBe(hint.id);
    expect(host.querySelector(".row")).toBeNull();
    await sendText("q");
    expect([...$(".box")!.children].map((e) => e.className).slice(-2)).toEqual(["spin", "btn stop"]);
    expect($(".spin")!.getAttribute("aria-hidden")).toBe("true"); // the header status says กำลังตอบ
    expect($(".box")!.nextElementSibling!.textContent).toBe("Esc หยุด · Enter แทรก · Tab ต่อคิว");
  });

  test("5: empty and starting sit just above the text box; one title size at every width", () => {
    expect(rule(".col.blank")).toMatch(/justify-content: flex-end;/);
    expect(rule(".blank > h2")).toMatch(/var\(--title-size\)/);
  });

  test("6: the new empty-view copy", async () => {
    await ready();
    expect([...host.querySelectorAll(".blank > p")].map((p) => p.textContent)).toEqual([
      "Codex ตอบเป็นข้อความเท่านั้น ยังรันคำสั่งหรือแก้ไฟล์ในเครื่องไม่ได้",
      "แชตนี้ไม่ถูกบันทึก ปิดแอปแล้วจะหายไป · ข้อความแรกอาจรอนานกว่าปกติ",
    ]);
  });

  test("7: a text box you cannot type in looks it (starting, start error), not while ready or working", async () => {
    await mount();
    expect($(".box")!.className).toBe("box off");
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
    expect(read("./tokens.css")).toMatch(/--status-mark: 8px;/);
  });

  test("9: starting counts seconds like waiting, and starts from 0 again on each start", async () => {
    await mount();
    const line = () => $(".blank > p")!.textContent;
    expect(line()).toBe("พิมพ์ได้เมื่อเปิดเสร็จ · 0 วิ");
    await act(async () => vi.advanceTimersByTime(3000));
    expect(line()).toBe("พิมพ์ได้เมื่อเปิดเสร็จ · 3 วิ");
    await tauri.reject("chat_start", "not_installed");
    await act(async () => vi.advanceTimersByTime(5000));
    await click(alerts()[0].querySelector("button"));
    expect(line()).toBe("พิมพ์ได้เมื่อเปิดเสร็จ · 0 วิ");
    await act(async () => vi.advanceTimersByTime(65_000));
    expect(line()).toBe("พิมพ์ได้เมื่อเปิดเสร็จ · 1 นาที 5 วิ");
  });

  test("9: starting again in a chat (after process_died) counts seconds under the transcript", async () => {
    await ready();
    await sendText("q");
    await tauri.reject("chat_send", "process_died");
    expect($(".starting")).toBeNull();
    await click(alerts()[0].querySelector("button"));
    expect($(".starting")!.textContent).toBe("กำลังเปิด Codex ใหม่ · 0 วิ"); // no title in the chat, so the line says it (S5 note)
    await act(async () => vi.advanceTimersByTime(3000));
    expect($(".starting")!.textContent).toBe("กำลังเปิด Codex ใหม่ · 3 วิ");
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
    const [a1, a2] = [...host.querySelectorAll(".codex")];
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
    place(q1, a1, -400, 470); // the first answer's copy button reaches the bar: nothing sticks
    place(q2, a2, 130, 200);
    rect(a1.querySelector("button.copy")!, 68, 32);
    await scroll();
    expect(ask()).toBeNull();
    place(q1, a1, -450, 470); // the second question is under the bar: nothing sticks, so it is never covered
    place(q2, a2, 70, 200);
    rect(a1.querySelector("button.copy")!, 18, 32); // the copy button is above the view now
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
    rect($(".codex")!, -370, 500); // the answer ends at 130, below the bar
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
    rect($(".codex")!, -370, 600); // the answer ends at 230, below the bar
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
    await tauri.reject("chat_send", "process_died");
    await click($(".act"));
    await tauri.reject("chat_start", "not_installed");
    rect($("main")!, 50, 400);
    rect($(".you")!, -400, 30);
    rect($(".codex")!, -370, 500);
    const action = alerts().at(-1)!.querySelector("button")!;
    expect(action.closest(".codex")).toBeNull(); // the start error sits after the turns, not in an answer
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
    rect($(".codex")!, -470, 900);
    await tauri.piece("m1", "long answer"); // pinned to the bottom: the question went out of view
    expect($(".ask")!.textContent).toBe("a question");
    rect($(".you")!, 60, 30);
    await act(async () => window.dispatchEvent(new Event("resize")));
    expect($(".ask")).toBeNull();
    expect(rule(".ask")).toMatch(/position: absolute;.*top: 100%;/); // over the text: it never pushes the text down
    expect(rule(".ask p")).toMatch(/white-space: nowrap;.*overflow: hidden;.*text-overflow: ellipsis;/);
    expect(rule("header")).toMatch(/position: relative;/);
  });

  describe("11: copy", () => {
    let writeText: ReturnType<typeof vi.fn>;
    beforeEach(() => {
      writeText = vi.fn(() => Promise.resolve());
      Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText } });
    });
    const copies = () => [...host.querySelectorAll<HTMLButtonElement>(".codex button.copy")];

    test("not while waiting or streaming; under each finished answer; copies the whole answer", async () => {
      await ready();
      await sendText("q");
      expect(copies()).toHaveLength(0);
      await tauri.piece("m1", "Hello");
      expect(copies()).toHaveLength(0);
      await tauri.resolve("chat_send", "Hello\n\nworld");
      await sendText("q2");
      await tauri.resolve("chat_send", "second");
      expect(copies().map((b) => b.textContent)).toEqual(["คัดลอก", "คัดลอก"]);
      await click(copies()[0]);
      expect(writeText).toHaveBeenCalledWith("Hello\n\nworld");
      expect(copies()[0].textContent).toBe("คัดลอกแล้ว");
      expect(copies()[1].textContent).toBe("คัดลอก");
      expect($(".codex .sr[role=status]")!.textContent).toBe("คัดลอกแล้ว");
      expect(tauri.calls.filter(([c]) => !["chat_start", "chat_send"].includes(c))).toEqual([]); // no Tauri command
    });

    test("the label goes back after 2 s; a refused copy says so", async () => {
      vi.useFakeTimers({ toFake: ["setInterval", "clearInterval", "setTimeout", "clearTimeout", "Date"] });
      await ready();
      await sendText("q");
      await tauri.resolve("chat_send", "answer");
      await click(copies()[0]);
      await act(async () => vi.advanceTimersByTime(2000));
      expect(copies()[0].textContent).toBe("คัดลอก");
      await click(copies()[0]); // copied again 1.8 s after the first: the label stays 2 s after the last copy
      await act(async () => vi.advanceTimersByTime(1800));
      await click(copies()[0]);
      await act(async () => vi.advanceTimersByTime(1900));
      expect(copies()[0].textContent).toBe("คัดลอกแล้ว");
      await act(async () => vi.advanceTimersByTime(100));
      expect(copies()[0].textContent).toBe("คัดลอก");
      writeText.mockImplementationOnce(() => Promise.reject(new Error("denied")));
      await click(copies()[0]);
      expect(copies()[0].textContent).toBe("คัดลอกไม่ได้");
    });

    test("a stopped answer with text can be copied; a stop with no text, an error or busy has no copy", async () => {
      await ready();
      await sendText("a");
      await tauri.piece("m1", "part");
      await key(document.body, { key: "Escape" });
      await tauri.reject("chat_send", "stopped");
      expect(copies()).toHaveLength(1);
      await sendText("b");
      await key(document.body, { key: "Escape" });
      await tauri.reject("chat_send", "stopped");
      await sendText("c");
      await tauri.piece("m1", "partial");
      await tauri.reject("chat_send", "turn_failed");
      expect(copies()).toHaveLength(1);
    });
  });

  test("12: your message block is a soft block through tokens (theme-gray: the box gray)", () => {
    expect(rule(".you")).toMatch(/background: var\(--you-bg\);.*color: var\(--you-ink\);/);
    const tokens = read("./tokens.css");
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
    expect(box().placeholder).toBe("ถาม Codex · Enter แทรก");
    expect([...$(".box")!.children].map((e) => e.className).slice(-2)).toEqual(["spin", "btn stop"]);
    expect($(".hint")!.className).toBe("hint sr");
    await type("shorter please");
    expect([...$(".box")!.children].map((e) => e.className).slice(-2)).toEqual(["btn stop soft", "btn steer-btn"]);
    const b = $<HTMLButtonElement>(".steer-btn")!;
    expect(b.getAttribute("aria-label")).toBe("แทรกเข้าไปในคำตอบนี้ (Enter)");
    expect(b.title).toBe("แทรกเข้าไปในคำตอบนี้ (Enter) · Tab ต่อคิว");
    expect(b.querySelector("svg path")!.getAttribute("d")).toBe("M5 3v6.5a2.5 2.5 0 0 0 2.5 2.5H14M10.5 8.5L14 12l-3.5 3.5");
    expect($(".hint")!.className).toBe("hint"); // shown, not screen-reader only
    expect($(".hint")!.textContent).toBe("Enter แทรกเข้าไปในคำตอบนี้ · Tab ต่อคิวไว้ส่งทีหลัง");
    expect($(".hint .key")!.textContent).toBe("Tab");
    await type("   ");
    expect($(".spin")).not.toBeNull(); // only spaces is an empty box
  });

  test("Enter steers: chat_steer, box cleared, the block sits where the answer was; the answer goes on below it", async () => {
    await working();
    await sendText("shorter please");
    expect(tauri.calls.at(-1)).toEqual(["chat_steer", { text: "shorter please", turn: 1 }]);
    expect(tauri.count("chat_send")).toBe(1);
    expect(box().value).toBe("");
    expect(steers()).toEqual(["แทรกระหว่างตอบคุณแทรก: shorter please"]);
    expect($(".steer")!.hasAttribute("data-pending")).toBe(true);
    await tauri.piece("m1", " still part one"); // the old message goes on above the block
    await tauri.resolve("chat_steer", { turn: 1 });
    expect($(".steer")!.hasAttribute("data-pending")).toBe(false);
    await tauri.piece("m2", "Short.");
    const order = [...$(".codex")!.children].map((e) => e.className || e.tagName);
    expect(order.indexOf("steer")).toBeGreaterThan(0);
    expect($(".codex")!.textContent).toMatch(/Part one\. still part one.*แทรกระหว่างตอบ.*Short\./);
    expect(host.querySelectorAll(".mark")).toHaveLength(1);
    expect($(".steer + .md .mark, .steer ~ * .mark")).not.toBeNull(); // the mark is with the answer after the steer
    await tauri.resolve("chat_send", ["Part one. still part one", "Short."]);
    // done keeps the answer from before the steer (the S4 rule would have kept only "Short.")
    expect($(".codex")!.textContent).toMatch(/Part one\. still part one.*แทรกระหว่างตอบ.*Short\./);
    expect(steers()).toHaveLength(1);
    expect(tauri.count("chat_send")).toBe(1);
  });

  test("copy under the answer copies Codex's text only, not your steer", async () => {
    const writes: string[] = [];
    Object.defineProperty(navigator, "clipboard", { configurable: true, value: { writeText: async (t: string) => void writes.push(t) } });
    await working();
    await sendText("shorter please");
    await tauri.resolve("chat_steer", { turn: 1 });
    await tauri.piece("m2", "Short.");
    await tauri.resolve("chat_send", ["Part one.", "Short."]);
    await click($("button.copy"));
    expect(writes).toEqual(["Part one.\n\nShort."]);
  });

  test("a steer before any text: the block shows, then the answer under it with the mark", async () => {
    await working("");
    await sendText("in Thai");
    expect($(".wait")).not.toBeNull(); // still waiting for the first piece
    expect(steers()).toHaveLength(1);
    await tauri.resolve("chat_steer", { turn: 1 });
    await tauri.piece("m2", "ตอบ");
    expect($(".wait")).toBeNull();
    expect($(".codex")!.textContent).toMatch(/แทรกระหว่างตอบ.*ตอบ/);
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
    expect(strip()!.getAttribute("aria-label")).toBe("ข้อความที่รอส่ง");
    expect(stripText()).toBe("รอส่ง · next question");
    expect($(".q-edit")!.getAttribute("aria-label")).toBe("แก้ข้อความที่รอส่ง: next question");
    expect($(".q-edit")!.title).toBe("คลิกเพื่อแก้");
    expect(status()).toBe("Codex · กำลังทำงาน · ต่อคิวแล้ว");
    expect($("header .status .sr")!.textContent).toBe(" · ต่อคิวแล้ว");
    // empty box: Tab moves focus as usual (no trap)
    expect((await key(box(), { key: "Tab" })).defaultPrevented).toBe(false);
    await type("and this");
    expect((await key(box(), { key: "Tab", shiftKey: true })).defaultPrevented).toBe(false); // Shift+Tab never queues
    expect((await key(box(), { key: "Tab", isComposing: true })).defaultPrevented).toBe(false);
    expect((await key(box(), { key: "Tab", keyCode: 229 })).defaultPrevented).toBe(false);
    expect(box().value).toBe("and this");
    await key(box(), { key: "Tab" });
    expect(stripText()).toBe("รอส่ง · next question\nand this");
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
    expect(buttons[1].getAttribute("aria-label")).toBe("แทรกเข้าไปในคำตอบนี้ (Enter)");
    expect(buttons[1].title).toBe("แทรกเข้าไปในคำตอบนี้ (Enter)");
    expect(buttons[2].getAttribute("aria-label")).toBe("ลบข้อความที่รอส่ง");
    expect(buttons.every((b) => b.type === "button")).toBe(true);
  });

  test("done: the queued message is sent by itself as the next turn and the strip goes away", async () => {
    await working();
    await type("next question");
    await key(box(), { key: "Tab" });
    await tauri.resolve("chat_send", "Part one.");
    expect(tauri.calls.filter(([c]) => c === "chat_send").map(([, a]) => a)).toEqual([{ text: "q" }, { text: "next question" }]);
    expect(strip()).toBeNull();
    expect([...host.querySelectorAll(".you[data-turn]")].map((e) => e.textContent)).toEqual(["คุณ: q", "คุณ: next question"]);
    expect(status()).toBe("Codex · กำลังทำงาน");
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
      expect(box().value).toBe("queued text\n\ntyped after");
      expect($(".hint")!.className).toBe("hint");
      expect($(".hint")!.textContent).toBe("ข้อความที่รอส่งกลับมาอยู่ในกล่องแล้ว");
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
    expect(stripText()).toBe("รอส่ง · too late\nqueued");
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
    expect($(".hint")!.textContent).toBe("ข้อความที่รอส่งกลับมาอยู่ในกล่องแล้ว");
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
      expect($(".hint")!.textContent).toBe("แทรกไม่ได้ ข้อความกลับมาอยู่ในกล่องแล้ว");
      expect(stripText()).toBe("รอส่ง · draft"); // the queue is untouched
      expect(status()).toBe("Codex · กำลังทำงาน");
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
    expect(steers()).toEqual(["แทรกระหว่างตอบคุณแทรก: one", "แทรกระหว่างตอบคุณแทรก: two"]);
    expect($(".codex")!.textContent).toMatch(/Part one\..*one.*two.*Both\./);
  });

  test("busy for a queued send: the strip keeps waiting, the box keeps what you typed", async () => {
    await working();
    await type("queued");
    await key(box(), { key: "Tab" });
    await tauri.resolve("chat_send", "Part one.");
    await type("typed");
    await tauri.reject("chat_send", "busy");
    expect(stripText()).toBe("รอส่ง · queued");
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
    expect($(".hint")!.textContent).toBe("ข้อความที่รอส่งกลับมาอยู่ในกล่องแล้ว");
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
    expect(stripText()).toBe("รอส่ง · queued");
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
    expect(status()).toBe("Codex · พร้อม");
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
    expect(status()).toBe("Codex · กำลังทำงาน");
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
    expect(stripText()).toBe("รอส่ง · queue A\nqueue B");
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
    expect(stripText()).toBe("รอส่ง · queue A");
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

  test("every order of events in 2–3 turns (seeded): put-back text by (turn, order sent), nothing lost, nothing sent by itself", async () => {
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
      }));
      const why = `seed ${20261203 + run}: ${JSON.stringify(plans)}`;
      if (run > 0) {
        await act(async () => root.unmount());
        host.remove();
      }
      await ready();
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
      const stripNow = () => (strip() ? tokens($(".q-edit")!.textContent!.replace("รอส่ง · ", "")) : []);
      const userSent = new Set<string>(); // tokens you sent yourself (not by the app)
      const busySends = new Set<number>(); // chat_send calls (by index) that got busy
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
        if (status() === "Codex · พร้อม") {
          // you send turn i; what came back into the box goes with it (your choice, so it is yours)
          const before = box().value;
          tokens(before).forEach((t) => userSent.add(t)); // now part of turn i's message
          mark(`${before}\nU${i}`, i, 0);
          await type(before === "" ? `U${i}` : `${before}\n\nU${i}`);
          await key(box(), { key: "Enter" });
        }
        if (status() !== "Codex · กำลังทำงาน") continue;
        await tauri.piece("m1", "x");
        if (p.queue && box().value === "") {
          mark(`Q${i}`, i, 2);
          await type(`Q${i}`);
          await key(box(), { key: "Tab" });
        }
        if (p.strip && strip() && !$<HTMLButtonElement>(".q-act")!.disabled) {
          const text = $(".q-edit")!.textContent!.replace("รอส่ง · ", "");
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
        } else await tauri.reject("chat_send", p.end);
        await deliverAfter(i);
      }
      for (const x of later.filter((x) => x.after >= N)) await settleSteer(x.text, x.result);
      for (const x of tauri.pending.chat_steer?.map((p) => p.args?.text as string) ?? []) await settleSteer(x, "not_running");
      if (box().value !== "") await type(`${box().value}\n\nD`); // a draft typed at the end, after what came back
      for (let guard = 0; status() === "Codex · กำลังทำงาน" && guard < 5; guard++) await tauri.resolve("chat_send", "z");
      // the rules
      const boxTokens = box().value.split(/\n+/).filter(Boolean);
      const stripTokens = strip() ? $(".q-edit")!.textContent!.replace("รอส่ง · ", "").split(/\n+/).filter(Boolean) : [];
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
    expect($(".codex")!.textContent).toMatch(/before.*แทรกระหว่างตอบ.*after/);
  });

  test("an accepted steer that resolves after done moves to where Rust saw it", async () => {
    await working("");
    await sendText("shorter");
    await tauri.piece("m2", "after");
    await tauri.resolve("chat_send", ["before", "after"]);
    await tauri.resolve("chat_steer", { turn: 1, after: 1 });
    expect($(".codex")!.textContent).toMatch(/before.*แทรกระหว่างตอบ.*after/);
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
    const css = read("./app.css");
    for (const sel of [".queued", ".q-edit", ".q-act", ".q-x", ".steer", ".s-label", ".btn.steer-btn", ".stop.soft", ".key"]) expect(css).toContain(`${sel} {`);
    const s7 = css.slice(css.indexOf("/* S7"));
    // UX/UI at 345c2a6: the steer bubble lines up with its label; narrow windows cap it after the base rule
    expect(s7).toContain(".steer .you { margin: 0 0 0 auto; max-width: none; }");
    expect(s7).toContain(".q-act:disabled { color: var(--ink-2); }");
    expect(s7.lastIndexOf("@media (max-width: 560px) { .steer { max-width: var(--you-width-narrow); } }")).toBeGreaterThan(s7.indexOf(".steer {"));
    expect(s7).not.toMatch(/#[0-9a-f]{3,8}\b|rgb\(/i);
  });
});

describe("round buttons keep their size, shape and click area (S6 retro leftover)", () => {
  // happy-dom does no layout, so the styles are read from the two style sheets the app loads (main.tsx: tokens.css,
  // app.css). The check is closed: every declaration of every rule that can touch a checked element, in any state
  // (:hover, :active, :focus-visible, :disabled… all count as matching) and at every @media, is checked on its own,
  // not as a cascade result. A property not on the element's list fails by itself, so a new name (a logical
  // property, a shorthand) can never slip past: review it, then add it here with a rule for its values.
  type Rule = { sheet: string; media: string; selector: string; decls: [string, string][] };
  const read = (f: string) => readFileSync(new URL(f, import.meta.url), "utf8").replace(/\/\*[\s\S]*?\*\//g, "");
  function rules(sheet: string, css: string, media = ""): Rule[] {
    const out: Rule[] = [];
    let i = 0;
    while (i < css.length) {
      const open = css.indexOf("{", i);
      if (open < 0) break;
      const head = css.slice(i, open).trim();
      let depth = 1;
      let j = open + 1;
      for (; j < css.length && depth > 0; j++) depth += css[j] === "{" ? 1 : css[j] === "}" ? -1 : 0;
      const body = css.slice(open + 1, j - 1);
      if (head.startsWith("@media") || head.startsWith("@supports") || head.startsWith("@layer") || head.startsWith("@container")) {
        out.push(...rules(sheet, body, `${media} ${head}`.trim()));
      } else if (!head.startsWith("@")) {
        const decls = body.split(";").flatMap((d) => {
          const c = d.indexOf(":");
          return c < 0 ? [] : [[d.slice(0, c).trim().toLowerCase(), d.slice(c + 1).replace(/!important/i, "").trim()] as [string, string]];
        });
        for (const selector of head.split(/,(?![^(]*\))/)) out.push({ sheet, media, selector: selector.trim(), decls });
      }
      i = j;
    }
    return out;
  }
  const all = [...rules("tokens.css", read("./tokens.css")), ...rules("app.css", read("./app.css"))];
  /** Tokens: set only on :root in tokens.css, never under a @media or by app.css (checked below) */
  const tokens = new Map(all.filter((r) => r.sheet === "tokens.css" && r.selector === ":root" && r.media === "").flatMap((r) => r.decls.filter(([k]) => k.startsWith("--"))));
  const resolve = (v: string): string => {
    for (let n = 0; n < 10 && v.includes("var("); n++) v = v.replace(/var\((--[\w-]+)\)/g, (_, k) => tokens.get(k) ?? `?${k}`);
    return v;
  };
  const medias = ["", ...new Set(all.map((r) => r.media).filter(Boolean))];
  /** States are dropped, so a rule for any state matches; structure (:root, :first-child, :is…) stays */
  const STATES = /:(hover|active|focus|focus-visible|focus-within|disabled|enabled|checked|visited|link|target|placeholder-shown|read-only|read-write|invalid|valid)(?![\w-])/g; // whole names: :focus-visible is not :focus + -visible
  const matches = (el: Element, sel: string) => {
    const plain = sel.replace(/:not\((?:[^()]|\([^()]*\))*\)/g, "").replace(STATES, "") || "*";
    try {
      return el.matches(plain);
    } catch {
      return el.matches(plain.replace(/:[\w-]+(\((?:[^()]|\([^()]*\))*\))?/g, "") || "*"); // unknown: assume it matches
    }
  };
  type Decl = { at: string; prop: string; value: string };
  /** Every declaration that can apply to `el` (or its ::before/::after with `pseudo`) at `media` */
  const declsOf = (el: Element, media: string, pseudo = false): Decl[] =>
    all.flatMap((r) => {
      if (r.media !== "" && r.media !== media) return [];
      const [base, pe] = r.selector.split("::");
      if (pseudo !== (pe !== undefined && /^(before|after)\b/.test(pe))) return [];
      if (!pseudo && pe !== undefined) return []; // ::placeholder, ::selection…: not the box
      if (!matches(el, base)) return [];
      return r.decls.map(([prop, raw]) => ({ at: `${r.sheet} ${r.media} ${r.selector}`.replace(/\s+/g, " "), prop, value: resolve(raw) }));
    });
  const px = (v: string) => (v === "0" ? 0 : /^-?\d+(\.\d+)?px$/.test(v) ? Number.parseFloat(v) : NaN);
  /** [top, right, bottom, left] of a margin or padding shorthand */
  const sides = (v: string) => {
    const [t, r = t, b = t, l = r] = v.split(/\s+/).map(px);
    return [t, r, b, l];
  };
  type Check = (v: string) => boolean;
  const any: Check = () => true;
  const atLeast = (n: number): Check => (v) => px(v) >= n;
  const oneOf = (...xs: string[]): Check => (v) => xs.includes(v);
  /** Paint only: never changes where a box is or how big it is */
  const PAINT: Record<string, Check> = Object.fromEntries(
    ["color", "background", "background-color", "cursor", "font", "font-size", "font-weight", "font-family", "letter-spacing", "text-align", "transition", "outline", "outline-offset", "box-sizing"].map((k) => [k, any]),
  );
  const inset = (v: string) => v === "none" || v.split(/,(?![^(]*\))/).every((x) => x.includes("inset"));
  /** Problems found for `el` against its list (`allow`), at every @media; [] when all is well */
  function problems(el: Element, allow: Record<string, Check>, pseudoAllow: Record<string, Check> = {}): string[] {
    const out: string[] = [];
    if (el.getAttribute("style")) out.push(`${el.className}: inline style ${el.getAttribute("style")}`);
    for (const media of medias) {
      for (const d of declsOf(el, media)) {
        const ok = Object.hasOwn(allow, d.prop) ? allow[d.prop](d.value) : Object.hasOwn(PAINT, d.prop);
        if (!ok) out.push(`${d.at} { ${d.prop}: ${d.value} } on .${el.className}`);
      }
      for (const d of declsOf(el, media, true)) {
        if (!(Object.hasOwn(pseudoAllow, d.prop) && pseudoAllow[d.prop](d.value))) out.push(`${d.at} { ${d.prop}: ${d.value} } (::before/::after) on .${el.className}`);
      }
    }
    return out;
  }
  /** All values a property takes on `el` (any state, any @media) */
  const values = (el: Element, prop: string) => medias.flatMap((m) => declsOf(el, m).filter((d) => d.prop === prop).map((d) => d.value));

  /** What may sit between a checked element and the page: these lay out, none scales, moves or clips what is
   *  inside it. Anything else on an ancestor fails, so a `transform`, `zoom` or `overflow` there is reviewed first. */
  const ANCESTOR = new Set([
    // what html, body, #root, footer, .box and .queued use today
    "display", "align-items", "gap", "position", "height", "max-width", "margin", "padding", "padding-left", "padding-right",
    "border", "border-radius", "box-sizing", "background", "color", "color-scheme", "font",
    "outline", "outline-offset", // focus rings (:focus-visible, .box:focus-within): drawn, never laid out
  ]);
  function ancestorProblems(el: Element): string[] {
    const out: string[] = [];
    for (let a = el.parentElement; a; a = a.parentElement) {
      if (a.getAttribute("style")) out.push(`<${a.tagName.toLowerCase()} class="${a.className}">: inline style`);
      for (const media of medias) {
        for (const d of declsOf(a, media)) {
          if (d.prop.startsWith("--") ? !(d.at === "tokens.css :root") : !ANCESTOR.has(d.prop)) out.push(`${d.at} { ${d.prop}: ${d.value} } on an ancestor <${a.tagName.toLowerCase()}>`);
        }
      }
    }
    return out;
  }

  /** Send, Stop, the spinner, soft Stop, steer: a round 40 px button */
  const ROUND: Record<string, Check> = {
    width: atLeast(40),
    height: atLeast(40),
    "border-radius": (v) => v === "50%" || px(v) >= 20,
    flex: oneOf("none"),
    "flex-shrink": oneOf("0"),
    display: oneOf("inline-grid", "grid", "inline-flex", "flex"),
    "place-items": any,
    border: any, // border-box: a border never makes it smaller
    "box-shadow": inset,
  };
  /** The spinner's ring: inside the circle */
  const RING: Record<string, Check> = {
    content: any,
    width: (v) => px(v) <= 40,
    height: (v) => px(v) <= 40,
    "border-radius": any,
    border: any,
    "border-right-color": any,
    animation: any,
  };
  function checkRound(el: Element) {
    expect([...problems(el, ROUND, el.classList.contains("spin") ? RING : {}), ...ancestorProblems(el)], el.className).toEqual([]);
    for (const k of ["width", "height", "border-radius", "flex"]) expect(values(el, k).length, `${el.className}: ${k} is set`).toBeGreaterThan(0);
  }

  test("the parser sees the rules it checks, and tokens are set only on :root in tokens.css", async () => {
    await ready();
    expect(medias.length).toBeGreaterThan(1); // the narrow layout is checked too
    expect(resolve("var(--round)")).toBe("40px");
    expect(all.some((r) => r.selector === ".btn")).toBe(true);
    const elsewhere = all.filter((r) => r.decls.some(([k]) => k.startsWith("--")) && !(r.sheet === "tokens.css" && r.selector === ":root" && r.media === ""));
    expect(elsewhere.map((r) => `${r.sheet} ${r.media} ${r.selector}`)).toEqual([]);
    // these two are the only styles the app loads: a new sheet must be read here too
    const files = readdirSync("web/src").filter((f) => /\.(tsx?|html)$/.test(f) && !f.includes(".test."));
    const sources = [...files.map((f) => `web/src/${f}`), "web/index.html"].map((f) => readFileSync(f, "utf8")).join("\n");
    expect(sources.match(/import\s+["'][^"']+\.css(\?[^"']*)?["']|<style\b|<link[^>]+stylesheet/g)).toEqual(['import "./tokens.css"', 'import "./app.css"']);
  });

  test("Send (ready): a 40 px circle", async () => {
    await ready();
    checkRound($(".btn.send")!);
  });

  test("Stop and the spinner while Codex answers, soft Stop and steer with text: 40 px circles", async () => {
    await ready();
    await sendText("q");
    checkRound($(".btn.stop")!);
    checkRound($(".spin")!);
    await type("more");
    checkRound($(".btn.stop.soft")!);
    checkRound($(".btn.steer-btn")!);
  });

  test("the queue strip's ↳ and ✕: 40×40 click areas, and ↳, ✕ and the text never cover each other (owner's option B)", async () => {
    await ready();
    await sendText("q");
    await type("later");
    await key(box(), { key: "Tab" });
    const strip = $(".queued")!;
    const [text, act, x] = [$(".q-edit")!, $(".q-act")!, $(".q-x")!];
    // in this order, side by side: the text, then ↳, then ✕
    expect([...strip.children]).toEqual([text, act, x]);
    const STRIP: Record<string, Check> = {
      display: oneOf("flex"), // one row: no flex-direction, flex-flow, flex-wrap or order may be set (not on the lists)
      gap: (v) => px(v) >= 0,
      height: (v) => px(v) > 0,
      "align-items": any,
      margin: any, // the strip's own place over the box
      padding: (v) => sides(v).every((n) => n >= 0),
      "border-radius": any,
    };
    const BUTTON: Record<string, Check> = {
      width: atLeast(40),
      height: atLeast(40),
      margin: (v) => sides(v)[1] === 0 && sides(v)[3] === 0, // up and down only, never sideways onto a neighbor
      "border-radius": any,
      flex: oneOf("none"),
      display: oneOf("inline-grid", "grid", "inline-flex", "flex"),
      "place-items": any,
      border: any,
      "box-shadow": inset,
    };
    const TEXT: Record<string, Check> = {
      flex: oneOf("1"), // takes the room left, and shrinks
      "min-width": oneOf("0"),
      overflow: oneOf("hidden"), // cut off, never over ↳
      "white-space": oneOf("nowrap"),
      "text-overflow": any,
      height: (v) => px(v) > 0,
      padding: (v) => sides(v).every((n) => n >= 0),
      "border-radius": any,
      border: any,
    };
    expect([...problems(strip, STRIP), ...problems(act, BUTTON), ...problems(x, BUTTON), ...problems(text, TEXT), ...ancestorProblems(strip)]).toEqual([]);
    for (const el of [act, x]) for (const k of ["width", "height", "flex"]) expect(values(el, k).length, `${el.className}: ${k} is set`).toBeGreaterThan(0);
    for (const [k, v] of [["display", "flex"], ["flex", "1"], ["min-width", "0"], ["overflow", "hidden"]] as const) {
      expect(values(k === "display" ? strip : text, k), `${k} is set`).toContain(v);
    }
    // the 40 px buttons fit the strip (one line) and reach past it by less than the text box's padding
    const height = Math.min(...values(strip, "height").map(px));
    const boxPad = Math.min(...values($(".box")!, "padding").map((v) => Math.min(sides(v)[0], sides(v)[2])));
    for (const el of [act, x]) {
      const tall = Math.max(...values(el, "height").map(px));
      const vertical = values(el, "margin").map((v) => sides(v)[0] + sides(v)[2]);
      const outer = tall + (vertical.length > 0 ? Math.max(...vertical) : 0); // the least pull-in of any state
      expect(outer, `.${el.className} takes more than the strip's ${height} px`).toBeLessThanOrEqual(height);
      expect((tall - height) / 2, `.${el.className} reaches past the strip onto the box`).toBeLessThanOrEqual(boxPad);
    }
  });
});
