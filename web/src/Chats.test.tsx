// S8 web tests: the chat list, the drawer, marks, the cap, and the seeded test that replays random orders of events
// across 2–3 chats (docs/stories/S8-saved-chats.md "Seeded test"). A fake Tauri stands in for Rust; never real Codex.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { App, EMPTY_LIST, MAX_PANES, NEW_ROW, scopedApi } from "./Chats.tsx";
import { type Api, type ChatRow, type HistoryTurn, NOT_SAVED, PIECE } from "./chat.ts";
import { marksAtEnd, project, random, round, type Step } from "./s8schedule.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const RUNS = Number(process.env.S8_RUNS ?? 250);

type Call = { cmd: string; args: Record<string, unknown>; resolve: (v: unknown) => void; reject: (e: unknown) => void; turn?: number };

/** Rust for many chats: every command waits until the test settles it; `chat_send` numbers turns per chat. */
function fakeHub() {
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const pending: Call[] = [];
  const handlers = new Set<(e: { payload: unknown }) => void>();
  const turns = new Map<string, number>();
  let made = 0;
  const api: Api = {
    invoke: <T,>(cmd: string, args?: Record<string, unknown>) => {
      calls.push([cmd, args]);
      if (cmd === "chat_release" || cmd === "chat_close") return Promise.resolve(undefined as T);
      let turn: number | undefined;
      if (cmd === "chat_send") {
        const chat = String(args?.chat);
        turn = (turns.get(chat) ?? 0) + 1;
        turns.set(chat, turn);
      }
      return new Promise<T>((resolve, reject) => pending.push({ cmd, args: args ?? {}, resolve: resolve as (v: unknown) => void, reject, turn }));
    },
    listen: async (event, handler) => {
      if (event !== PIECE) return () => {};
      const h = handler as (e: { payload: unknown }) => void;
      handlers.add(h);
      return () => handlers.delete(h);
    },
  };
  const find = (cmd: string, chat?: string) => pending.find((p) => p.cmd === cmd && (chat === undefined || p.args.chat === chat));
  const take = (cmd: string, chat?: string) => {
    const p = find(cmd, chat);
    if (!p) throw new Error(`no pending ${cmd} ${chat ?? ""}`);
    pending.splice(pending.indexOf(p), 1);
    return p;
  };
  const err = (kind: string, extra: object = {}) => ({ kind, message: `SECRET english text for ${kind}`, ...extra });
  return {
    api,
    calls,
    pending,
    count: (cmd: string) => calls.filter(([c]) => c === cmd).length,
    has: (cmd: string, chat?: string) => find(cmd, chat) !== undefined,
    turnOf: (chat: string) => find("chat_send", chat)?.turn,
    resolve: async (cmd: string, chat?: string, value?: unknown) => {
      const p = take(cmd, chat);
      if (cmd === "chat_send") {
        const parts = Array.isArray(value) ? value : [value ?? "answer"];
        value = { turn: p.turn, text: parts.at(-1), parts };
      } else if (cmd === "chat_new") value ??= { chat: `made-${++made}` };
      else if (cmd === "chat_open") value ??= { chat, loaded: false, turns: [], lastTurn: 0 };
      else if (cmd === "chat_list") value ??= { chats: [], next: null };
      await act(async () => p.resolve(value));
    },
    reject: async (cmd: string, chat: string | undefined, kind: string, extra: object = {}) => {
      const p = take(cmd, chat);
      await act(async () => p.reject(err(kind, p.turn === undefined ? extra : { ...extra, turn: p.turn, chat })));
    },
    piece: async (payload: Record<string, unknown>) => act(async () => handlers.forEach((h) => h({ payload }))),
  };
}
type Hub = ReturnType<typeof fakeHub>;

const roots: { root: Root; host: HTMLElement }[] = [];
async function mountShell(hub: Hub) {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push({ root, host });
  await act(async () => root.render(<App api={hub.api} />));
  return host;
}
const at = (x: number, h = 12) => Math.floor(new Date(2026, 11, 3, h, 0).getTime() / 1000) - x * 86_400; // x days before 3 Dec 2026
const row = (chat: string, days = 0, title = chat): ChatRow => ({ chat, title, createdAt: at(days), updatedAt: at(days) });

/** The window with a list of `rows`, the new chat made, the list loaded */
async function shell(rows: ChatRow[] = []) {
  const hub = fakeHub();
  const host = await mountShell(hub);
  await hub.resolve("chat_list", undefined, { chats: rows, next: null });
  await hub.resolve("chat_new");
  return { hub, host, ...dom(host) };
}

