// S13: how much of the model's context the chat has used, a ring in the text box where the spinner was (owner,
// 2026-12-06; docs/design/context-ring/spec.md). Rust sends `chat://context` when Codex reports it during a turn, with
// the tokens of the last model call and the model's window; there is no ring until Codex has said both, and it never
// guesses a window.
import type { CSSProperties } from "react";
import { T } from "../../copy/strings.ts";

export const CONTEXT = "chat://context";

/** What the screen keeps of a `chat://context` event: whole tokens used, and the model's window (above zero) */
export type ContextUse = { used: number; window: number };

/** The event's numbers, or `null` (no ring) when they are not counts or there is no window */
export function contextOf(p: unknown): ContextUse | null {
  const { used, window } = (typeof p === "object" && p !== null ? p : {}) as { used?: unknown; window?: unknown };
  if (typeof used !== "number" || !Number.isSafeInteger(used) || used < 0) return null;
  if (typeof window !== "number" || !Number.isSafeInteger(window) || window <= 0) return null;
  return { used, window };
}

/** From this share on, the ring is red */
export const HIGH = 80;

/** Red is decided on the real share (used / window ≥ 0.8), not on the rounded percent: 79.8 % reads "80%" and is not red */
export const isHigh = ({ used, window }: ContextUse): boolean => used * 100 >= HIGH * window;

/** The share used in whole percent: at least 1 once any token is used (a new chat never looks empty when it isn't),
 *  at most 100 */
export function percent({ used, window }: ContextUse): number {
  return used <= 0 ? 0 : Math.min(100, Math.max(1, Math.round((used * 100) / window)));
}

/** 812 → "812", 108,400 → "108k", 1,200,000 → "1.2M" (thousands round to whole k, at most 999k below a million; M
 *  has one decimal) */
export function tokens(n: number): string {
  if (n < 1000) return String(n);
  if (n < 1_000_000) return `${Math.min(999, Math.round(n / 1000))}k`;
  return `${(n / 1_000_000).toFixed(1)}M`;
}

/** The ring: a 28 px slot with a 24 px ring that fills clockwise. Not focusable, no live region (it would speak on
 *  every reply); the label is for hover and for a screen reader that reaches it. */
export function ContextRing({ use }: { use: ContextUse }) {
  const p = percent(use);
  const label = T.context(p, tokens(use.used), tokens(use.window));
  return <span className="ctx" role="img" aria-label={label} title={label} style={{ "--used": p } as CSSProperties} data-high={isHigh(use) || undefined} />;
}
