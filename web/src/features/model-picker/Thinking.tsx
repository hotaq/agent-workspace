// S14: the Thinking effort as a stepped slider (owner, 2026-12-06: option A, a stone track with a dot at each step and the
// Thoth mark as the thumb; docs/design/S14-model-picker/spec.md). One component, used inside the model menu. It is a
// value you can step, so it follows the slider pattern: Left/Down and Right/Up step, Home and End go to the ends, and a
// press anywhere on the row jumps to the nearest step. A key picks at once; a press or a drag only moves the mark, and
// letting go picks it and nothing more: the menu stays open and the slider keeps focus (owner, 2026-12-09; a cancelled
// press picks nothing). Only Enter is "done".
import { type CSSProperties, useEffect, useId, useRef, useState } from "react";
import { Mark } from "../../ui/Brand.tsx";
import { T } from "../../copy/strings.ts";
import { type Effort, effortWord } from "./modelpick.ts";

/** The thumb is 22 px, so the first and last stop sit 11 px in from the row's edges (the CSS says the same) */
const EDGE = 11;

/** The step under a pointer at `x` in a row `width` wide, 0…n-1 */
export function stepAt(x: number, width: number, n: number): number {
  const span = width - 2 * EDGE;
  if (n <= 1 || span <= 0) return 0;
  return Math.min(n - 1, Math.max(0, Math.round(((x - EDGE) / span) * (n - 1))));
}

/** The head row ("Thinking" and the chosen word) with the slider under it. One effort: the head row only (the word is the
 *  answer). No efforts: nothing. `onStep` picks; `onDone` is Enter only (letting go of a press just picks). */
export function Thinking({ efforts, value, onStep, onDone }: { efforts: Effort[]; value: string | null; onStep: (effort: string) => void; onDone: () => void }) {
  const label = useId();
  const row = useRef<HTMLDivElement>(null);
  const dragging = useRef(false);
  /** The step under a press or drag, until it is let go (then it is picked) */
  const [held, setHeld] = useState<number | null>(null);
  const heldRef = useRef<number | null>(null);
  const pointerId = useRef<number | null>(null);
  const n = efforts.length;
  // the model's list of efforts changed under a press (another chat's list came in): the press is over, nothing is picked,
  // and the mark never reads a step of the old list (Tester, #107 round 2)
  const shape = efforts.map((e) => e.effort).join("\u0000");
  const lastShape = useRef(shape);
  useEffect(() => {
    if (lastShape.current === shape) return;
    lastShape.current = shape;
    if (dragging.current) {
      dragging.current = false;
      if (pointerId.current !== null) row.current?.releasePointerCapture?.(pointerId.current);
    }
    heldRef.current = null;
    setHeld(null);
  }, [shape]);
  if (n === 0) return null;
  const chosen = Math.max(0, efforts.findIndex((e) => e.effort === value));
  const at = Math.min(n - 1, Math.max(0, held ?? chosen)); // never past the list it is drawn from
  const word = effortWord(efforts[at].effort);
  const head = (
    <div className="menu-label gate-head">
      <span id={label}>{T.model.thinking}</span>
      <span className="gate-v">{word}</span>
    </div>
  );
  if (n === 1) {
    return (
      <>
        <hr />
        {head}
      </>
    );
  }
  const go = (i: number) => {
    const to = Math.min(n - 1, Math.max(0, i));
    if (to !== chosen && efforts[to]) onStep(efforts[to].effort);
  };
  const hold = (i: number | null) => {
    heldRef.current = i;
    setHeld(i);
  };
  const fromPointer = (e: React.PointerEvent) => {
    const r = row.current!.getBoundingClientRect();
    hold(stepAt(e.clientX - r.left, r.width, n));
  };
  const onKeyDown = (e: React.KeyboardEvent) => {
    const to: Record<string, number> = { ArrowLeft: at - 1, ArrowDown: at - 1, ArrowRight: at + 1, ArrowUp: at + 1, Home: 0, End: n - 1 };
    if (e.key === "Enter") {
      e.preventDefault();
      e.stopPropagation();
      onDone();
    } else if (Object.hasOwn(to, e.key)) {
      e.preventDefault();
      e.stopPropagation(); // the menu's own arrows move between models
      go(to[e.key]);
    }
  };
  return (
    <>
      <hr />
      {head}
      <div
        ref={row}
        className="gate"
        role="slider"
        tabIndex={0}
        aria-labelledby={label}
        aria-valuemin={0}
        aria-valuemax={n - 1}
        aria-valuenow={at}
        aria-valuetext={word}
        style={{ "--n": n, "--v": at } as CSSProperties}
        onKeyDown={onKeyDown}
        onPointerDown={(e) => {
          if (e.button !== 0) return;
          dragging.current = true;
          pointerId.current = e.pointerId;
          row.current!.setPointerCapture?.(e.pointerId);
          row.current!.focus();
          fromPointer(e);
        }}
        onPointerMove={(e) => dragging.current && fromPointer(e)}
        onPointerUp={() => {
          if (!dragging.current) return;
          dragging.current = false;
          const to = heldRef.current;
          hold(null);
          if (to !== null && to < n) go(to);
        }}
        onPointerCancel={() => {
          dragging.current = false;
          hold(null); // nothing was picked: the mark goes back
        }}
      >
        <span className="gate-tr" aria-hidden="true" />
        {efforts.map((f, i) => (
          <span key={f.effort} className="gate-tk" title={f.description === null ? effortWord(f.effort) : `${effortWord(f.effort)}: ${f.description}`} style={{ "--i": i } as CSSProperties} data-on={i <= at || undefined} />
        ))}
        <span className="gate-th" aria-hidden="true">
          <Mark size={22} />
        </span>
      </div>
    </>
  );
}
