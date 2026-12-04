// S8 web tests: the chat list, the drawer, marks, the cap, and the seeded test that replays random orders of events
// across 2–3 chats (docs/stories/S8-saved-chats.md "Seeded test"). A fake Tauri stands in for Rust; never real Codex.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, describe, expect, test, vi } from "vitest";
import { App, EMPTY_LIST, MAX_PANES, NEW_ROW, scopedApi } from "./Chats.tsx";
import { type Api, type ChatRow, type HistoryTurn, NOT_SAVED, PIECE } from "./chat.ts";
import { marksAtEnd, project, random, round, type Step } from "./s8schedule.ts";
import { FAILED_NOTE, LOADING_NOTE } from "./search.ts";
import { T } from "./copy.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

const RUNS = Number(process.env.S8_RUNS ?? 250);

type Call = { cmd: string; args: Record<string, unknown>; resolve: (v: unknown) => void; reject: (e: unknown) => void; turn?: number };

/** Rust for many chats: every command waits until the test settles it; `chat_send` numbers turns per chat. */
function fakeHub() {
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const pending: Call[] = [];
  const handlers = new Set<(e: { payload: unknown }) => void>();
  const turns = new Map<string, number>();
  /** chat_send calls per chat so far (what Rust's `lastTurn` would say) */
  const turnsOf = (chat: string) => turns.get(chat) ?? 0;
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
    turnsOf,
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
async function mountShell(hub: Hub, maxPanes = MAX_PANES) {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push({ root, host });
  await act(async () => root.render(<App api={hub.api} maxPanes={maxPanes} />));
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
  /** Saved chats' rows (not the bottom bar's ✎ แชตใหม่ row) */
  const rowsShown = () => [...host.querySelectorAll<HTMLButtonElement>("nav section button.row")];
  /** Every row button, ✎ แชตใหม่ included (NEW_ROW) */
  const allRows = () => [...host.querySelectorAll<HTMLButtonElement>("nav button.row")];
  const rowOf = (title: string) => allRows().find((b) => b.querySelector(".title")?.textContent === title) ?? null;
  const pane = (chat?: string) => (chat === undefined ? $("section.pane:not([hidden])") : $(`section.pane[data-chat="${chat}"]`));
  const boxOf = (chat?: string) => pane(chat)!.querySelector("textarea")!;
  /** Rows with ● or ■ ตอบไม่สำเร็จ (not ■ กำลังทำงาน) */
  const marks = () => allRows().flatMap((b) => {
    const m = b.querySelector(".row-mark.done, .row-mark.error");
    return m ? [`${b.querySelector(".title")!.textContent}:${m.textContent}`] : [];
  });
  /** The bottom bar's ✎ แชตใหม่ row: a new chat, or the one Codex has not saved yet */
  const newRow = () => host.querySelector<HTMLButtonElement>("nav button.new-row");
  return { $, rowsShown, allRows, rowOf, newRow, pane, boxOf, marks };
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
  test("launch: the list and a new empty chat; nothing is resumed; the new chat is the ✎ row, current", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    expect(hub.calls.map(([c]) => c).sort()).toEqual(["chat_list", "chat_new"]);
    await hub.resolve("chat_list", undefined, { chats: [], next: null });
    await hub.resolve("chat_new");
    const { rowsShown, newRow, $ } = dom(host);
    expect(rowsShown()).toEqual([]);
    expect(newRow()!.getAttribute("aria-current")).toBe("true"); // the new chat is the ✎ แชตใหม่ row (S9)
    expect(newRow()!.textContent).toBe(T.list.newChat + T.list.newChatKeys);
    expect($("nav")!.textContent).toContain(EMPTY_LIST); // no saved chat yet
    expect(hub.count("chat_open")).toBe(0);
    expect($("main")!.textContent).toContain(T.emptySaved);
  });

  test("rows: first question, time, groups วันนี้ / เมื่อวาน / ก่อนหน้านี้ in Rust's order; plain buttons", async () => {
    const { rowsShown, host } = await shell([row("a", 0, "วันนี้ถาม"), row("b", 1, "เมื่อวานถาม"), row("c", 5, "เก่า")]);
    expect([...host.querySelectorAll("nav h3")].map((h) => h.textContent)).toEqual([T.list.group.today, T.list.group.yesterday, T.list.group.earlier]);
    expect(rowsShown().map((b) => b.textContent)).toEqual(["วันนี้ถาม12:00", "เมื่อวานถาม12:00", `เก่า28 ${T.list.months[10]}`]);
    expect(rowsShown().every((b) => b.type === "button" && b.tabIndex === 0)).toBe(true);
  });

  test("the empty list says so under the new chat's row, and not once a chat is saved", async () => {
    const { hub, host, rowOf } = await shell([]);
    expect(host.querySelector("nav .list-note")!.textContent).toBe(EMPTY_LIST);
    expect(rowOf(NEW_ROW)).not.toBeNull();
    expect(hub.count("chat_list")).toBe(1);
    const { host: full } = await shell([row("a", 0, "ถาม")]);
    expect(full.querySelector("nav")!.textContent).not.toContain(EMPTY_LIST);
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
    expect(pane()!.querySelector("[role=alert] h2")!.textContent).toBe(T.error.unsafe_folder.title);
    expect(pane()!.querySelector("[role=alert] code.path")!.textContent).toBe("/Users/x/Library/codex-chats");
    expect(host.querySelector("nav")!.textContent).toContain(EMPTY_LIST); // the list still works
  });

  test("more pages: ดูแชตก่อนหน้านี้ asks for the next page and adds its rows", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [row("a")], next: "c2" });
    await click(host.querySelector("nav button.more"));
    expect(hub.calls.at(-1)).toEqual(["chat_list", { cursor: "c2" }]);
    await hub.resolve("chat_list", undefined, { chats: [row("b", 3)], next: null });
    expect(dom(host).rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["a", "b"]);
    expect(host.querySelector("nav button.more")).toBeNull();
  });

  test("a new chat gets its row at the top once Codex takes its first turn; switching away from an unsent new chat drops it", async () => {
    const { hub, rowsShown, rowOf, boxOf, newRow } = await shell([row("a")]);
    await click(rowOf("a"));
    expect(rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["a"]);
    expect(newRow()!.getAttribute("aria-current")).toBeNull(); // the new chat is gone
    expect(hub.calls.filter(([c]) => c === "chat_release")).toEqual([["chat_release", { chat: "made-1" }]]);
    await hub.resolve("chat_open", "a");
    await click(newRow());
    await hub.resolve("chat_new");
    expect(newRow()!.getAttribute("aria-current")).toBe("true");
    await send(boxOf(), "คำถามแรก\nบรรทัดสอง");
    expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "คำถามแรก\nบรรทัดสอง", chat: "made-2" }]);
    // Codex has not taken it yet: still the ✎ row, no history row (Security, #53 final round)
    expect(rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["a"]);
    expect(newRow()!.querySelector(".meta")!.textContent).toBe(`■ ${T.list.working}`);
    await hub.piece({ chat: "made-2", turn: 1, item: "m1", text: "ตอบ" });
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
    expect(boxOf("a").placeholder).toBe(T.placeholder.opening);
    await act(async () => vi.advanceTimersByTime(300));
    expect(pane("a")!.querySelector(".opening")!.textContent).toBe(T.openingChat("เรื่อง A"));
    const turns: HistoryTurn[] = [
      { status: "completed", items: [{ kind: "user", text: "q1" }, { kind: "answer", text: "**bold**" }] },
      { status: "interrupted", items: [{ kind: "user", text: "q2" }] },
      { status: "completed", items: [{ kind: "user", text: "q3" }, { kind: "steer", text: "s3" }, { kind: "answer", text: "a3" }] },
    ];
    await hub.resolve("chat_open", "a", { chat: "a", loaded: false, turns, lastTurn: 0 });
    const p = pane("a")!;
    expect([...p.querySelectorAll(".you")].map((y) => y.textContent!.replace(new RegExp(`^${T.you}`), ""))).toEqual(["q1", "q2", "q3", `${T.youSteered}s3`]);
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
    expect(alert.querySelector("h2")!.textContent).toBe(T.error.openTitle);
    expect(alert.querySelector("button")!.textContent).toBe(T.error.retry);
    expect(boxOf("a").placeholder).toBe(T.placeholder.openFailed);
    await click(alert.querySelector("button"));
    expect(hub.calls.at(-1)).toEqual(["chat_open", { chat: "a" }]);
    await hub.reject("chat_open", "a", "missing");
    expect(pane("a")!.querySelector("[role=alert] h2")!.textContent).toBe(T.error.openTitle);
    expect(pane("a")!.querySelector("[role=alert] button")).toBeNull(); // trying again would fail the same way
    expect(rowOf("a")).toBeNull();
    expect(rowOf("b")).not.toBeNull(); // the list still works
    await click(rowOf("b"));
    expect(hub.calls.at(-1)).toEqual(["chat_open", { chat: "b" }]);
  });

  test.each([
    ["missing", T.error.missing],
    ["not_ours", T.error.notOurs],
    ["bad_id", T.error.notOurs],
    ["unsafe", T.error.unsafe],
  ])("opening fails with %s: cannot open, its reason, no button; the box stays off; other kinds keep ลองอีกครั้ง", async (kind, body) => {
    const { hub, rowOf, pane, boxOf } = await shell([row("a"), row("b")]);
    await click(rowOf("a"));
    await hub.reject("chat_open", "a", kind);
    const alert = pane("a")!.querySelector("[role=alert]")!;
    expect(alert.querySelector("h2")!.textContent).toBe(T.error.openTitle);
    expect(alert.textContent).toContain(body);
    expect(alert.querySelector("button")).toBeNull();
    expect(boxOf("a").disabled).toBe(true);
    await click(rowOf("b"));
    await hub.reject("chat_open", "b", "process_died");
    expect(pane("b")!.querySelector("[role=alert]")!.textContent).toContain(T.error.openAgain);
    expect(pane("b")!.querySelector("[role=alert] button")!.textContent).toBe(T.error.retry);
  });

  test("a CLI chat cannot be opened by id: the screen only opens rows, and Rust's not_ours shows as cannot open", async () => {
    const { hub, rowOf, pane } = await shell([row("cli-id")]);
    await click(rowOf("cli-id"));
    await hub.reject("chat_open", "cli-id", "not_ours");
    expect(pane("cli-id")!.querySelector("[role=alert] h2")!.textContent).toBe(T.error.openTitle);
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
    expect(rowOf("a")!.textContent).toContain(`■ ${T.list.working}`);
    expect(pane()!.querySelector("header .status")!.textContent).toBe(`Codex · ${T.status.ready}`); // the open chat's status
    expect(pane("a")!.hidden).toBe(true);
    await hub.piece({ chat: "a", turn: 1, item: "m1", text: "partial A" });
    expect(pane("a")!.textContent).toContain("partial A");
    expect(pane("b")!.textContent).not.toContain("partial A");
    await hub.resolve("chat_send", "a", "answer A");
    expect(marks()).toEqual(["a:●"]);
    expect(rowOf("a")!.textContent).not.toContain(T.status.working);
    expect(rowOf("a")!.querySelector(".meta")!.textContent).toBe(`● ${T.list.done} · 15:00`); // words, not only a mark (answers.md 1)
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
    expect(rowOf("a")!.querySelector(".meta")!.textContent).toBe(`■ ${T.list.error} · 15:00`); // sent at 15:00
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
    expect(pane()!.querySelector("header .list-toggle")!.getAttribute("aria-label")).toBe(T.list.toggle + T.list.marksError); // the mark is ■ ตอบไม่สำเร็จ (Tester, #53)
    await click($("header .list-toggle"));
    expect($("nav")).not.toBeNull();
  });
});