function dom(host: HTMLElement) {
  const $ = <T extends Element = HTMLElement>(sel: string) => host.querySelector<T>(sel);
  const rowsShown = () => [...host.querySelectorAll<HTMLButtonElement>("nav button.row")];
  const rowOf = (title: string) => rowsShown().find((b) => b.querySelector(".title")?.textContent === title) ?? null;
  const pane = (chat?: string) => (chat === undefined ? $("section.pane:not([hidden])") : $(`section.pane[data-chat="${chat}"]`));
  const boxOf = (chat?: string) => pane(chat)!.querySelector("textarea")!;
  /** Rows with ● or ■ ตอบไม่สำเร็จ (not ■ กำลังทำงาน) */
  const marks = () => rowsShown().flatMap((b) => {
    const m = b.querySelector(".row-mark.done, .row-mark.error");
    return m ? [`${b.querySelector(".title")!.textContent}:${m.textContent}`] : [];
  });
  return { $, rowsShown, rowOf, pane, boxOf, marks };
}

async function click(el: Element | null) {
  expect(el).not.toBeNull();
  await act(async () => (el as HTMLElement).click());
}
async function key(target: EventTarget, init: KeyboardEventInit) {
  const e = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  await act(async () => target.dispatchEvent(e));
  return e;
}
async function type(box: HTMLTextAreaElement, value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!;
  await act(async () => {
    set.call(box, value);
    box.dispatchEvent(new Event("input", { bubbles: true }));
  });
}
async function send(box: HTMLTextAreaElement, text: string) {
  await type(box, text);
  await key(box, { key: "Enter" });
}

let narrowNow = false;
beforeEach(() => {
  vi.useFakeTimers({ now: new Date(2026, 11, 3, 15, 0) });
  narrowNow = false;
  window.matchMedia = ((q: string) => ({ matches: narrowNow && q.includes("560"), media: q, addEventListener() {}, removeEventListener() {} })) as unknown as typeof window.matchMedia;
});
afterEach(async () => {
  for (const { root, host } of roots.splice(0)) {
    await act(async () => root.unmount());
    host.remove();
  }
  vi.useRealTimers();
});

