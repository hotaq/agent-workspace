// S8 seeded test, the part that does not depend on the screen: random orders of events across 2–3 chats, the
// per-chat view of an order (for the isolation property), and when a chat must show a mark (● / ■) at the end.
// See "Seeded test" in docs/stories/S8-saved-chats.md. Only tests import this file.

/** mulberry32: a fixed seed, so a failure always comes back the same way (the seed goes in the message) */
export function random(seed: number) {
  return () => {
    seed = (seed + 0x6d2b79f5) | 0;
    let t = Math.imul(seed ^ (seed >>> 15), 1 | seed);
    t = (t + Math.imul(t ^ (t >>> 7), 61 | t)) ^ t;
    return ((t ^ (t >>> 14)) >>> 0) / 4294967296;
  };
}
export type Rand = () => number;
const pick = <T>(r: Rand, xs: readonly T[]) => xs[Math.floor(r() * xs.length)];

/** What the owner does; only in the open chat */
export type Owner = "send" | "queue" | "steer" | "stop";
/** What Rust sends for one chat: events, and the results of that chat's commands */
export type Rust =
  | "piece"
  | "done"
  | "error"
  | "stopped"
  | "not_sent"
  | "stop_late"
  | "stop_slow"
  | "queued_busy"
  | "steer_ok"
  | "steer_not_running"
  | "steer_stopping"
  | "queued_send_failed"
  | "open_ok"
  | "open_missing"
  | "open_failed";
export type Step =
  | { kind: "owner"; chat: string; what: Owner; turn: number }
  | { kind: "rust"; chat: string; what: Rust; turn: number }
  | { kind: "switch"; to: string }
  | { kind: "crash" };

/** Ending a turn (or its queued send) sets the chat's `ending`. A stop is the owner's own act: no mark. */
const ENDINGS: readonly Rust[] = ["done", "error", "queued_send_failed"];
export const isEnding = (s: Step) => s.kind === "rust" && ENDINGS.includes(s.what);

/** One chat's own steps, in an order that chat alone could see: open, then 1–3 turns. */
export function chatScript(r: Rand, chat: string): Step[] {
  const out: Step[] = [];
  const own = (what: Owner, turn: number) => out.push({ kind: "owner", chat, what, turn });
  const rust = (what: Rust, turn: number) => out.push({ kind: "rust", chat, what, turn });
  const open = pick(r, ["open_ok", "open_ok", "open_ok", "open_missing", "open_failed"] as const);
  rust(open, 0);
  if (open !== "open_ok") return out;
  const turns = 1 + Math.floor(r() * 3);
  for (let t = 1; t <= turns; t++) {
    own("send", t);
    const pieces = Math.floor(r() * 3);
    for (let k = pieces; k > 0; k--) rust("piece", t);
    const queued = r() < 0.4;
    if (queued) own("queue", t);
    const steers = pick(r, [0, 0, 1, 2] as const);
    for (let k = 0; k < steers; k++) own("steer", t);
    const end = pick(r, ["done", "done", "error", "stop"] as const);
    // a steer's result can come before or after the turn's end
    const results = Array.from({ length: steers }, () => pick(r, ["steer_ok", "steer_not_running", "steer_stopping"] as const));
    const before = results.filter(() => r() < 0.5);
    for (const x of before) rust(x, t);
    if (end === "stop") {
      own("stop", t);
      // Codex confirms the Stop at once, or only later (the turn's pieces still come while the chat is stopping), and
      // an event of the turn may come after its end. A Stop Codex never confirms ends as a crash (any crash after it).
      // With no piece and no steer yet, the Stop may also come before Codex took the turn: not_sent (the message
      // goes back in the box; Security and Tester, #53)
      const s = r();
      rust(pieces === 0 && steers === 0 && r() < 0.45 ? "not_sent" : s < 0.25 ? "stop_late" : s < 0.5 ? "stop_slow" : "stopped", t);
    } else rust(end, t);
    for (const x of results.slice(before.length)) rust(x, t);
    if (queued && end === "done") {
      const q = r();
      if (q < 0.3) rust("queued_send_failed", t);
      else if (q < 0.45) rust("queued_busy", t); // S7: the strip keeps waiting; not an ending
    }
  }
  return out;
}

/**
 * Mixes the chats' scripts into one order. Each chat's own order is kept.
 * - Before an owner step, the screen switches to that chat if another one is open.
 * - Other switches come at random.
 * - At most one crash.
 * The first chat starts open.
 */
export function mix(r: Rand, scripts: Step[][], crash = r() < 0.3): Step[] {
  const chats = scripts.map((s) => (s[0] as { chat: string }).chat);
  const at = scripts.map(() => 0);
  const out: Step[] = [];
  let open = chats[0];
  let crashed = !crash;
  for (;;) {
    const left = at.flatMap((n, i) => (n < scripts[i].length ? [i] : []));
    if (left.length === 0) break;
    if (!crashed && r() < 0.05) {
      out.push({ kind: "crash" });
      crashed = true;
    }
    if (r() < 0.15) {
      const to = pick(r, chats);
      if (to !== open) (out.push({ kind: "switch", to }), (open = to));
    }
    const i = pick(r, left);
    const step = scripts[i][at[i]++];
    if (step.kind === "owner" && step.chat !== open) {
      out.push({ kind: "switch", to: step.chat });
      open = step.chat;
    }
    out.push(step);
  }
  return out;
}

/** The steps chat `chat` would see alone, open the whole time: its own steps and every crash, nothing else. */
export function project(order: Step[], chat: string): Step[] {
  return order.filter((s) => s.kind === "crash" || ((s.kind === "owner" || s.kind === "rust") && s.chat === chat));
}

/** The chat that is open after `order` (the first chat starts open) */
export function openAtEnd(order: Step[], first: string): string {
  return order.reduce((open, s) => (s.kind === "switch" ? s.to : open), first);
}

/**
 * Which chats must show a mark at the end:
 * - Seen: the chat was open when the ending was drawn, or the owner opened it after.
 * - A crash counts as an ending (error) for a chat whose turn was running.
 * - A stop is the owner's own act and is not an ending.
 * - The chat that is open at the end never shows one.
 */
export function marksAtEnd(order: Step[], chats: string[]): Set<string> {
  let open = chats[0];
  const running = new Set<string>();
  const ending = new Map<string, number>();
  const seen = new Map<string, number>();
  order.forEach((s, n) => {
    if (s.kind === "switch") (open = s.to), seen.set(s.to, n);
    else if (s.kind === "crash") {
      for (const c of running) ending.set(c, n), c === open && seen.set(c, n);
      running.clear();
    } else if (s.kind === "rust" && (s.what === "stopped" || s.what === "not_sent" || s.what === "stop_late" || s.what === "stop_slow")) running.delete(s.chat);
    else if (s.kind === "owner" && s.what === "send") running.add(s.chat);
    else if (isEnding(s)) {
      if (s.what !== "queued_send_failed") running.delete(s.chat);
      ending.set(s.chat, n);
      if (s.chat === open) seen.set(s.chat, n); // drawn while open
    }
  });
  return new Set(chats.filter((c) => c !== open && (ending.get(c) ?? -1) > (seen.get(c) ?? -1)));
}

/** One seeded round: 2–3 chats, their scripts and the mixed order. */
export function round(seed: number) {
  const r = random(seed);
  const n = 2 + Math.floor(r() * 2);
  const chats = Array.from({ length: n }, (_, i) => `chat-${i}`);
  const scripts = chats.map((c) => chatScript(r, c));
  return { seed, chats, scripts, order: mix(r, scripts) };
}