test("a queued send stopped before Codex got it: the queued text goes back with the S7 notice, no error mark (#53 round 2)", async () => {
  const { hub, rowOf, boxOf, pane, marks } = await shell([row("a")]);
  await click(rowOf("a"));
  await hub.resolve("chat_open", "a");
  await send(boxOf("a"), "question A");
  await type(boxOf("a"), "queued A");
  await key(boxOf("a"), { key: "Tab" });
  await hub.resolve("chat_send", "a", "answer A"); // the queue is sent
  expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "queued A", chat: "a" }]);
  await key(window, { key: "Escape" });
  expect(hub.calls.at(-1)).toEqual(["chat_stop", { turn: 2, chat: "a" }]);
  await hub.reject("chat_send", "a", "not_sent");
  expect(boxOf("a").value).toBe("queued A");
  expect(pane("a")!.querySelector(".hint")!.textContent).toBe(T.notice.queue_back);
  expect(pane("a")!.querySelectorAll("[role=alert]")).toHaveLength(0);
  expect(marks()).toEqual([]);
});

describe("a queued send that fails in the background (S8 table; Tester 2)", () => {
  // every kind a queued chat_send can get: the turn's own, and those of opening Codex or the chat again on the way
  test.each(["timeout", "turn_failed", "process_died", "closed", "not_open", "not_started", "protocol", "rpc", "unsafe", "internal", "text_too_long", "missing", "not_ours", "unsafe_folder", "not_installed", "not_signed_in", "wrong_version"])(
    "%s: the queued text goes back into that chat's box with the S7 notice, the row shows ■ ตอบไม่สำเร็จ, no other chat changes",
    async (kind) => {
      const { hub, rowOf, boxOf, pane, marks } = await shell([row("a"), row("b")]);
      await click(rowOf("a"));
      await hub.resolve("chat_open", "a");
      await send(boxOf("a"), "question A");
      await type(boxOf("a"), "queued A");
      await key(boxOf("a"), { key: "Tab" });
      await type(boxOf("a"), "draft A");
      await click(rowOf("b"));
      await hub.resolve("chat_open", "b");
      await hub.resolve("chat_send", "a", "answer A"); // the queue is sent in the background
      expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "queued A", chat: "a" }]);
      expect(rowOf("a")!.textContent).toContain(T.status.working);
      await hub.reject("chat_send", "a", kind);
      expect(marks()).toEqual(["a:■"]);
      expect(rowOf("a")!.querySelector(".meta")!.textContent).toContain(T.list.error);
      expect(boxOf("b").value).toBe("");
      await click(rowOf("a"));
      expect(boxOf("a").value).toBe("queued A\n\ndraft A");
      expect(pane("a")!.querySelector(".hint")!.textContent).toBe(T.notice.queue_back);
      expect(pane("a")!.querySelector(".queued")).toBeNull();
      const alerts = pane("a")!.querySelectorAll("[role=alert]");
      expect(alerts).toHaveLength(1);
      expect(alerts[0].querySelector("button")).toBeNull(); // the text is in the box: no second way to send it
      expect(hub.count("chat_send")).toBe(2); // nothing sent by itself
    },
  );
});

describe("the list button and unloading (Tester, #53)", () => {
  test("the list button says which marks wait: ตอบเสร็จ, ตอบไม่สำเร็จ, or both", async () => {
    const { hub, rowOf, boxOf, pane, $ } = await shell([row("a"), row("b"), row("c")]);
    for (const c of ["a", "b"]) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
      await send(boxOf(c), `q ${c}`);
    }
    await click(rowOf("c"));
    await hub.resolve("chat_open", "c");
    await key(window, { key: "\\", metaKey: true });
    const label = () => pane()!.querySelector("header .list-toggle")!.getAttribute("aria-label");
    expect(label()).toBe(T.list.toggle);
    await hub.resolve("chat_send", "a", "answer");
    expect(label()).toBe(T.list.toggle + T.list.marksDone);
    await hub.reject("chat_send", "b", "turn_failed");
    expect(label()).toBe(T.list.toggle + T.list.marksBoth);
    expect($("nav")).toBeNull();
  });

  test("a hidden chat is let go in Codex once it is idle; the screen keeps its turns and draft, and its next send works", async () => {
    const { hub, rowOf, boxOf, pane } = await shell([row("a"), row("b"), row("c")]);
    const released = (c: string) => hub.calls.filter(([cmd, x]) => cmd === "chat_release" && x?.chat === c).length;
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await type(boxOf("a"), "draft A");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    expect(released("a")).toBe(1); // hidden and idle: Codex lets it go
    expect(pane("a")).not.toBeNull(); // the screen keeps it (the cap is separate)
    expect(released("b")).toBe(0); // open: kept
    // a chat that answers is let go only after it ends
    await send(boxOf("b"), "q b");
    await click(rowOf("c"));
    await hub.resolve("chat_open", "c");
    expect(released("b")).toBe(0);
    await hub.resolve("chat_send", "b", "answer b");
    expect(released("b")).toBe(1);
    // back to a: nothing is opened again on screen; its next send goes out (Rust opens it in Codex again)
    await click(rowOf("a"));
    expect(hub.count("chat_open")).toBe(3);
    expect(boxOf("a").value).toBe("draft A");
    await key(boxOf("a"), { key: "Enter" });
    expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "draft A", chat: "a" }]);
    expect(released("a")).toBe(1); // once per time it went idle while hidden
    await click(rowOf("c"));
    expect(released("a")).toBe(1); // answering: not yet
  });
});

describe("a new chat made after it was left (Tester, #53)", () => {
  test("chat_new answers after the owner opened another chat: Codex lets that new chat go at once", async () => {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [row("b")], next: null });
    await click(dom(host).rowOf("b")); // left before Codex made it
    await hub.resolve("chat_open", "b");
    expect(hub.count("chat_release")).toBe(0);
    await hub.resolve("chat_new");
    expect(hub.calls.filter(([c]) => c === "chat_release")).toEqual([["chat_release", { chat: "made-1" }]]);
    expect(dom(host).pane("b")).not.toBeNull();
    expect(dom(host).rowsShown().map((r) => r.querySelector(".title")!.textContent)).toEqual(["b"]);
  });
});

