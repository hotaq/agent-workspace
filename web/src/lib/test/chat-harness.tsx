// The harness of the chat list's web tests (S8, S9): a fake Tauri hub for many chats, the window, DOM helpers, and the
// seeded test's screen driver. Shared by Chats.test.tsx and the seeded tests, which run in files of their own so the
// test runner runs them side by side (S9: the test time). ".test." in its name: test code, which the source checks
// skip; not "*.test.tsx", so it is not run as a test file. A fake Tauri stands in for Rust; never real Codex.
import { act } from "react";
import { createRoot, type Root } from "react-dom/client";
import { afterEach, beforeEach, expect, vi } from "vitest";
import { App, MAX_PANES } from "../../app/Chats.tsx";
import { type Api, type ChatRow, type HistoryTurn, PIECE } from "../../features/chat/chat.ts";
import { type Step } from "./chat-schedule.ts";
import { searchKey } from "../../features/chats/search.ts";
import { T } from "../../copy/strings.ts";

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

(globalThis as { IS_REACT_ACT_ENVIRONMENT?: boolean }).IS_REACT_ACT_ENVIRONMENT = true;

export const RUNS = Number(process.env.S8_RUNS ?? 250);

export type Call = { cmd: string; args: Record<string, unknown>; resolve: (v: unknown) => void; reject: (e: unknown) => void; turn?: number };

/** Rust for many chats: every command waits until the test settles it; `chat_send` numbers turns per chat. */
/** `bots`: the test answers `bot_*` itself; without it they wait for ever (Default alone, as before the first bot) */
export function fakeHub(bots = false) {
  const calls: [string, Record<string, unknown> | undefined][] = [];
  const pending: Call[] = [];
  const handlers = new Set<(e: { payload: unknown }) => void>();
  /** listeners of other events (S11 `chat://suggestion`), by name */
  const others = new Map<string, Set<(e: { payload: unknown }) => void>>();
  const turns = new Map<string, number>();
  /** chat_send calls per chat so far (what Rust's `lastTurn` would say) */
  const turnsOf = (chat: string) => turns.get(chat) ?? 0;
  let made = 0;
  const api: Api = {
    invoke: <T,>(cmd: string, args?: Record<string, unknown>) => {
      if (args?.archived === true && (cmd === "chat_list" || cmd === "chat_folders")) {
        return Promise.resolve({ chats: [], next: null, partial: false } as T);
      }
      if (cmd === "chat_capabilities") return Promise.resolve({ codex: "midturn", claude: "queue" } as T); // S24: what Rust says; not a call the tests count
      if (cmd === "default_folder") return Promise.resolve(null as T); // S35: Default has no folder of its own here; not a call the tests count
      if (cmd === "models_list" || cmd === "chat_model") return Promise.reject({ kind: "internal" }); // S14: these tests have no model list (the picker has its own tests)
      if (!bots && cmd.startsWith("bot_")) return new Promise<T>(() => {}); // S33: not a call the tests count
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
      const h = handler as (e: { payload: unknown }) => void;
      if (event !== PIECE) {
        const set = others.get(event) ?? others.set(event, new Set()).get(event)!;
        set.add(h);
        return () => set.delete(h);
      }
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
    emit: async (event: string, payload: Record<string, unknown>) => act(async () => others.get(event)?.forEach((h) => h({ payload }))),
  };
}
export type Hub = ReturnType<typeof fakeHub>;

export const roots: { root: Root; host: HTMLElement }[] = [];
export async function mountShell(hub: Hub, maxPanes = MAX_PANES, allowClaude = false, settings?: { sidebarOpen: boolean }) {
  const host = document.createElement("div");
  document.body.append(host);
  const root = createRoot(host);
  roots.push({ root, host });
  await act(async () => root.render(<App api={hub.api} maxPanes={maxPanes} allowClaude={allowClaude} settings={settings} />));
  return host;
}
export const at = (x: number, h = 12) => Math.floor(new Date(2026, 11, 3, h, 0).getTime() / 1000) - x * 86_400; // x days before 3 Dec 2026
export const row = (chat: string, days = 0, title = chat): ChatRow => ({ chat, title, createdAt: at(days), updatedAt: at(days) });

/** S10: the saved folder chats came (none): until they come, a search never says "No chats match" */
export const NO_FOLDERS = { chats: [], partial: false };
/** The window with a list of `rows`, the new chat made, the list loaded; `folders`: what `chat_folders` answers
 *  (null: it is left waiting) */
export async function shell(rows: ChatRow[] = [], folders: object | null = NO_FOLDERS) {
  const hub = fakeHub();
  const host = await mountShell(hub);
  await hub.resolve("chat_list", undefined, { chats: rows, next: null });
  await hub.resolve("chat_new");
  if (folders !== null) await hub.resolve("chat_folders", undefined, folders);
  return { hub, host, ...dom(host) };
}

/** S33: the New chat row of the bot's Chats panel (not the bot screen's `newChat` of the header) */
export const NEW_ROW = T.list.newChat;
/** S33: the shown chat's "Chats ▾" panel, opened if it is closed: the chats are there, not in the list */
export function chatsPanel(host: HTMLElement) {
  const pane = () => host.querySelector("section.pane:not([hidden])");
  const open = () => pane()?.querySelector<HTMLElement>(".chats-of") ?? null;
  if (!open()) {
    const button = pane()?.querySelector<HTMLButtonElement>(".bot-chats-btn");
    if (button) act(() => button.click());
  }
  return open();
}
/** The panel's "Show older chats" */
export const moreOf = (host: HTMLElement) => chatsPanel(host)?.querySelector<HTMLButtonElement>("button.more") ?? null;
/** Where chat rows are now: the list while it searches, else the panel */
const rowsIn = (host: HTMLElement): HTMLElement | null =>
  searchKey(host.querySelector<HTMLInputElement>("nav input[type=search]")?.value ?? "") !== "" ? host.querySelector("nav .bot-list") : chatsPanel(host);

export function dom(host: HTMLElement) {
  const $ = <T extends Element = HTMLElement>(sel: string) => host.querySelector<T>(sel);
  /** Saved chats' rows (not the New chat row) */
  const rowsShown = () => [...(rowsIn(host)?.querySelectorAll<HTMLButtonElement>("section button.row") ?? [])];
  /** The panel's New chat row: a new chat, or the one Codex has not saved yet. Not there while the list searches */
  const newRow = () => {
    const at = rowsIn(host);
    return at?.querySelector<HTMLButtonElement>(":scope > button.row:not(.back):not(.archived-row)") ?? null;
  };
  /** Every row button, the New chat row included (NEW_ROW), last */
  const allRows = () => [...rowsShown(), ...[newRow()].filter((b) => b !== null)];
  const rowOf = (title: string) => allRows().find((b) => b.querySelector(".title")?.textContent === title) ?? null;
  const pane = (chat?: string) => (chat === undefined ? $("section.pane:not([hidden])") : $(`section.pane[data-chat="${chat}"]`));
  const boxOf = (chat?: string) => pane(chat)!.querySelector("textarea")!;
  /** Rows with ● (done) or ■ Failed (not the working ■) */
  const marks = () => allRows().flatMap((b) => {
    const m = b.querySelector(".row-mark.done, .row-mark.error");
    return m ? [`${b.querySelector(".title")!.textContent}:${m.classList.contains("done") ? "●" : "■"}`] : [];
  });
  return { $, rowsShown, allRows, rowOf, newRow, pane, boxOf, marks };
}

export async function click(el: Element | null) {
  expect(el).not.toBeNull();
  await act(async () => (el as HTMLElement).click());
}
export async function key(target: EventTarget, init: KeyboardEventInit) {
  const e = new KeyboardEvent("keydown", { bubbles: true, cancelable: true, ...init });
  await act(async () => target.dispatchEvent(e));
  return e;
}
export async function type(box: HTMLTextAreaElement, value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLTextAreaElement.prototype, "value")!.set!;
  await act(async () => {
    set.call(box, value);
    box.dispatchEvent(new Event("input", { bubbles: true }));
  });
}
export async function send(box: HTMLTextAreaElement, text: string) {
  await type(box, text);
  await key(box, { key: "Enter" });
}

