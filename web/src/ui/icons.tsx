// S10 icons (mock A, UX/UI): 16 px line glyphs in currentColor, decorative (the text beside each one says it).
// The chevrons are 12 px. Every shape is drawn here; nothing is loaded.
import type { ReactNode } from "react";

const line = { fill: "none", stroke: "currentColor", strokeWidth: 1.3, strokeLinejoin: "round" } as const;
const GLYPHS = {
  term: <path d="M3 4.5l3.5 3.5L3 11.5M8 12h5" {...line} strokeWidth={1.4} />,
  file: <path d="M3.5 1.75h6l3 3v9.5h-9z M9.5 1.75v3h3" {...line} />,
  web: <><circle cx="8" cy="8" r="6" {...line} /><path d="M2 8h12M8 2c2 2 2 10 0 12M8 2c-2 2-2 10 0 12" {...line} /></>,
  plug: <path d="M5.5 1.5v3M10.5 1.5v3M3.5 4.5h9v3a4.5 4.5 0 0 1-9 0zM8 12v2.5" {...line} />,
  shield: <path d="M8 1.5l5.5 2v4c0 3.3-2.3 5.8-5.5 7-3.2-1.2-5.5-3.7-5.5-7v-4z" {...line} />,
  ok: <path d="M3 8.5l3.2 3.2L13 4.8" {...line} strokeWidth={1.5} />,
  no: <><circle cx="8" cy="8" r="6" {...line} /><path d="M3.8 12.2l8.4-8.4" {...line} /></>,
  folder: <path d="M1.75 4.25v8.5h12.5v-7H7.6L6.1 4.25z" {...line} />,
  note: <><path d="M3.5 2h6l3 3v9h-9z" {...line} /><path d="M5.5 7.5h5M5.5 10h5" {...line} strokeWidth={1.2} /></>,
} satisfies Record<string, ReactNode>;
export type GlyphName = keyof typeof GLYPHS;

export const Glyph = ({ name }: { name: GlyphName }) => (
  <svg className="ico" viewBox="0 0 16 16" aria-hidden="true" focusable="false" data-glyph={name}>{GLYPHS[name]}</svg>
);

/** "right" opens a step (turns down when open); "down" opens the folder menu */
export const Chevron = ({ to }: { to: "right" | "down" }) => (
  <svg className="chev" viewBox="0 0 12 12" aria-hidden="true" focusable="false">
    <path d={to === "right" ? "M4.5 3l3 3-3 3" : "M3 4.5l3 3 3-3"} fill="none" stroke="currentColor" strokeWidth={1.4} />
  </svg>
);

/** S15: which engine (docs/design/S15-claude-ui/spec.md §4). Our own shapes, not company logos: Codex is code brackets,
 *  Claude a speech bubble. `named` gives it the engine's name for screen readers (a list row); without it, the text
 *  beside it says the engine. */
export type Engine = "codex" | "claude";
const ENGINES = {
  codex: <path d="M6 4.5 2.5 8 6 11.5M10 4.5 13.5 8 10 11.5" {...line} strokeWidth={1.4} strokeLinecap="round" />,
  claude: <path d="M2.75 3.25h10.5v7H7.5l-3 2.5v-2.5H2.75z" {...line} />,
} satisfies Record<Engine, ReactNode>;
export const EngineIcon = ({ engine, name }: { engine: Engine; name?: string }) => (
  <svg className="ico eng" viewBox="0 0 16 16" focusable="false" data-engine={engine} {...(name ? { role: "img", "aria-label": name } : { "aria-hidden": true })}>
    {ENGINES[engine]}
  </svg>
);

/** The error card's mark: a filled circle with "!" (the card's title says what went wrong) */
export const ErrGlyph = () => (
  <svg viewBox="0 0 18 18" aria-hidden="true" focusable="false">
    <circle cx="9" cy="9" r="8" fill="var(--err)" />
    <rect x="8" y="4" width="2" height="6.5" fill="var(--err-glyph)" />
    <rect x="8" y="12" width="2" height="2" fill="var(--err-glyph)" />
  </svg>
);