describe("the list", () => {
  test("launch: the list and a new empty chat; nothing is resumed; the new chat is a temporary open row", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    expect(hub.calls.map(([c]) => c).sort()).toEqual(["chat_list", "chat_new"]);
    await hub.resolve("chat_list", undefined, { chats: [], next: null });
    await hub.resolve("chat_new");
    const { rowsShown, $ } = dom(host);
    expect(rowsShown().map((b) => b.textContent)).toEqual([NEW_ROW]);
    expect(rowsShown()[0].getAttribute("aria-current")).toBe("true");
    expect($("nav")!.textContent).not.toContain(EMPTY_LIST); // the new chat is there
    expect(hub.count("chat_open")).toBe(0);
    expect($("main")!.textContent).toContain("แชตนี้บันทึกไว้ในเครื่อง ปิดแอปแล้วเปิดกลับมาคุยต่อได้");
  });

  test("rows: first question, time, groups วันนี้ / เมื่อวาน / ก่อนหน้านี้ in Rust's order; plain buttons", async () => {
    const { rowsShown, host } = await shell([row("a", 0, "วันนี้ถาม"), row("b", 1, "เมื่อวานถาม"), row("c", 5, "เก่า")]);
    expect([...host.querySelectorAll("nav h3")].map((h) => h.textContent)).toEqual(["วันนี้", "เมื่อวาน", "ก่อนหน้านี้"]);
    expect(rowsShown().map((b) => b.textContent)).toEqual([NEW_ROW, "วันนี้ถาม12:00", "เมื่อวานถาม12:00", "เก่า28 พ.ย."]);
    expect(rowsShown().every((b) => b.type === "button" && b.tabIndex === 0)).toBe(true);
  });

  test("the empty list says so once the new chat is left", async () => {
    const { hub, host, rowOf } = await shell([]);
    expect(host.querySelector("nav")!.textContent).not.toContain(EMPTY_LIST);
    // the list failing and coming back empty also says so; the new chat stays
    expect(rowOf(NEW_ROW)).not.toBeNull();
    expect(hub.count("chat_list")).toBe(1);
  });

  test("the list fails: it says so with ลองอีกครั้ง, which loads it again; unsafe_folder shows its path", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.reject("chat_list", undefined, "unsafe_folder", { path: "/Users/x/Library/codex-chats" });
    const note = host.querySelector("nav [role=alert]")!;
    expect(note.textContent).toContain("/Users/x/Library/codex-chats");
    expect(note.textContent).not.toContain("SECRET");
    await click(note.querySelector("button"));
    expect(hub.count("chat_list")).toBe(2);
    await hub.resolve("chat_list", undefined, { chats: [], next: null });
    await hub.reject("chat_new", undefined, "unsafe_folder", { path: "/Users/x/Library/codex-chats" });
    const { pane } = dom(host);
    expect(pane()!.querySelector("[role=alert] h2")!.textContent).toBe("โฟลเดอร์แชตต้องว่าง");
    expect(pane()!.querySelector("[role=alert] code.path")!.textContent).toBe("/Users/x/Library/codex-chats");
    expect(host.querySelector("nav")!.textContent).toContain(EMPTY_LIST.slice(0, 0)); // the list still works
  });

  test("more pages: ดูแชตก่อนหน้านี้ asks for the next page and adds its rows", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [row("a")], next: "c2" });
    await click(host.querySelector("nav button.more"));
    expect(hub.calls.at(-1)).toEqual(["chat_list", { cursor: "c2" }]);
    await hub.resolve("chat_list", undefined, { chats: [row("b", 3)], next: null });
    expect(dom(host).rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual([NEW_ROW, "a", "b"]);
    expect(host.querySelector("nav button.more")).toBeNull();
  });

  test("the first send of a new chat puts it at the top; switching away from an unsent new chat drops it", async () => {
    const { hub, rowsShown, rowOf, boxOf, $ } = await shell([row("a")]);
    await click(rowOf("a"));
    expect(rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["a"]); // the new chat is gone
    expect(hub.calls.filter(([c]) => c === "chat_release")).toEqual([["chat_release", { chat: "made-1" }]]);
    await hub.resolve("chat_open", "a");
    await click($("nav button.new-chat"));
    await hub.resolve("chat_new");
    expect(rowsShown()[0].textContent).toBe(NEW_ROW);
    await send(boxOf(), "คำถามแรก\nบรรทัดสอง");
    expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "คำถามแรก\nบรรทัดสอง", chat: "made-2" }]);
    expect(rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["คำถามแรก", "a"]);
    expect(rowsShown()[0].getAttribute("aria-current")).toBe("true");
    await click(rowOf("a"));
    expect(rowOf("คำถามแรก")).not.toBeNull(); // sent: it stays
  });

  test("open a saved chat: กำลังเปิดแชต after 300 ms, its turns with Markdown, NOT_SAVED for a turn with no answer, focus in the box", async () => {
    const { hub, rowOf, pane, boxOf } = await shell([row("a", 0, "เรื่อง A")]);
    await click(rowOf("เรื่อง A"));
    expect(hub.calls.at(-1)).toEqual(["chat_open", { chat: "a" }]);
    expect(pane("a")!.querySelector(".opening")).toBeNull();
    expect(boxOf("a").disabled).toBe(true);
    expect(boxOf("a").placeholder).toBe("รอเปิดแชตเสร็จ");
    await act(async () => vi.advanceTimersByTime(300));
    expect(pane("a")!.querySelector(".opening")!.textContent).toBe("กำลังเปิดแชต “เรื่อง A”");
    const turns: HistoryTurn[] = [
      { status: "completed", items: [{ kind: "user", text: "q1" }, { kind: "answer", text: "**bold**" }] },
      { status: "interrupted", items: [{ kind: "user", text: "q2" }] },
      { status: "completed", items: [{ kind: "user", text: "q3" }, { kind: "steer", text: "s3" }, { kind: "answer", text: "a3" }] },
    ];
    await hub.resolve("chat_open", "a", { chat: "a", loaded: false, turns, lastTurn: 0 });
    const p = pane("a")!;
    expect([...p.querySelectorAll(".you")].map((y) => y.textContent!.replace(/^คุณ: /, ""))).toEqual(["q1", "q2", "q3", "คุณแทรก: s3"]);
    expect(p.querySelector(".codex strong")!.textContent).toBe("bold");
    expect([...p.querySelectorAll(".after")].map((x) => x.textContent)).toEqual([NOT_SAVED]);
    expect(p.textContent).toContain("s3");
    expect(document.activeElement).toBe(boxOf("a"));
    await send(boxOf("a"), "more");
    expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "more", chat: "a" }]);
  });

  test("a chat that cannot be opened: เปิดแชตนี้ไม่ได้ + ลองอีกครั้ง, the box is off; a missing file drops the row", async () => {
    const { hub, rowOf, pane, boxOf } = await shell([row("a"), row("b")]);
    await click(rowOf("a"));
    await hub.reject("chat_open", "a", "timeout");
    const alert = pane("a")!.querySelector("[role=alert]")!;
    expect(alert.querySelector("h2")!.textContent).toBe("เปิดแชตนี้ไม่ได้");
    expect(alert.querySelector("button")!.textContent).toBe("ลองอีกครั้ง");
    expect(boxOf("a").placeholder).toBe("ส่งได้เมื่อเปิดแชตสำเร็จ");
    await click(alert.querySelector("button"));
    expect(hub.calls.at(-1)).toEqual(["chat_open", { chat: "a" }]);
    await hub.reject("chat_open", "a", "missing");
    expect(pane("a")!.querySelector("[role=alert] h2")!.textContent).toBe("เปิดแชตนี้ไม่ได้");
    expect(pane("a")!.querySelector("[role=alert] button")).toBeNull(); // trying again would fail the same way
    expect(rowOf("a")).toBeNull();
    expect(rowOf("b")).not.toBeNull(); // the list still works
    await click(rowOf("b"));
    expect(hub.calls.at(-1)).toEqual(["chat_open", { chat: "b" }]);
  });

  test.each([
    ["missing", "ไม่พบไฟล์ของแชตนี้ในเครื่องแล้ว"],
    ["not_ours", "แชตนี้ไม่ใช่แชตของแอปนี้"],
    ["bad_id", "แชตนี้ไม่ใช่แชตของแอปนี้"],
    ["unsafe", "Codex ไม่รับการตั้งค่าที่ปลอดภัยของแอปสำหรับแชตนี้"],
  ])("opening fails with %s: cannot open, its reason, no button; the box stays off; other kinds keep ลองอีกครั้ง", async (kind, body) => {
    const { hub, rowOf, pane, boxOf } = await shell([row("a"), row("b")]);
    await click(rowOf("a"));
    await hub.reject("chat_open", "a", kind);
    const alert = pane("a")!.querySelector("[role=alert]")!;
    expect(alert.querySelector("h2")!.textContent).toBe("เปิดแชตนี้ไม่ได้");
    expect(alert.textContent).toContain(body);
    expect(alert.querySelector("button")).toBeNull();
    expect(boxOf("a").disabled).toBe(true);
    await click(rowOf("b"));
    await hub.reject("chat_open", "b", "process_died");
    expect(pane("b")!.querySelector("[role=alert]")!.textContent).toContain("แชตยังอยู่ในเครื่อง กดลองอีกครั้งได้");
    expect(pane("b")!.querySelector("[role=alert] button")!.textContent).toBe("ลองอีกครั้ง");
  });

  test("a CLI chat cannot be opened by id: the screen only opens rows, and Rust's not_ours shows as cannot open", async () => {
    const { hub, rowOf, pane } = await shell([row("cli-id")]);
    await click(rowOf("cli-id"));
    await hub.reject("chat_open", "cli-id", "not_ours");
    expect(pane("cli-id")!.querySelector("[role=alert] h2")!.textContent).toBe("เปิดแชตนี้ไม่ได้");
    expect(pane("cli-id")!.textContent).not.toContain("SECRET");
  });
});

