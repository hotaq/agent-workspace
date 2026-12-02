// Web tests for the chat screen with a fake Tauri invoke/listen (never real Codex).
// One test per row and edge of the state machine in docs/stories/S4-chat-screen.md.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { readFileSync } from "node:fs";
import { App } from "./App.tsx";
import { type Api, PIECE, waitingText, startingText, restartingText, errorCopy, paragraphs } from "./chat.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

type Pending = { resolve: (v: unknown) => void; reject: (e: unknown) => void; turn?: number };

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
      return new Promise<T>((resolve, reject) => (pending[cmd] ??= []).push({ resolve: resolve as (v: unknown) => void, reject, turn }));
    },
    listen: async (event, handler) => {
      listened.push(event);
      if (event === PIECE) onPiece = handler as (e: { payload: unknown }) => void;
      return () => (onPiece = null);
    },
  };
  const settle = async (cmd: string, how: "resolve" | "reject", value: unknown) => {
    const next = pending[cmd]?.shift();
    if (!next) throw new Error(`no pending ${cmd}`);
    if (next.turn !== undefined) value = how === "resolve" ? { turn: next.turn, text: value } : { ...(value as object), turn: next.turn };
    await act(async () => next[how](value));
  };
  return {
    api,
    calls,
    listened,
    count: (cmd: string) => calls.filter(([c]) => c === cmd).length,
    resolve: (cmd: string, value: unknown = null) => settle(cmd, "resolve", value),
    reject: (cmd: string, kind: string) => settle(cmd, "reject", { kind, message: `SECRET english text for ${kind}` }),
    /** A piece of the last chat_send, or of the given turn */
    piece: async (item: string, text: string, turn = turns) => act(async () => onPiece?.({ payload: { turn, item, text } })),
  };
}

let root: Root;
let host: HTMLDivElement;
let tauri: ReturnType<typeof fakeTauri>;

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
  await act(async () => root.unmount());
  host.remove();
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
    expect($(".hint")!.textContent).toBe("Esc หยุด · พิมพ์ข้อความถัดไปรอไว้ได้");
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
    await tauri.resolve("chat_send", "It is 12:00.");
    expect($(".mark")).toBeNull();
    // the resolved full text differs from the pieces (it is the last message only), so it replaces them
    expect(answers()).toEqual(["Codex: It is 12:00."]);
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
  test("while working: Enter does not send, the typed text waits in the box", async () => {
    await ready();
    await sendText("first");
    await type("next one");
    await key(box(), { key: "Enter" });
    expect(tauri.count("chat_send")).toBe(1);
    expect(box().value).toBe("next one");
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
    expect($(".box")!.nextElementSibling!.textContent).toBe("Esc หยุด · พิมพ์ข้อความถัดไปรอไว้ได้");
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