/** `chat_new` answers and the owner clicks `target` in one React batch: the answer first (`answerFirst`), or the click */
async function sameBatch(hub: Hub, target: HTMLElement, answerFirst: boolean) {
  const p = hub.pending.find((x) => x.cmd === "chat_new")!;
  hub.pending.splice(hub.pending.indexOf(p), 1);
  await act(async () => {
    if (!answerFirst) target.click();
    p.resolve({ chat: "made-1" });
    for (let i = 0; i < 5; i++) await Promise.resolve(); // the answer's then() runs, still inside this batch
    if (answerFirst) target.click();
  });
}

describe("a new chat made in the same React batch as the switch (Tester, #53 round 2)", () => {
  for (const answerFirst of [true, false]) {
    test(`chat_new answers ${answerFirst ? "just before" : "just after"} the click on another chat: Codex lets it go once`, async () => {
      const hub = fakeHub();
      const host = await mountShell(hub);
      await hub.resolve("chat_list", undefined, { chats: [row("b")], next: null });
      await sameBatch(hub, dom(host).rowOf("b")!, answerFirst);
      await hub.resolve("chat_open", "b");
      expect(hub.calls.filter(([c]) => c === "chat_release")).toEqual([["chat_release", { chat: "made-1" }]]);
      expect(dom(host).pane("made-1")).toBeNull();
      expect(dom(host).pane("b")).not.toBeNull();
    });
  }
});

describe("stopping until Codex confirms (Security, #53; copy UX/UI)", () => {
  test("after Stop: กำลังหยุด in the header, the row and the hint; Enter and Tab do nothing; after 5 s it says how long", async () => {
    const { hub, rowOf, boxOf, pane } = await shell([row("a"), row("b")]);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "question A");
    await key(window, { key: "Escape" });
    expect(hub.count("chat_stop")).toBe(1);
    const a = pane("a")!;
    expect(a.querySelector("header .status")!.textContent).toBe(`Codex · ${T.status.stopping}`);
    expect(a.querySelector(".hint")!.textContent).toBe(T.hint.stopping);
    expect(a.querySelector(".hint")!.classList.contains("sr")).toBe(false);
    expect(boxOf("a").placeholder).toBe(T.placeholder.stopping);
    const stopBtn = a.querySelector<HTMLButtonElement>("button.stop")!;
    expect([stopBtn.disabled, stopBtn.getAttribute("aria-label")]).toEqual([true, T.stopping]);
    expect(a.querySelector(".spin")).not.toBeNull();
    // typed text waits in the box: Enter does not steer, Tab does not queue (and keeps focus)
    await type(boxOf("a"), "next one");
    const steerBtn = a.querySelector<HTMLButtonElement>("button.steer-btn")!;
    expect([steerBtn.disabled, steerBtn.getAttribute("aria-label")]).toEqual([true, T.stopping]);
    const enter = await key(boxOf("a"), { key: "Enter" });
    const tab = await key(boxOf("a"), { key: "Tab" });
    expect([enter.defaultPrevented, tab.defaultPrevented]).toEqual([true, true]);
    expect(hub.count("chat_steer")).toBe(0);
    expect(a.querySelector(".queued")).toBeNull();
    expect(a.querySelector(".hint")!.textContent).toBe(T.hint.stopping);
    expect(boxOf("a").value).toBe("next one");
    await key(window, { key: "Escape" });
    expect(hub.count("chat_stop")).toBe(1); // once
    await act(async () => vi.advanceTimersByTime(5000));
    expect(a.querySelector(".hint")!.textContent).toBe(T.hint.stoppingLong(5000));
    await act(async () => vi.advanceTimersByTime(60_000));
    expect(a.querySelector(".hint")!.textContent).toBe(T.hint.stoppingLong(65000));
    // the other chat works meanwhile; the list shows ■ กำลังหยุด for a
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    expect(rowOf("a")!.textContent).toContain(`■ ${T.list.stopping}`);
    await send(boxOf("b"), "in B");
    expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "in B", chat: "b" }]);
    // Codex confirms: a is stopped, its text is still in the box and can be sent
    await hub.reject("chat_send", "a", "stopped");
    expect(rowOf("a")!.textContent).not.toContain(T.stopping);
    await click(rowOf("a"));
    expect(pane("a")!.querySelector("header .status")!.textContent).toBe(`Codex · ${T.status.ready}`);
    expect(boxOf("a").value).toBe("next one");
    await key(boxOf("a"), { key: "Enter" });
    expect(hub.calls.at(-1)).toEqual(["chat_send", { text: "next one", chat: "a" }]);
  });

  test("a queued message waits while stopping: its steer button is off and says so (Tester, #53)", async () => {
    const { hub, rowOf, boxOf, pane } = await shell([row("a")]);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "question A");
    await type(boxOf("a"), "queued A");
    await key(boxOf("a"), { key: "Tab" });
    const q = () => pane("a")!.querySelector<HTMLButtonElement>(".queued .q-act")!;
    expect(q().disabled).toBe(false);
    await key(window, { key: "Escape" });
    expect([q().disabled, q().getAttribute("aria-label")]).toEqual([true, T.stopping]);
    await click(q());
    expect(hub.count("chat_steer")).toBe(0);
    expect(pane("a")!.querySelector(".queued")).not.toBeNull();
  });

  test("Codex never confirms: Rust stops it after its wait and the chat ends as Codex died, its text back in the box", async () => {
    const { hub, rowOf, boxOf, pane } = await shell([row("a")]);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "question A");
    await key(window, { key: "Escape" });
    await hub.reject("chat_send", "a", "process_died");
    expect(pane("a")!.querySelector("header .status")!.textContent).toBe(`Codex · ${T.status.ready}`);
    expect(pane("a")!.querySelector("[role=alert] h2")!.textContent).toBe(T.error.process_died.title);
    expect(boxOf("a").value).toBe("question A");
  });
});