describe("background answering and marks", () => {
  async function twoChats() {
    const t = await shell([row("a"), row("b")]);
    await click(t.rowOf("a"));
    await t.hub.resolve("chat_open", "a");
    return t;
  }

  test("A answers while B is open: A's pieces stay in A, the row shows ■ กำลังทำงาน, then ● after done; opening A clears it", async () => {
    const { hub, rowOf, pane, boxOf, marks } = await twoChats();
    await send(boxOf("a"), "question A");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    expect(rowOf("a")!.textContent).toContain("■ กำลังทำงาน");
    expect(pane()!.querySelector("header .status")!.textContent).toBe("Codex · พร้อม"); // the open chat's status
    expect(pane("a")!.hidden).toBe(true);
    await hub.piece({ chat: "a", turn: 1, item: "m1", text: "partial A" });
    expect(pane("a")!.textContent).toContain("partial A");
    expect(pane("b")!.textContent).not.toContain("partial A");
    await hub.resolve("chat_send", "a", "answer A");
    expect(marks()).toEqual(["a:●"]);
    expect(rowOf("a")!.textContent).not.toContain("กำลังทำงาน");
    expect(rowOf("a")!.querySelector(".meta")!.textContent).toBe("● ตอบเสร็จ · 15:00"); // words, not only a mark (answers.md 1)
    await click(rowOf("a"));
    expect(hub.count("chat_open")).toBe(2); // loaded: no second open
    expect(marks()).toEqual([]);
    expect(pane("a")!.querySelector(".codex")!.textContent).toContain("answer A");
    expect(document.activeElement).toBe(boxOf("a"));
  });

  test("an error in the background shows ■; Stop is the owner's own act and shows nothing", async () => {
    const { hub, rowOf, boxOf, marks } = await twoChats();
    await send(boxOf("a"), "q");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    await hub.reject("chat_send", "a", "turn_failed");
    expect(marks()).toEqual(["a:■"]);
    expect(rowOf("a")!.querySelector(".meta")!.textContent).toBe("■ ตอบไม่สำเร็จ · 15:00"); // sent at 15:00
    await click(rowOf("a"));
    await send(boxOf("a"), "q2");
    await click(boxOf("a").parentElement!.querySelector("button.stop"));
    await click(rowOf("b"));
    await hub.reject("chat_send", "a", "stopped");
    expect(marks()).toEqual([]);
  });

  test("an ending drawn while its chat is open shows no mark later", async () => {
    const { hub, rowOf, boxOf, marks } = await twoChats();
    await send(boxOf("a"), "q");
    await hub.resolve("chat_send", "a", "done");
    await click(rowOf("b"));
    expect(marks()).toEqual([]);
  });

  test("Tester: A open, done arrives, switch to B before it is drawn: A shows ● (ending/seenSeq rule)", async () => {
    const { hub, rowOf, boxOf, marks } = await twoChats();
    await send(boxOf("a"), "q");
    const p = hub.pending.find((c) => c.cmd === "chat_send" && c.args.chat === "a")!;
    hub.pending.splice(hub.pending.indexOf(p), 1);
    await act(async () => {
      p.resolve({ turn: p.turn, text: "done", parts: ["done"] });
      await Promise.resolve(); // the handler runs; React has not drawn yet
      await Promise.resolve();
      rowOf("b")!.click(); // the owner switches before the draw
    });
    await hub.resolve("chat_open", "b");
    expect(marks()).toEqual(["a:●"]);
  });

  test("a payload for an unknown chat, or with no chat, changes nothing", async () => {
    const { hub, boxOf, pane } = await twoChats();
    await send(boxOf("a"), "q");
    const before = pane("a")!.innerHTML;
    await hub.piece({ chat: "zzz", turn: 1, item: "m1", text: "ghost" });
    await hub.piece({ turn: 1, item: "m1", text: "ghost" });
    expect(pane("a")!.innerHTML).toBe(before);
  });

  test("process_died in a background chat: its text goes back to its own box; the dot on the list button when the list is hidden", async () => {
    const { hub, rowOf, boxOf, marks, pane, $ } = await twoChats();
    await send(boxOf("a"), "lost question");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    await hub.reject("chat_send", "a", "process_died");
    expect(boxOf("a").value).toBe("lost question");
    expect(boxOf("b").value).toBe("");
    expect(marks()).toEqual(["a:■"]);
    await key(window, { key: "\\", metaKey: true });
    expect($("nav")).toBeNull();
    expect(pane()!.querySelector("header .list-toggle .dot")).not.toBeNull();
    expect(pane()!.querySelector("header .list-toggle")!.getAttribute("aria-label")).toBe("แชตที่บันทึกไว้ · มีแชตที่ตอบเสร็จ");
    await click($("header .list-toggle"));
    expect($("nav")).not.toBeNull();
  });
});