let narrowNow = false;
/** The window is ≤ 560 px wide (the drawer) from now on */
export const setNarrow = (on: boolean) => void (narrowNow = on);
const mediaListeners = new Set<() => void>();
/** The window is resized across 560 px while it is open: the media query fires `change` */
export const resizeTo = async (narrow: boolean) => {
  narrowNow = narrow;
  await act(async () => mediaListeners.forEach((h) => h()));
};

/** Fake time (3 Dec 2026 15:00), a wide window, and every window unmounted after each test: call once per test file */
export function useHarness() {
beforeEach(() => {
  vi.useFakeTimers({ now: new Date(2026, 11, 3, 15, 0) });
  narrowNow = false;
  mediaListeners.clear();
  window.matchMedia = ((q: string) => ({
    get matches() {
      return narrowNow && q.includes("560");
    },
    media: q,
    addEventListener: (_: string, h: () => void) => void mediaListeners.add(h),
    removeEventListener: (_: string, h: () => void) => void mediaListeners.delete(h),
  })) as unknown as typeof window.matchMedia;
});
afterEach(async () => {
  for (const { root, host } of roots.splice(0)) {
    await act(async () => root.unmount());
    host.remove();
  }
  vi.useRealTimers();
});
}
// ---------- the seeded test ----------

/** One screen driven by a round: the full window (all chats) or one chat alone (`solo`) */
export type Env = { hub: Hub; host: HTMLElement; solo: string | null; typed: Map<string, string[]>; log: Step[]; n: Map<string, number> };

