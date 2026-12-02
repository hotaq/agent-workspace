// Web tests for the chat screen with a fake Tauri invoke/listen (never real Codex).
// One test per row and edge of the state machine in docs/stories/S4-chat-screen.md.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { readFileSync } from "node:fs";
import { App } from "./App.tsx";
import { type Api, PIECE, waitingText, errorCopy, paragraphs } from "./chat.ts";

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
const answers = () => [...host.querySelectorAll(".codex")].map((c) => c.textContent);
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
    expect(box().placeholder).toBe("พิมพ์ข้อความ");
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

  test("Codex text is shown as text, never as HTML", async () => {
    await ready();
    await sendText("<b>me</b>");
    await tauri.piece("m1", '<img src=x onerror="alert(1)"> **bold** ```code```');
    expect(host.querySelector("img, b")).toBeNull();
    expect($(".codex p")!.textContent).toBe('<img src=x onerror="alert(1)"> **bold** ```code```');
    expect($(".you")!.textContent).toBe("คุณ: <b>me</b>");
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
    expect(alerts()).toHaveLength(0);
  });

  test("text over 64 KB: Send off, hint, Enter does not send", async () => {
    await ready();
    await type("ก".repeat(21846)); // 3 bytes each: 65,538 bytes
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(true);
    expect($(".hint")!.textContent).toBe("ข้อความยาวเกินไป ลองตัดให้สั้นลง");
    await key(box(), { key: "Enter" });
    expect(tauri.count("chat_send")).toBe(0);
    await type("ก".repeat(21845)); // 65,535 bytes: fine
    expect($<HTMLButtonElement>("button.send")!.disabled).toBe(false);
    expect($(".hint")!.textContent).toBe("Enter ส่ง · Shift+Enter ขึ้นบรรทัดใหม่");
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
  test("waiting time format", () => {
    expect(waitingText(0)).toBe("กำลังรอคำตอบ · 0 วิ");
    expect(waitingText(59_999)).toBe("กำลังรอคำตอบ · 59 วิ");
    expect(waitingText(65_000)).toBe("กำลังรอคำตอบ · 1 นาที 5 วิ");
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

  test("buttons that cannot be pressed look it; icons keep the theme's square corners", () => {
    const read = (f: string) => readFileSync(new URL(f, import.meta.url), "utf8");
    const css = read("./app.css");
    for (const sel of [".send:disabled", ".act:disabled"]) {
      const rule = css.match(new RegExp(sel.replace(".", "\\.") + "\\s*\\{([^}]*)\\}"));
      expect(rule?.[1], sel).toMatch(/background: transparent;.*color: var\(--ink-2\);.*box-shadow: inset 0 0 0 1px var\(--edge\)/);
    }
    expect(read("./App.tsx")).not.toMatch(/\brx=/);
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