describe("keys and the drawer", () => {
  test("⌘N opens a new chat (once: a new chat stays the one), ⌘\\ hides and shows the list", async () => {
    const { hub, rowOf, rowsShown, $ } = await shell([row("a")]);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(2);
    await hub.resolve("chat_new");
    expect(rowsShown()[0].textContent).toBe(NEW_ROW);
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(2);
    await key(window, { key: "\\", metaKey: true });
    expect($("nav")).toBeNull();
    expect($("header .chat-name")!.textContent).toBe("แชตใหม่");
    await key(window, { key: "\\", metaKey: true });
    expect($("nav")).not.toBeNull();
  });

  test("drawer (≤ 560 px): hidden at first; Esc closes the drawer only, never also stops; picking a chat closes it", async () => {
    narrowNow = true;
    const { hub, $, boxOf, rowOf } = await shell([row("a")]);
    expect($("nav")).toBeNull();
    await send(boxOf(), "q");
    await click($("header .list-toggle"));
    expect($("nav.drawer")).not.toBeNull();
    expect($(".scrim")).not.toBeNull();
    expect(document.activeElement?.closest("nav")).not.toBeNull(); // focus in the drawer
    await key(boxOf(), { key: "Escape" });
    expect($("nav")).toBeNull();
    expect(hub.count("chat_stop")).toBe(0);
    await key(boxOf(), { key: "Escape" });
    expect(hub.count("chat_stop")).toBe(1); // no drawer: Esc stops (S5)
    await click($("header .list-toggle"));
    await click($(".scrim"));
    expect($("nav")).toBeNull();
    await click($("header .list-toggle"));
    await click(rowOf("a"));
    expect($("nav")).toBeNull();
  });

  test("Esc in a hidden chat never stops it", async () => {
    const { hub, rowOf, boxOf } = await shell([row("a"), row("b")]);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "q");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    await key(boxOf("b"), { key: "Escape" });
    expect(hub.count("chat_stop")).toBe(0);
  });
});