/** `lateNew`: the window leaves its new chat before Codex has made it: chat_new answers after the switch (`after`),
 *  or in the same React batch as the switch, before or after the click (`batch`, `batch-first`) */
export async function envFor(chats: string[], solo: string | null, maxPanes = MAX_PANES, lateNew: false | "after" | "batch" | "batch-first" = false): Promise<Env> {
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

export const answerOf = (chat: string, turn: number) => `answer ${chat} ${turn}`;

/** Does `step` the way Rust and the owner would, on whatever the screen has asked for so far */
export async function apply(env: Env, step: Step, chats: string[]) {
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
export function view(env: Env, chat: string): string {
  const p = dom(env.host).pane(chat);
  if (!p) return "(none)";
  const main = p.querySelector("main")!.innerHTML.replace(/ (id|for|aria-describedby|aria-controls|aria-labelledby)="[^"]*"/g, "");
  const box = p.querySelector("textarea")!;
  return JSON.stringify([main, box.value, box.disabled, box.placeholder, p.querySelector(".status")!.textContent, p.querySelector(".hint")!.textContent, p.querySelector(".queued")?.textContent ?? null]);
}

/** The order of a round, with a switch to each chat before its first event (the screen asks to open it then), and
 *  a switch back before an owner step in a chat that is not the open one (the owner acts only in the open chat) */
export function withOpens(mixed: Step[], chats: string[]): Step[] {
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
export function idleOnScreen(p: Element): boolean {
  const phase = p.querySelector(".status")!.getAttribute("data-phase");
  return (phase === "ready" || phase === "start_error") && !p.querySelector(".queued") && !p.querySelector("[data-pending]");
}

export function quietOnScreen(p: Element): boolean {
  const phase = p.querySelector(".status")!.getAttribute("data-phase");
  const last = [...p.querySelectorAll("main .codex")].at(-1);
  return (phase === "ready" || phase === "start_error") && !p.querySelector(".queued") && !p.querySelector("[data-pending]") && !last?.querySelector(".err");
}

// ---------- S9: search (docs/stories/S9-search.md) ----------

export async function typeIn(field: HTMLInputElement, value: string) {
  const set = Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value")!.set!;
  await act(async () => {
    set.call(field, value);
    field.dispatchEvent(new Event("input", { bubbles: true }));
  });
}
/** The start of the no-match line, before the search text */
export const NO_MATCH = T.search.noMatch("\u0000").split("\u0000")[0];
export const fieldOf = (host: HTMLElement) => host.querySelector<HTMLInputElement>("nav input[type=search]");
/** The search field, at the top of the list (S33) */
export async function field(host: HTMLElement) {
  return fieldOf(host)!;
}
/** Saved rows shown (not temporary rows), by title */
export const savedShown = (host: HTMLElement) => dom(host).rowsShown().map((b) => b.querySelector(".title")!.textContent);
export const notes = (host: HTMLElement) => {
  const at = rowsIn(host); // the panel's notes, or (inside the list) none more than the list's
  return [...(at?.closest("nav") ? [] : at?.querySelectorAll(".list-note") ?? []), ...host.querySelectorAll("nav .list-note")].map((n) => n.textContent);
};
export const statusOf = (host: HTMLElement) => host.querySelector("nav .sr[role=status]")!.textContent;
/** `n` saved chats, newest first, 50 a page as Rust gives them: page i is asked with cursor `p{i}` */
export const many = (n: number, title = (i: number) => `Chat ${i}`) => Array.from({ length: n }, (_, i) => row(`c${i}`, Math.min(i, 9), title(i)));
export const pageOf = (all: ChatRow[], i: number) => ({ chats: all.slice(i * 50, i * 50 + 50), next: i * 50 + 50 < all.length ? `p${i + 1}` : null });
export async function pagedShell(all: ChatRow[]) {
  const hub = fakeHub();
  const host = await mountShell(hub);
  await hub.resolve("chat_list", undefined, pageOf(all, 0));
  await hub.resolve("chat_new");
  await hub.resolve("chat_folders", undefined, NO_FOLDERS);
  return { hub, host, ...dom(host) };
}
export const pending = (hub: Hub) => hub.pending.filter((p) => p.cmd === "chat_list").map((p) => p.args.cursor);

export async function sameBatch(hub: Hub, target: HTMLElement, answerFirst: boolean) {
  const p = hub.pending.find((x) => x.cmd === "chat_new")!;
  hub.pending.splice(hub.pending.indexOf(p), 1);
  await act(async () => {
    if (!answerFirst) target.click();
    p.resolve({ chat: "made-1" });
    for (let i = 0; i < 5; i++) await Promise.resolve(); // the answer's then() runs, still inside this batch
    if (answerFirst) target.click();
  });
}