describe("keys and the drawer", () => {
  // hiding the list from inside it: focus goes to the list button, never to the page (UX/UI, #56)
  for (const [how, narrowCase] of [["◫", false], ["⌘\\", false], ["◫", true], ["⌘\\", true], ["Esc", true]] as const) {
    test(`hiding the list with ${how} while focus is in it (${narrowCase ? "drawer" : "list shown"}): focus goes to the list button`, async () => {
      narrowNow = narrowCase;
      const { $, pane } = await shell([row("a")]);
      if (narrowCase) await click($("header .list-toggle"));
      const row0 = $("nav button.row")!;
      row0.focus();
      expect(document.activeElement).toBe(row0);
      if (how === "◫") await click($("nav .list-hide"));
      else await key(row0, how === "Esc" ? { key: "Escape" } : { key: "\\", metaKey: true });
      expect($("nav")).toBeNull();
      expect(document.activeElement).toBe(pane()!.querySelector("header .list-toggle"));
    });
  }

  /** A mouse click as WebKit does it: mousedown first, which moves focus to the page unless the button prevents it */
  async function mouseClick(el: HTMLElement) {
    await act(async () => {
      const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
      el.dispatchEvent(down);
      if (!down.defaultPrevented) (document.activeElement as HTMLElement | null)?.blur();
    });
    await click(el);
  }

  // a mouse click on ◫ or +: the press never takes focus (Tester, #57)
  for (const narrowCase of [false, true]) {
    const where = narrowCase ? "drawer at 420" : "list at 1200";
    test(`a mouse click on ◫ from a row (${where}): focus ends on the list button`, async () => {
      narrowNow = narrowCase;
      const { $, pane } = await shell([row("a")]);
      if (narrowCase) await click($("header .list-toggle"));
      $("nav button.row")!.focus();
      await mouseClick($("nav .list-hide")!);
      expect($("nav")).toBeNull();
      expect(document.activeElement).toBe(pane()!.querySelector("header .list-toggle"));
    });

    test(`a mouse click on ◫ while typing in the box (${where}): focus stays in the box`, async () => {
      narrowNow = narrowCase;
      const { $, boxOf } = await shell([row("a")]);
      if (narrowCase) await click($("header .list-toggle"));
      boxOf().focus();
      await mouseClick($("nav .list-hide")!);
      expect($("nav")).toBeNull();
      expect(document.activeElement).toBe(boxOf());
    });
  }

  test("no + button on either top row (owner, S9 round 4): ✎ แชตใหม่ in the bottom bar and ⌘N make a new chat", async () => {
    const { $, pane } = await shell([row("a")]);
    expect($(".new-chat")).toBeNull();
    await key(window, { key: "\\", metaKey: true });
    expect(pane()!.querySelector("header .new-chat")).toBeNull();
  });

  test("a mouse press on 🔍 never takes focus (WebKit, #57); the press on ✎ is an ordinary row", async () => {
    const { $ } = await shell([row("a")]);
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    $("nav .find")!.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true);
  });

  test("⌘\\ while focus is in the box hides the list and leaves focus in the box", async () => {
    const { $, boxOf } = await shell([row("a")]);
    boxOf().focus();
    await key(boxOf(), { key: "\\", metaKey: true });
    expect($("nav")).toBeNull();
    expect(document.activeElement).toBe(boxOf());
  });

  test("⌘N opens a new chat (once: a new chat stays the one), ⌘\\ hides and shows the list", async () => {
    const { hub, rowOf, newRow, $ } = await shell([row("a")]);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(2);
    await hub.resolve("chat_new");
    expect(newRow()!.getAttribute("aria-current")).toBe("true");
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(2);
    await key(window, { key: "\\", metaKey: true });
    expect($("nav")).toBeNull();
    expect($("header .chat-name")!.textContent).toBe(T.list.newChat);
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
    expect(hub.calls.filter(([c, a]) => c === "chat_release" && a?.chat === "c1")).toHaveLength(1); // let go once: hidden and idle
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

describe("the cap keeps text in flight (Tester, ed7490d)", () => {
  test("a chat with a steer waiting for its result is never dropped; once it settles, the steer, the queue and the draft come back in that order", async () => {
    const chats = ["a", "b", "c", "d", "e", "f", "g"];
    const { hub, rowOf, boxOf, pane, host } = await shell(chats.map((c) => row(c)));
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "question A");
    await type(boxOf("a"), "queued A");
    await key(boxOf("a"), { key: "Tab" });
    await send(boxOf("a"), "pending steer A");
    await type(boxOf("a"), "draft A");
    await click(pane("a")!.querySelector("button.stop"));
    await hub.reject("chat_send", "a", "stopped"); // the steer's result has not come yet
    for (const c of ["b", "c", "d", "e", "f"]) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
    }
    expect(pane("a")).not.toBeNull(); // still waiting for its steer: kept
    expect(host.querySelectorAll("section.pane")).toHaveLength(MAX_PANES);
    expect(hub.calls.some(([c, x]) => c === "chat_release" && x?.chat === "a")).toBe(false);
    await hub.reject("chat_steer", "a", "stopping");
    await click(rowOf("g")); // now a is the oldest quiet chat
    await hub.resolve("chat_open", "g");
    expect(pane("a")).toBeNull();
    expect(hub.calls.filter(([c, x]) => c === "chat_release" && x?.chat === "a")).toHaveLength(1);
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    expect(boxOf("a").value).toBe("pending steer A\n\nqueued A\n\ndraft A");
  });

  test("six chats answering, then one ends while another is open: the cap drops it at once", async () => {
    const chats = ["a", "b", "c", "d", "e", "f"];
    const { hub, rowOf, boxOf, pane, host } = await shell(chats.map((c) => row(c)));
    for (const c of chats) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
      await send(boxOf(c), `question ${c}`);
    }
    expect(host.querySelectorAll("section.pane")).toHaveLength(6); // all answering: none may go
    await hub.resolve("chat_send", "a", "answer a");
    expect(host.querySelectorAll("section.pane")).toHaveLength(MAX_PANES);
    expect(pane("a")).toBeNull();
    expect(hub.calls.filter(([c, x]) => c === "chat_release" && x?.chat === "a")).toHaveLength(1);
    expect(pane("f")).not.toBeNull();
  });

  test("a chat whose last turn failed is not dropped (its error stays on screen)", async () => {
    const chats = ["a", "b", "c", "d", "e", "f"];
    const { hub, rowOf, boxOf, pane } = await shell(chats.map((c) => row(c)));
    await click(rowOf("a"));
    await hub.resolve("chat_open", "a");
    await send(boxOf("a"), "q");
    await hub.reject("chat_send", "a", "turn_failed");
    for (const c of chats.slice(1)) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
    }
    expect(pane("a")!.querySelector("[role=alert]")).not.toBeNull();
    expect(pane("b")).toBeNull(); // the oldest quiet one went instead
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

/** `lateNew`: the window leaves its new chat before Codex has made it: chat_new answers after the switch (`after`),
 *  or in the same React batch as the switch, before or after the click (`batch`, `batch-first`) */
async function envFor(chats: string[], solo: string | null, maxPanes = MAX_PANES, lateNew: false | "after" | "batch" | "batch-first" = false): Promise<Env> {
  const hub = fakeHub();
  const host = await mountShell(hub, maxPanes);
  await hub.resolve("chat_list", undefined, { chats: (solo ? [solo] : chats).map((c) => row(c)), next: null });
  if (!lateNew || solo !== null) await hub.resolve("chat_new");
  const env: Env = { hub, host, solo, typed: new Map(), log: [], n: new Map() };
  if (lateNew && lateNew !== "after" && solo === null) await sameBatch(hub, dom(host).rowOf(chats[0])!, lateNew === "batch-first");
  // the first chat starts open; a chat alone opens when the window first switches to it
  else if (solo === null || solo === chats[0]) await click(dom(host).rowOf(chats[0]));
  if (lateNew && solo === null) {
    if (lateNew === "after") await hub.resolve("chat_new");
    // the new chat the window left, made late or not, is let go in Codex once (Tester, #53)
    expect(hub.calls.filter(([c, x]) => c === "chat_release" && x?.chat === "made-1"), "the left new chat").toHaveLength(1);
    expect(dom(host).pane("made-1")).toBeNull();
  }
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
    case "not_sent":
      // stopped before Codex took it: the turn goes and its message goes back in the box
      if (hub.has("chat_send", chat)) await hub.reject("chat_send", chat, "not_sent");
      return;
    case "stop_slow": {
      // Codex confirms the Stop late: the turn's pieces still come while the chat is stopping, then it ends stopped
      const turn = hub.turnOf(chat);
      if (turn === undefined) return;
      await hub.piece({ chat, turn, item: `m${turn}`, text: " SLOW" });
      await hub.reject("chat_send", chat, "stopped");
      return;
    }
    case "stop_late": {
      // an event of the stopped turn comes after its end: it must never show
      const turn = hub.turnOf(chat);
      if (turn === undefined) return;
      await hub.reject("chat_send", chat, "stopped");
      await hub.piece({ chat, turn, item: `m${turn}`, text: " LATE" });
      return;
    }
    case "queued_busy":
      if (hub.has("chat_send", chat)) await hub.reject("chat_send", chat, "busy"); // S7: the strip keeps waiting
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

/** The order of a round, with a switch to each chat before its first event (the screen asks to open it then), and
 *  a switch back before an owner step in a chat that is not the open one (the owner acts only in the open chat) */
function withOpens(mixed: Step[], chats: string[]): Step[] {
  const opened = new Set([chats[0]]);
  let open = chats[0];
  const to = (c: string): Step[] => (c === open ? [] : ((open = c), opened.add(c), [{ kind: "switch", to: c }]));
  return mixed.flatMap((s): Step[] => {
    if (s.kind === "switch") return to(s.to);
    if (s.kind === "rust" && !opened.has(s.chat)) return [...to(s.chat), s];
    if (s.kind === "owner") return [...to(s.chat), s];
    return [s];
  });
}

/** May the cap drop this chat now, as far as the screen shows: idle, no queue, no steer in flight, last turn no error */
/** Nothing running or about to send: what lets Codex unload a hidden chat */
function idleOnScreen(p: Element): boolean {
  const phase = p.querySelector(".status")!.getAttribute("data-phase");
  return (phase === "ready" || phase === "start_error") && !p.querySelector(".queued") && !p.querySelector("[data-pending]");
}

function quietOnScreen(p: Element): boolean {
  const phase = p.querySelector(".status")!.getAttribute("data-phase");
  const last = [...p.querySelectorAll("main .codex")].at(-1);
  return (phase === "ready" || phase === "start_error") && !p.querySelector(".queued") && !p.querySelector("[data-pending]") && !last?.querySelector(".err");
}

describe("a new chat Codex has not saved is never dropped by the cap (Security, #53 final round)", () => {
  const others = ["c1", "c2", "c3", "c4", "c5", "c6"];
  /** The ✎ แชตใหม่ row: the new chat Codex has not saved (S9: one at a time, no temporary rows) */
  const tempRow = (host: HTMLElement) => dom(host).newRow();

  test("new chat → Stop before Codex took it (not_sent) → open 6 other chats → back: the message and the draft are in the box", async () => {
    const { hub, host, rowOf, boxOf } = await shell(others.map((c) => row(c)));
    await send(boxOf(), "first question");
    await key(window, { key: "Escape" });
    await hub.reject("chat_send", "made-1", "not_sent");
    await type(boxOf(), `${boxOf().value}\n\nand a draft`);
    expect(dom(host).rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(others); // no history row
    for (const c of others) {
      await click(rowOf(c));
      await hub.resolve("chat_open", c);
    }
    expect(dom(host).pane("made-1")).not.toBeNull(); // still there, while hidden
    expect(tempRow(host)!.getAttribute("aria-current")).toBeNull();
    await click(tempRow(host));
    expect(boxOf().value).toBe("first question\n\nand a draft");
    expect(hub.calls.filter(([c, x]) => c === "chat_open" && x?.chat === "made-1")).toEqual([]); // never opened from Codex
    // the next send goes out in the same chat; once Codex takes it, it gets its row
    await send(boxOf(), boxOf().value);
    await hub.piece({ chat: "made-1", turn: 2, item: "m1", text: "ok" });
    expect(dom(host).rowsShown()[0].querySelector(".title")!.textContent).toBe("first question");
  });

  test("a new chat's first send fails with process_died while hidden: ■ ตอบไม่สำเร็จ on the ✎ row, and the dot and label on the list button", async () => {
    const { hub, host, rowOf, boxOf, marks, pane, $ } = await shell([row("b")]);
    await send(boxOf(), "lost question");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    await hub.reject("chat_send", "made-1", "process_died");
    expect(marks()).toEqual([`${NEW_ROW}:■`]);
    expect(boxOf("made-1").value).toBe("lost question");
    await key(window, { key: "\\", metaKey: true });
    expect($("nav")).toBeNull();
    expect(pane()!.querySelector("header .list-toggle .dot")).not.toBeNull();
    expect(pane()!.querySelector("header .list-toggle")!.getAttribute("aria-label")).toBe(T.list.toggle + T.list.marksError);
    await key(window, { key: "\\", metaKey: true });
    await click(tempRow(host));
    expect(marks()).toEqual([]); // seen
    expect(boxOf().value).toBe("lost question");
  });

  test("the open ✎ row, after not_sent, in the drawer: picking it closes the drawer and stays in that chat", async () => {
    narrowNow = true;
    const { hub, host, $, boxOf } = await shell([row("b")]);
    await send(boxOf(), "first question");
    await key(boxOf(), { key: "Escape" });
    await hub.reject("chat_send", "made-1", "not_sent");
    await click($("header .list-toggle"));
    await click(tempRow(host));
    expect($("nav")).toBeNull();
    expect(hub.count("chat_new")).toBe(1); // no other new chat
    expect(boxOf().value).toBe("first question");
  });

  for (const when of ["after not_sent", "while its send waits"] as const) {
    test(`the open ✎ row ${when}, list shown: picking it changes nothing`, async () => {
      const { hub, host, boxOf, pane } = await shell([row("b")]);
      await send(boxOf(), "first question");
      if (when === "after not_sent") {
        await key(window, { key: "Escape" });
        await hub.reject("chat_send", "made-1", "not_sent");
      }
      const before = pane()!.innerHTML;
      await click(tempRow(host));
      expect(hub.count("chat_new")).toBe(1); // no other new chat
      expect(dom(host).rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["b"]);
      expect(tempRow(host)!.getAttribute("aria-current")).toBe("true");
      expect(pane()!.getAttribute("data-chat")).toBe("made-1");
      expect(pane()!.innerHTML).toBe(before);
      expect(boxOf().value).toBe(when === "after not_sent" ? "first question" : "");
    });
  }

  test("one new chat at a time (S9): ⌘N or ✎ while the new chat waits for Codex goes back to it, no other chat_new; once saved, ⌘N makes a new one", async () => {
    const { hub, host, rowOf, boxOf, pane, newRow } = await shell([row("b")]);
    await send(boxOf(), "waiting question");
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    expect(newRow()!.querySelector(".meta")!.textContent).toBe(`■ ${T.list.working}`); // its first turn runs, hidden
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(1);
    expect(pane()!.getAttribute("data-chat")).toBe("made-1");
    expect(newRow()!.getAttribute("aria-current")).toBe("true");
    await click(rowOf("b"));
    await click(newRow());
    expect(hub.count("chat_new")).toBe(1);
    expect(pane()!.getAttribute("data-chat")).toBe("made-1");
    expect(hub.calls.filter(([c, x]) => c === "chat_open" && x?.chat === "made-1")).toEqual([]);
    await click(newRow()); // the open one: nothing changes
    expect(hub.count("chat_new")).toBe(1);
    await hub.resolve("chat_send", "made-1", "answer");
    expect(rowOf("waiting question")).not.toBeNull(); // saved: its own row now
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(2);
    void host;
  });

  test("one new chat at a time: after not_sent, ⌘N from another chat goes back to it with its message and draft", async () => {
    const { hub, rowOf, boxOf } = await shell([row("b")]);
    await send(boxOf(), "first question");
    await key(window, { key: "Escape" });
    await hub.reject("chat_send", "made-1", "not_sent");
    await type(boxOf(), `${boxOf().value}\n\nand a draft`);
    await click(rowOf("b"));
    await hub.resolve("chat_open", "b");
    await key(window, { key: "n", metaKey: true });
    expect(hub.count("chat_new")).toBe(1);
    expect(boxOf().value).toBe("first question\n\nand a draft");
  });

  test("the row is named by the message Codex took, not by one stopped before it took it", async () => {
    const { hub, boxOf, rowsShown } = await shell([row("b")]);
    await send(boxOf(), "question A");
    await key(window, { key: "Escape" });
    await hub.reject("chat_send", "made-1", "not_sent");
    await send(boxOf(), "question B"); // written over the message that came back
    await hub.resolve("chat_send", "made-1", "answer B");
    expect(rowsShown().map((b) => b.querySelector(".title")!.textContent)).toEqual(["question B", "b"]);
  });

  test("seeded: a new chat ends not_sent, stopped or done, then 0–7 other chats open under caps of 1–5; nothing it had is lost", async () => {
    for (let run = 0; run < 60; run++) {
      const r = random(9000 + run);
      const cap = 1 + Math.floor(r() * 5);
      const end = (["not_sent", "not_sent", "stopped", "done"] as const)[Math.floor(r() * 4)];
      const visits = Math.floor(r() * 8);
      const why = `run ${run}: cap ${cap}, ${end}, ${visits} other chats`;
      const hub = fakeHub();
      const host = await mountShell(hub, cap);
      await hub.resolve("chat_list", undefined, { chats: others.map((c) => row(c)), next: null });
      await hub.resolve("chat_new");
      const d = dom(host);
      await send(d.boxOf(), "first question");
      if (end !== "not_sent") await hub.piece({ chat: "made-1", turn: 1, item: "m1", text: "partial" });
      if (end === "done") await hub.resolve("chat_send", "made-1", "partial answer");
      else {
        await key(window, { key: "Escape" });
        await hub.reject("chat_send", "made-1", end);
      }
      await type(d.boxOf(), d.boxOf().value === "" ? "a draft" : `${d.boxOf().value}\n\na draft`);
      const box = d.boxOf().value;
      for (let i = 0; i < visits; i++) {
        const c = others[Math.floor(r() * others.length)];
        if (d.pane(c)?.hidden === false) continue;
        await click(d.rowOf(c));
        if (hub.has("chat_open", c)) await hub.resolve("chat_open", c);
      }
      const saved = end !== "not_sent";
      if (!saved) {
        expect(d.pane("made-1"), why).not.toBeNull(); // the cap never dropped it
        if (visits > 0 && tempRow(host) && d.pane("made-1")!.hidden) await click(tempRow(host));
      } else {
        expect(d.rowOf("first question"), why).not.toBeNull(); // saved: it has its row
        if (d.pane("made-1")?.hidden !== false) await click(d.rowOf("first question"));
        if (hub.has("chat_open", "made-1")) await hub.resolve("chat_open", "made-1");
      }
      expect(d.boxOf("made-1").value, why).toBe(box);
      if (!saved) expect(hub.calls.filter(([c, x]) => c === "chat_open" && x?.chat === "made-1"), why).toEqual([]);
      await act(async () => roots.pop()!.root.unmount());
    }
  });
});

describe("S8 seeded orders on the screen", () => {
  test(`${RUNS} rounds with a cap of 1 chat (property 4): only quiet chats go, the cap holds once one is quiet, a dropped chat keeps its box`, async () => {
    let dropped = 0;
    let reopened = 0;
    let unloaded = 0;
    for (let run = 0; run < RUNS; run++) {
      const { seed, chats, order: mixed } = round(20261203 + run);
      const order = withOpens(mixed, chats);
      const why = (n: number, extra = "") => `seed ${seed}, step ${n} ${JSON.stringify(order[n] ?? null)} ${extra}`;
      const all = await envFor(chats, null, 1, ([false, "after", "batch", "batch-first"] as const)[run % 4]);
      const solos = new Map<string, Env>();
      for (const c of chats) solos.set(c, await envFor(chats, c));
      const gone = new Set<string>(); // dropped at least once
      // reopened once: the fake Codex gives no saved turns back, so from here on it may differ from the chat alone
      const diverged = new Set<string>();
      let releases = 0;
      for (const [n, step] of order.entries()) {
        const wasThere = step.kind === "switch" && dom(all.host).pane(step.to) !== null;
        const kept = chats.filter((c) => dom(all.host).pane(c) !== null);
        await apply(all, step, chats);
        if (step.kind === "switch" && !wasThere && gone.has(step.to) && all.hub.has("chat_open", step.to)) {
          // reopened after the cap dropped it: Codex gives it back; the box has what it had
          await all.hub.resolve("chat_open", step.to, { chat: step.to, loaded: false, turns: [], lastTurn: all.hub.turnsOf(step.to) });
          if (!diverged.has(step.to)) {
            expect(dom(all.host).boxOf(step.to).value, why(n, `the box of ${step.to} after it came back`)).toBe(dom(solos.get(step.to)!.host).boxOf(step.to).value);
            reopened++;
          }
          diverged.add(step.to);
        }
        const touched = step.kind === "crash" ? chats : step.kind === "switch" ? [step.to] : [step.chat];
        for (const c of touched) await apply(solos.get(c)!, step, chats);
        // every chat the window let go of was quiet then (the same chat alone shows it)
        for (const c of kept) {
          if (dom(all.host).pane(c) !== null) continue;
          const p = dom(solos.get(c)!.host).pane(c);
          if (!diverged.has(c) && p) expect(quietOnScreen(p), why(n, `${c} dropped while not quiet: ${view(solos.get(c)!, c)}`)).toBe(true);
          gone.add(c);
          dropped++;
        }
        // unloading: Codex is told to let go only of a chat that is gone from the screen, or hidden and idle
        const calls = all.hub.calls.filter(([cmd]) => cmd === "chat_release");
        for (const [, args] of calls.slice(releases)) {
          const c = String(args?.chat);
          if (!chats.includes(c)) continue; // the unsent new chat of the start
          const p = dom(all.host).pane(c);
          if (p) expect(p.hasAttribute("hidden") && idleOnScreen(p), why(n, `${c} released while open or busy`)).toBe(true);
          unloaded++;
        }
        releases = calls.length;
        // the cap holds as soon as a chat other than the open one is quiet
        const panes = [...all.host.querySelectorAll("section.pane")];
        // (a steer in flight is not on screen when its turn went with not_sent: its text comes back to the box later)
        const steering = (p: Element) => all.hub.has("chat_steer", p.getAttribute("data-chat") ?? "");
        if (panes.length > 1) for (const p of panes.filter((x) => x.hasAttribute("hidden"))) expect(quietOnScreen(p) && !steering(p), why(n, "over the cap with a quiet chat")).toBe(false);
        // chats never dropped still equal themselves alone
        for (const c of touched) if (step.kind !== "switch" && !gone.has(c)) expect(view(all, c), why(n, `chat ${c}`)).toBe(view(solos.get(c)!, c));
      }
      for (const { root, host } of roots.splice(0)) {
        await act(async () => root.unmount());
        host.remove();
      }
    }
    if (RUNS >= 250) {
      expect(dropped).toBeGreaterThan(RUNS / 2);
      expect(unloaded).toBeGreaterThan(dropped);
      expect(reopened).toBeGreaterThan(RUNS / 10);
    }
  }, 600_000);

  test(`${RUNS} rounds of 2–3 chats: each chat as if alone (1, 3), nothing lost (2), marks (5)`, async () => {
    let compared = 0;
    let marked = 0;
    for (let run = 0; run < RUNS; run++) {
      const { seed, chats, order: mixed } = round(20261203 + run);
      const order = withOpens(mixed, chats);
      const r = random(seed ^ 0x5eed);
      const why = (n: number, extra = "") => `seed ${seed}, step ${n} ${JSON.stringify(order[n] ?? null)} ${extra}`;
      const all = await envFor(chats, null, MAX_PANES, ([false, "after", "batch", "batch-first"] as const)[run % 4]);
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
        expect(shown(all, c), why(order.length, "an event of a stopped turn came late")).not.toContain("LATE");
      }
      // property 5: marks exactly as the rule says, on the order that really happened
      // a chat answering again (its queue sent in the background) shows ■ กำลังทำงาน instead (answers.md 1)
      const want = [...marksAtEnd(all.log, chats)].filter((c) => !all.hub.has("chat_send", c)).sort();
      for (const c of chats) {
        const meta = dom(all.host).rowOf(c)?.querySelector(".meta")?.textContent ?? "";
        expect(meta.includes(T.status.working), why(order.length, `working ${c}`)).toBe(all.hub.has("chat_send", c) && dom(all.host).rowOf(c) !== null);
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

// ---------- S9: search (docs/stories/S9-search.md) ----------

async function typeIn(field: HTMLInputElement, value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => {
    set.call(field, value);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
}
/** The start of the no-match line, before the search text */
const NO_MATCH = T.search.noMatch("\u0000").split("\u0000")[0];
const fieldOf = (host: HTMLElement) => host.querySelector<HTMLInputElement>("nav input[type=search]");
/** The search field, opened from 🔍 in the bottom bar if it is not open (S9 direction 1) */
async function field(host: HTMLElement) {
  if (!fieldOf(host)) await click(host.querySelector("nav .chats-bottom .find"));
  return fieldOf(host)!;
}
/** Saved rows shown (not temporary rows), by title */
const savedShown = (host: HTMLElement) => [...host.querySelectorAll("nav section button.row .title")].map((t) => t.textContent);
const notes = (host: HTMLElement) => [...host.querySelectorAll("nav .list-note")].map((n) => n.textContent);
const statusOf = (host: HTMLElement) => host.querySelector("nav .sr[role=status]")!.textContent;
/** `n` saved chats, newest first, 50 a page as Rust gives them: page i is asked with cursor `p{i}` */
const many = (n: number, title = (i: number) => `Chat ${i}`) => Array.from({ length: n }, (_, i) => row(`c${i}`, Math.min(i, 9), title(i)));
const pageOf = (all: ChatRow[], i: number) => ({ chats: all.slice(i * 50, i * 50 + 50), next: i * 50 + 50 < all.length ? `p${i + 1}` : null });
async function pagedShell(all: ChatRow[]) {
  const hub = fakeHub();
  const host = await mountShell(hub);
  await hub.resolve("chat_list", undefined, pageOf(all, 0));
  await hub.resolve("chat_new");
  return { hub, host, ...dom(host) };
}
const pending = (hub: Hub) => hub.pending.filter((p) => p.cmd === "chat_list").map((p) => p.args.cursor);

describe("S9 search", () => {
  test("typing filters the loaded rows at once (trimmed, any case); the first letter loads the rest once; a later page adds only matches; clearing brings the list back without asking again", async () => {
    const all = many(120, (i) => (i === 3 ? "Apple pie" : i === 113 ? "apple crumble" : `Chat ${i}`));
    const { hub, host } = await pagedShell(all);
    await typeIn(await field(host), "  APPLE ");
    expect(savedShown(host)).toEqual(["Apple pie"]); // at once, from page 1
    expect(pending(hub)).toEqual(["p1"]);
    expect(statusOf(host)).toBe(""); // not before every page
    await hub.resolve("chat_list", undefined, pageOf(all, 1));
    expect(pending(hub)).toEqual(["p2"]);
    await hub.resolve("chat_list", undefined, pageOf(all, 2));
    expect(savedShown(host)).toEqual(["Apple pie", "apple crumble"]);
    expect(statusOf(host)).toBe(T.search.found(2));
    expect(hub.count("chat_list")).toBe(3);
    await click(host.querySelector("nav .search button.clear"));
    expect(savedShown(host)).toHaveLength(120); // all loaded pages stay
    expect(host.querySelector("nav button.more")).toBeNull(); // nothing left to load
    await typeIn(await field(host), "chat 11");
    expect(savedShown(host)).toEqual(["Chat 11", ...Array.from({ length: 10 }, (_, i) => `Chat ${110 + i}`).filter((t) => t !== "Chat 113")]); // 113 is the crumble
    expect(hub.count("chat_list")).toBe(3); // once per session: never asked again
  });

  test("a chat on page 3 of 120 is found; กำลังค้น while nothing matched, never ไม่พบ before the last page; empty headings hidden", async () => {
    const all = many(120, (i) => (i === 117 ? "หาฉันให้เจอ" : `Chat ${i}`));
    const { hub, host } = await pagedShell(all);
    await typeIn(await field(host), "หาฉัน");
    expect(notes(host)).toEqual([T.search.loading]);
    expect(host.querySelectorAll("nav section")).toHaveLength(0); // no heading without rows
    await hub.resolve("chat_list", undefined, pageOf(all, 1));
    expect(notes(host)).toEqual([T.search.loading]);
    expect(host.textContent).not.toContain(NO_MATCH);
    await hub.resolve("chat_list", undefined, pageOf(all, 2));
    expect(savedShown(host)).toEqual(["หาฉันให้เจอ"]);
    expect(notes(host)).toEqual([]);
    expect([...host.querySelectorAll("nav section h3")].map((h) => h.textContent)).toEqual([T.list.group.earlier]);
    expect(statusOf(host)).toBe(T.search.found(1));
  });

  test("no match once every page is loaded: the line with the text as typed; the field keeps its text", async () => {
    const { host, rowsShown } = await shell([row("a"), row("b", 1)]);
    await typeIn(await field(host), " zz ");
    expect(notes(host)).toEqual([T.search.noMatch("zz")]);
    expect(statusOf(host)).toBe(T.search.noMatch("zz"));
    expect(rowsShown()).toEqual([]);
    expect(host.querySelectorAll("nav section")).toHaveLength(0);
    expect(fieldOf(host)!.value).toBe(" zz ");
    expect(host.textContent).not.toContain(EMPTY_LIST);
  });

  test("loading the rest fails: what matched stays, the fail line under it, ลองอีกครั้ง asks the same page again", async () => {
    const all = many(80, (i) => (i === 70 ? "Chat later" : `Chat ${i}`));
    const { hub, host } = await pagedShell(all);
    await typeIn(await field(host), "chat 1");
    await hub.reject("chat_list", undefined, "timeout");
    const alert = host.querySelector("nav [role=alert]")!;
    expect(alert.textContent).toBe(T.search.failed + T.error.retry);
    expect(alert.compareDocumentPosition(host.querySelector("nav section:last-of-type")!) & Node.DOCUMENT_POSITION_PRECEDING).toBeTruthy(); // under the rows
    expect(savedShown(host)).toEqual(["Chat 1", ...Array.from({ length: 10 }, (_, i) => `Chat ${10 + i}`)]);
    expect(host.textContent).not.toContain(T.list.failed); // the list's own error is not used
    expect(statusOf(host)).toBe("");
    expect(pending(hub)).toEqual([]); // no retry by itself
    await click(alert.querySelector("button.act"));
    expect(pending(hub)).toEqual(["p1"]);
    await typeIn(await field(host), "chat later");
    await hub.resolve("chat_list", undefined, pageOf(all, 1));
    expect(savedShown(host)).toEqual(["Chat later"]);
    expect(host.querySelector("nav [role=alert]")).toBeNull();
  });

  test("clearing after a failure starts a new session: the next letter tries again", async () => {
    const all = many(60);
    const { hub, host } = await pagedShell(all);
    await typeIn(await field(host), "x");
    await hub.reject("chat_list", undefined, "process_died");
    await key(await field(host), { key: "Escape" });
    expect(fieldOf(host)!.value).toBe("");
    expect(host.querySelector("nav [role=alert]")).toBeNull();
    expect(host.querySelector("nav button.more")).not.toBeNull(); // the list's paging is back
    await typeIn(await field(host), "y");
    expect(pending(hub)).toEqual(["p1"]);
    expect(host.querySelector("nav button.more")).toBeNull(); // hidden while searching
  });

  test("a page of a search already cleared fails late: no fail line, and the next search asks again", async () => {
    const { hub, host } = await pagedShell(many(60));
    await typeIn(await field(host), "x");
    await typeIn(await field(host), "");
    await hub.reject("chat_list", undefined, "timeout");
    await typeIn(await field(host), "y");
    expect(host.querySelector("nav [role=alert]")).toBeNull();
    expect(pending(hub)).toEqual(["p1"]);
  });

  test("ดูแชตก่อนหน้านี้ then typing at once: one page on its way at a time, no row twice", async () => {
    const all = many(120);
    const { hub, host } = await pagedShell(all);
    await click(host.querySelector("nav button.more"));
    await typeIn(await field(host), "chat");
    expect(pending(hub)).toEqual(["p1"]);
    await hub.resolve("chat_list", undefined, pageOf(all, 1));
    await hub.resolve("chat_list", undefined, pageOf(all, 2));
    expect(savedShown(host)).toHaveLength(120);
    expect(new Set(savedShown(host)).size).toBe(120);
  });

  test("the bottom bar: ✎ แชตใหม่ ⌘N and 🔍; 🔍 turns it into the field, with focus in it", async () => {
    const { host, newRow } = await shell([row("a")]);
    expect(fieldOf(host)).toBeNull();
    expect(newRow()!.title).toBe(T.list.newChatTitle);
    const find = host.querySelector<HTMLButtonElement>("nav .chats-bottom .find")!;
    expect([find.getAttribute("aria-label"), find.title]).toEqual([T.search.open, T.search.openTitle]);
    await click(find);
    expect(document.activeElement).toBe(fieldOf(host));
    expect(newRow()).toBeNull(); // the field takes the bar
    expect(host.querySelector("nav .find")).toBeNull();
  });

  test("⌘F shows a hidden list and opens the field with focus in it; ⌘F in the field selects its text", async () => {
    const { host, $ } = await shell([row("a")]);
    await key(window, { key: "\\", metaKey: true });
    expect($("nav")).toBeNull();
    const e = await key(window, { key: "f", metaKey: true });
    expect(e.defaultPrevented).toBe(true);
    expect(document.activeElement).toBe(fieldOf(host));
    await typeIn(await field(host), "abc");
    fieldOf(host)!.setSelectionRange(3, 3);
    await key(await field(host), { key: "f", metaKey: true });
    expect([fieldOf(host)!.selectionStart, fieldOf(host)!.selectionEnd]).toEqual([0, 3]);
  });

  test("at ≤ 560 px ⌘F opens the drawer with focus in the field; Esc on the empty field closes the field and the drawer, focus goes to the box", async () => {
    narrowNow = true;
    const { host, $, boxOf } = await shell([row("a")]);
    await key(boxOf(), { key: "f", metaKey: true });
    expect($("nav.drawer")).not.toBeNull();
    expect(document.activeElement).toBe(fieldOf(host));
    await typeIn(await field(host), "a");
    await key(await field(host), { key: "Escape" });
    expect($("nav.drawer")).not.toBeNull(); // the first Esc only clears
    expect(fieldOf(host)!.value).toBe("");
    await key(fieldOf(host)!, { key: "Escape" });
    expect($("nav")).toBeNull();
    expect(document.activeElement).toBe(boxOf());
  });

  test("Esc in the field never stops a turn, also while the open chat is answering; at 1200 px the empty field's Esc goes to the box and the list stays", async () => {
    const { hub, host, $, boxOf } = await shell([row("a")]);
    await send(boxOf(), "question");
    expect(boxOf().closest("section")!.querySelector(".status")!.getAttribute("data-phase")).toBe("working");
    await typeIn(await field(host), "q");
    await key(fieldOf(host)!, { key: "Escape" });
    await key(fieldOf(host)!, { key: "Escape" });
    expect(hub.count("chat_stop")).toBe(0);
    expect($("nav")).not.toBeNull();
    expect(fieldOf(host)).toBeNull(); // the bar is back: ✎ แชตใหม่ and 🔍
    expect($("nav .chats-bottom .find")).not.toBeNull();
    expect(document.activeElement).toBe(boxOf());
    await key(boxOf(), { key: "Escape" }); // out of the field, Esc still stops (S4)
    expect(hub.count("chat_stop")).toBe(1);
  });

  test("× turns the bar back (the text cleared, every row shown), focus on 🔍; a mouse press on it keeps focus", async () => {
    const { host, newRow } = await shell([row("a"), row("b")]);
    await typeIn(await field(host), "a");
    expect(savedShown(host)).toEqual(["a"]);
    const x = host.querySelector<HTMLButtonElement>("nav .search button.clear")!;
    expect(x.getAttribute("aria-label")).toBe(T.search.close);
    const down = new MouseEvent("mousedown", { bubbles: true, cancelable: true });
    x.dispatchEvent(down);
    expect(down.defaultPrevented).toBe(true); // WebKit would move focus to the page (#57)
    await click(x);
    expect(fieldOf(host)).toBeNull();
    expect(savedShown(host)).toEqual(["a", "b"]);
    expect(newRow()).not.toBeNull();
    expect(document.activeElement).toBe(host.querySelector("nav .find"));
    expect((await field(host)).value).toBe(""); // opened again: empty
  });

  test("Enter opens the first match; ↓ moves focus to it; with no match Enter does nothing", async () => {
    const { hub, host, pane } = await shell([row("a", 0, "alpha"), row("b", 0, "beta"), row("c", 0, "gamma")]);
    await typeIn(await field(host), "ta");
    await key(await field(host), { key: "ArrowDown" });
    expect(document.activeElement?.querySelector(".title")?.textContent).toBe("beta");
    await typeIn(await field(host), "zz");
    await key(await field(host), { key: "Enter" });
    expect(hub.count("chat_open")).toBe(0);
    await typeIn(await field(host), "MMA");
    await key(await field(host), { key: "Enter" });
    expect(hub.calls.filter(([c]) => c === "chat_open")).toEqual([["chat_open", { chat: "c" }]]);
    expect(pane()!.getAttribute("data-chat")).toBe("c");
    expect(host.querySelector("nav button.row[aria-current=true] .title")!.textContent).toBe("gamma"); // the open row, still matching
  });

  test("a chat that gets its row while a search is open shows only if it matches; marks stay", async () => {
    const { hub, host, boxOf, rowOf, marks } = await shell([row("b", 0, "beta")]);
    await typeIn(await field(host), "beta");
    expect(dom(host).rowsShown().map((x) => x.querySelector(".title")!.textContent)).toEqual(["beta"]);
    await send(boxOf(), "hello world");
    await click(rowOf("beta"));
    await hub.resolve("chat_open", "b");
    await hub.resolve("chat_send", "made-1", "hi");
    expect(savedShown(host)).toEqual(["beta"]); // "hello world" got its row, but does not match
    await typeIn(await field(host), "WORLD");
    expect(savedShown(host)).toEqual(["hello world"]);
    expect(marks()).toEqual(["hello world:●"]);
  });
});

describe("S9 seeded: random typing and clearing mixed with S8 events", () => {
  /** Older chats, on pages 1–3 of the plain list: page 1 has the round's chats and EXTRA[0..10] */
  const EXTRA = Array.from({ length: 70 }, (_, i) => row(`x${i}`, 3 + (i % 5), ["chat-1 notes", "Apple pie", "แกงเขียวหวาน", "CHAT-0 again", "", "plain"][i % 6] + (i % 6 === 4 ? "" : ` ${i}`)));
  const PAGES: Record<string, { chats: ChatRow[]; next: string | null }> = { p1: { chats: EXTRA.slice(10, 60), next: "p2" }, p2: { chats: EXTRA.slice(60), next: null } };
  const WORDS = ["c", "chat-1", "CHAT", " hat-2 ", "apple", "แกง", T.list.untitled, "zz", "-", "6", ""];
  const shownTitleOf = (title: string) => title || T.list.untitled;
  const hit = (title: string, q: string) => q.trim() === "" || title.toLocaleLowerCase().includes(q.trim().toLocaleLowerCase());

  async function twin(chats: string[]): Promise<Env> {
    const hub = fakeHub();
    const host = await mountShell(hub);
    await hub.resolve("chat_list", undefined, { chats: [...chats.map((c) => row(c)), ...EXTRA.slice(0, 10)], next: "p1" });
    await hub.resolve("chat_new");
    await click(dom(host).rowOf(chats[0]));
    return { hub, host, solo: null, typed: new Map(), log: [], n: new Map() };
  }

  test(`${RUNS} rounds: the rows shown are the matching subset of the full list, marks unchanged, no chat changes, Esc never stops`, async () => {
    const seen = { loading: 0, no_match: 0, failed: 0, found: 0, filtered: 0 };
    for (let run = 0; run < RUNS; run++) {
      const { seed, chats, order: mixed } = round(20261204 + run);
      const order = withOpens(mixed, chats);
      const r = random(seed ^ 0x59);
      const why = (n: number, extra = "") => `seed ${seed}, step ${n} ${JSON.stringify(order[n] ?? null)} ${extra}`;
      const plain = await twin(chats); // the same window, never searched
      const env = await twin(chats);
      const open = () => fieldOf(env.host);
      let q = "";
      let failed = false;
      let served = 10; // EXTRA rows the searched window has
      let lastAll = false;
      for (const [n, step] of order.entries()) {
        // the owner clears the search when the row they want is hidden by it
        if (step.kind === "switch" && dom(plain.host).rowOf(step.to) && !dom(env.host).rowOf(step.to)) {
          await click(env.host.querySelector("nav .search button.clear")); // × turns the bar back
          q = "";
          failed = false;
        }
        await apply(plain, step, chats);
        await apply(env, step, chats);
        // 0–2 search actions after each step
        for (let k = Math.floor(r() * 3); k > 0; k--) {
          const pick = r();
          const page = env.hub.pending.find((p) => p.cmd === "chat_list");
          if (pick < 0.35) {
            q = WORDS[Math.floor(r() * WORDS.length)];
            await typeIn(await field(env.host), q); // opens the field from 🔍 first if the bar is back
          } else if (pick < 0.45 && open()) {
            await key(open()!, { key: "Escape" }); // clears the text, or turns the empty field back into the bar
            q = "";
          } else if (pick < 0.5 && open()) {
            await click(env.host.querySelector("nav .search button.clear"));
            q = "";
          } else if (pick < 0.55) {
            await key(window, { key: "f", metaKey: true });
            expect(document.activeElement, why(n, "⌘F")).toBe(open());
            // both windows share this page's keys: the plain one turns its empty field back (it never searches)
            const px = plain.host.querySelector("nav .search button.clear");
            if (px) await click(px);
          } else if (pick < 0.6 && open()) {
            await key(open()!, { key: "ArrowDown" });
          } else if (pick < 0.8 && page) {
            const cursor = String(page.args.cursor);
            await env.hub.resolve("chat_list", undefined, PAGES[cursor]);
            served += PAGES[cursor].chats.length;
          } else if (pick < 0.9 && page) {
            await env.hub.reject("chat_list", undefined, "timeout");
            failed = q.trim() !== ""; // a cleared search's page failing: the next search asks again
          } else if (failed) {
            const retry = env.host.querySelector<HTMLButtonElement>("nav [role=alert] button.act");
            if (retry) {
              await click(retry);
              failed = false;
            }
          }
          if (q === "") failed = false;
        }
        const ctx = `q=${JSON.stringify(q)} served=${served} failed=${failed}`;
        // nothing in any chat changes, and Esc in the field never sent a Stop
        for (const c of chats) expect(view(env, c), why(n, `chat ${c} ${ctx}`)).toBe(view(plain, c));
        expect(env.hub.count("chat_stop"), why(n, ctx)).toBe(plain.hub.count("chat_stop"));
        // rows: the matching subset, in order, of the full list (the plain one plus the pages the search loaded)
        const full = [...savedShown(plain.host), ...EXTRA.slice(10, served).map((x) => shownTitleOf(x.title))];
        expect(savedShown(env.host), why(n, ctx)).toEqual(full.filter((t) => hit(t!, q)));
        // the bottom bar: the field, or the ✎ row as on the plain list (current, working, marks)
        const fresh = (h: HTMLElement) => h.querySelector("nav .new-row")?.outerHTML ?? null;
        if (open()) expect(fresh(env.host), why(n, ctx)).toBeNull();
        else expect(fresh(env.host), why(n, `the ✎ row ${ctx}`)).toBe(fresh(plain.host));
        expect(q === "" || open() !== null, why(n, `text with the field closed ${ctx}`)).toBe(true);
        for (const s of env.host.querySelectorAll("nav section")) expect(s.querySelectorAll("button.row").length, why(n, "an empty heading")).toBeGreaterThan(0);
        // marks and ■ กำลังทำงาน: as on the plain list, on the rows that match
        const metaOf = (h: HTMLElement) => new Map([...h.querySelectorAll("nav section button.row")].map((b) => [b.querySelector(".title")!.textContent, b.querySelector(".meta")!.textContent]));
        const plainMeta = metaOf(plain.host);
        for (const [t, m] of metaOf(env.host)) if (chats.includes(t!)) expect(m, why(n, `meta of ${t} ${ctx}`)).toBe(plainMeta.get(t));
        expect(dom(env.host).marks(), why(n, `marks ${ctx}`)).toEqual(dom(plain.host).marks().filter((m) => (m.startsWith(`${NEW_ROW}:`) ? !open() : hit(m.slice(0, m.lastIndexOf(":")), q))));
        // the lines and the status
        const all = served === 70;
        const shown = savedShown(env.host).length;
        const on = q.trim() !== "";
        const want = !on ? [] : failed ? [FAILED_NOTE + T.error.retry] : shown > 0 ? [] : all ? [T.search.noMatch(q)] : [LOADING_NOTE];
        expect(notes(env.host), why(n, ctx)).toEqual(want);
        expect(statusOf(env.host), why(n, ctx)).toBe(on && all && !failed ? (shown > 0 ? T.search.found(shown) : T.search.noMatch(q)) : "");
        if (on && !all && !failed) expect(env.host.querySelector("nav")!.textContent, why(n, ctx)).not.toContain(NO_MATCH);
        // a page is on its way exactly while searching with pages left and no failure (one at a time)
        expect(pending(env.hub).length, why(n, ctx)).toBe(on && !all && !failed ? 1 : env.hub.pending.some((p) => p.cmd === "chat_list") ? 1 : 0);
        if (on) {
          seen.filtered++;
          if (want[0] === LOADING_NOTE) seen.loading++;
          else if (want[0] === FAILED_NOTE + T.error.retry) seen.failed++;
          else if (want.length === 1) seen.no_match++;
          else if (all) seen.found++;
        }
        lastAll = all;
      }
      void lastAll;
      for (const { root, host } of roots.splice(0)) {
        await act(async () => root.unmount());
        host.remove();
      }
    }
    if (RUNS >= 250) for (const [k, v] of Object.entries(seen)) expect(v, `coverage of ${k}`).toBeGreaterThan(RUNS / 5);
  }, 600_000);
});