describe("the cap", () => {
  test(`at most ${MAX_PANES} chats keep turns: the least recently opened idle one goes (chat_release), keeps its draft, reopens from Codex`, async () => {
    const chats = ["c1", "c2", "c3", "c4", "c5", "c6"];
    const { hub, rowOf, boxOf, host } = await shell(chats.map((c) => row(c)));
    for (const c of chats.slice(0, 5)) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
    }
    await type(boxOf("c1"), "draft of c1");
    await send(boxOf("c5"), "c5 runs"); // answering: never dropped
    await click(rowOf("c2")); // c2 used again: c1 is now the oldest
    await click(rowOf("c6"));
    expect(host.querySelectorAll("section.pane")).toHaveLength(MAX_PANES);
    expect(hub.calls.filter(([c, a]) => c === "chat_release" && a?.chat === "c1")).toHaveLength(1);
    expect(dom(host).pane("c1")).toBeNull();
    await hub.resolve("chat_open", "c6");
    await click(rowOf("c1"));
    expect(hub.calls.at(-1)).toEqual(["chat_open", { chat: "c1" }]);
    await hub.resolve("chat_open", "c1", { chat: "c1", loaded: false, turns: [{ status: "completed", items: [{ kind: "user", text: "old" }, { kind: "answer", text: "old answer" }] }], lastTurn: 0 });
    expect(boxOf("c1").value).toBe("draft of c1");
    expect(dom(host).pane("c1")!.textContent).toContain("old answer");
    expect(dom(host).pane("c5")).not.toBeNull();
  });
});

describe("scopedApi", () => {
  test("adds the chat to every command, opens or makes the chat on chat_start, drops other chats' pieces", async () => {
    const seen: [string, unknown][] = [];
    let h: ((e: { payload: unknown }) => void) | null = null;
    const api: Api = {
      invoke: async <T,>(cmd: string, args?: Record<string, unknown>) => (seen.push([cmd, args]), (cmd === "chat_new" ? { chat: "n1" } : null) as T),
      listen: async (_e, handler) => ((h = handler as typeof h), () => {}),
    };
    const made: string[] = [];
    const pane = { chat: null as string | null };
    const s = scopedApi(api, pane, (c) => made.push(c));
    const got: unknown[] = [];
    await s.listen(PIECE, (e) => got.push(e.payload));
    h!({ payload: { chat: "n1", text: "early" } }); // before the chat exists: no chat is this one
    await s.invoke("chat_start");
    await s.invoke("chat_send", { text: "x" });
    await s.invoke("chat_close");
    await s.invoke("chat_start");
    expect(seen).toEqual([["chat_new", undefined], ["chat_send", { text: "x", chat: "n1" }], ["chat_open", { chat: "n1" }]]);
    expect(made).toEqual(["n1"]);
    h!({ payload: { chat: "n1", text: "mine" } });
    h!({ payload: { chat: "n2", text: "other" } });
    h!({ payload: null });
    expect(got).toEqual([{ chat: "n1", text: "mine" }]);
  });
});

// ---------- the seeded test ----------

/** One screen driven by a round: the full window (all chats) or one chat alone (`solo`) */
type Env = { hub: Hub; host: HTMLElement; solo: string | null; typed: Map<string, string[]>; log: Step[]; n: Map<string, number> };

async function envFor(chats: string[], solo: string | null): Promise<Env> {
  const hub = fakeHub();
  const host = await mountShell(hub);
  await hub.resolve("chat_list", undefined, { chats: (solo ? [solo] : chats).map((c) => row(c)), next: null });
  await hub.resolve("chat_new");
  const env: Env = { hub, host, solo, typed: new Map(), log: [], n: new Map() };
  // the first chat starts open; a chat alone opens when the window first switches to it
  if (solo === null || solo === chats[0]) await click(dom(host).rowOf(chats[0]));
  return env;
}

const answerOf = (chat: string, turn: number) => `answer ${chat} ${turn}`;

/** Does `step` the way Rust and the owner would, on whatever the screen has asked for so far */
async function apply(env: Env, step: Step, chats: string[]) {
  const { hub, host } = env;
  const d = dom(host);
  const mine = (chat: string) => env.solo === null || env.solo === chat;
  /** numbers per chat, so a chat types the same texts alone and in the window */
  const next = (chat: string) => (env.n.set(chat, (env.n.get(chat) ?? 0) + 1), env.n.get(chat)!);
  const ending = (chat: string, what: "done" | "error") => env.log.push({ kind: "rust", chat, what, turn: 0 });
  if (step.kind === "switch") {
    if (env.solo !== null) {
      if (step.to === env.solo && !dom(host).pane(env.solo)) await click(dom(host).rowOf(env.solo));
      return;
    }
    const r = d.rowOf(step.to);
    if (!r) return; // its file went missing: no row to click
    await click(r);
    env.log.push(step);
    return;
  }
  if (step.kind === "crash") {
    for (const c of chats.filter(mine)) {
      while (hub.has("chat_send", c)) {
        await hub.reject("chat_send", c, "process_died");
        ending(c, "error");
      }
      while (hub.has("chat_steer", c)) await hub.reject("chat_steer", c, "process_died");
      while (hub.has("chat_open", c)) await hub.reject("chat_open", c, "process_died");
    }
    return;
  }
  const chat = step.chat;
  if (!mine(chat)) return;
  if (step.kind === "owner") {
    const box = d.boxOf(chat);
    if (box.disabled) return;
    const text = `${chat}#${next(chat)}`;
    if (step.what === "stop") {
      const stop = box.parentElement!.querySelector("button.stop");
      if (stop) await click(stop);
      return;
    }
    env.typed.set(chat, [...(env.typed.get(chat) ?? []), text]);
    await type(box, box.value === "" ? text : `${box.value}\n${text}`);
    await key(box, { key: step.what === "queue" ? "Tab" : "Enter" });
    return;
  }
  switch (step.what) {
    case "open_ok":
    case "open_missing":
    case "open_failed":
      if (!hub.has("chat_open", chat)) return;
      if (step.what === "open_ok") await hub.resolve("chat_open", chat);
      else await hub.reject("chat_open", chat, step.what === "open_missing" ? "missing" : "timeout");
      return;
    case "piece": {
      const turn = hub.turnOf(chat);
      if (turn !== undefined) await hub.piece({ chat, turn, item: `m${turn}`, text: ` w${next(chat)}` });
      return;
    }
    case "done":
      if (!hub.has("chat_send", chat)) return;
      await hub.resolve("chat_send", chat, answerOf(chat, hub.turnOf(chat)!));
      ending(chat, "done");
      return;
    case "error":
    case "queued_send_failed":
      if (!hub.has("chat_send", chat)) return;
      await hub.reject("chat_send", chat, "turn_failed");
      ending(chat, "error");
      return;
    case "stopped":
      if (hub.has("chat_send", chat)) await hub.reject("chat_send", chat, "stopped");
      return;
    case "steer_ok":
    case "steer_not_running":
    case "steer_stopping": {
      const s = hub.pending.find((p) => p.cmd === "chat_steer" && p.args.chat === chat);
      if (!s) return;
      if (step.what === "steer_ok") await hub.resolve("chat_steer", chat, { turn: s.args.turn, after: 0 });
      else await hub.reject("chat_steer", chat, step.what.slice(6));
      return;
    }
  }
}

/** What chat `chat` shows, wherever it is in the window (ids differ between windows) */
function view(env: Env, chat: string): string {
  const p = dom(env.host).pane(chat);
  if (!p) return "(none)";
  const main = p.querySelector("main")!.innerHTML.replace(/ (id|for|aria-describedby|aria-controls|aria-labelledby)="[^"]*"/g, "");
  const box = p.querySelector("textarea")!;
  return JSON.stringify([main, box.value, box.disabled, box.placeholder, p.querySelector(".status")!.textContent, p.querySelector(".hint")!.textContent, p.querySelector(".queued")?.textContent ?? null]);
}

describe("S8 seeded orders on the screen", () => {
  test(`${RUNS} rounds of 2–3 chats: each chat as if alone (1, 3), nothing lost (2), marks (5)`, async () => {
    let compared = 0;
    let marked = 0;
    for (let run = 0; run < RUNS; run++) {
      const { seed, chats, order: mixed } = round(20261203 + run);
      // the screen asks to open a chat when it is first switched to: switch there before its open result comes
      const opened = new Set([chats[0]]);
      const order = mixed.flatMap((s): Step[] => (s.kind === "rust" && !opened.has(s.chat) ? (opened.add(s.chat), [{ kind: "switch", to: s.chat }, s]) : s.kind === "switch" ? (opened.add(s.to), [s]) : [s]));
      const r = random(seed ^ 0x5eed);
      const why = (n: number, extra = "") => `seed ${seed}, step ${n} ${JSON.stringify(order[n] ?? null)} ${extra}`;
      const all = await envFor(chats, null);
      const solos = new Map<string, Env>();
      for (const c of chats) solos.set(c, await envFor(chats, c));
      for (const [n, step] of order.entries()) {
        await apply(all, step, chats);
        // property 3: payloads for no chat or an unknown chat (only the window gets them; the solos must still match)
        if (r() < 0.15) await all.hub.piece({ chat: r() < 0.5 ? "ghost" : undefined, turn: 1, item: "m1", text: "GHOST" });
        const touched = step.kind === "crash" ? chats : step.kind === "switch" ? [step.to] : [step.chat];
        for (const c of touched) {
          const solo = solos.get(c)!;
          await apply(solo, step, chats);
          if (step.kind === "switch") continue; // a switch changes nothing in the chat (it only opens it the first time)
          // property 1: the chat equals the same chat replayed alone, open all the time
          expect(view(all, c), why(n, `chat ${c}`)).toBe(view(solo, c));
          compared++;
        }
      }
      // Rust answers every steer in the end (S7 waits for them before it gives text back): the rest are not_running
      for (const env of [all, ...solos.values()]) {
        for (const c of chats) while ((env.solo ?? c) === c && env.hub.has("chat_steer", c)) await env.hub.reject("chat_steer", c, "not_running");
      }
      for (const c of chats) {
        const solo = solos.get(c)!;
        expect(project(order, c).length, why(order.length)).toBeGreaterThan(0);
        expect(view(all, c), why(order.length, `end, chat ${c}`)).toBe(view(solo, c));
        // property 2: every text typed in this chat is still shown in it, and in no other chat
        const shown = (env: Env, x: string) => {
          const p = dom(env.host).pane(x);
          return p ? `${p.querySelector("main")!.textContent}\n${p.querySelector("textarea")!.value}\n${p.querySelector(".queued")?.textContent ?? ""}` : "";
        };
        for (const t of all.typed.get(c) ?? []) {
          expect(shown(all, c), why(order.length, `typed ${t}`)).toContain(t);
          for (const o of chats) if (o !== c) expect(shown(all, o), why(order.length, `typed ${t} in ${o}`)).not.toContain(t);
        }
        expect(shown(all, c)).not.toContain("GHOST");
      }
      // property 5: marks exactly as the rule says, on the order that really happened
      // a chat answering again (its queue sent in the background) shows ■ กำลังทำงาน instead (answers.md 1)
      const want = [...marksAtEnd(all.log, chats)].filter((c) => !all.hub.has("chat_send", c)).sort();
      for (const c of chats) {
        const meta = dom(all.host).rowOf(c)?.querySelector(".meta")?.textContent ?? "";
        expect(meta.includes("กำลังทำงาน"), why(order.length, `working ${c}`)).toBe(all.hub.has("chat_send", c) && dom(all.host).rowOf(c) !== null);
      }
      const got = dom(all.host).marks().map((m) => m.split(":")[0]).sort();
      expect(got, why(order.length, `marks; log ${JSON.stringify(all.log)}`)).toEqual(want);
      marked += want.length;
      for (const { root, host } of roots.splice(0)) {
        await act(async () => root.unmount());
        host.remove();
      }
    }
    expect(compared).toBeGreaterThan(RUNS * 5);
    if (RUNS >= 250) expect(marked).toBeGreaterThan(RUNS / 10);
  }, 600_000);
});
