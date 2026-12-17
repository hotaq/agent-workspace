// S21: the one diff the Claude card shows (mock A): the old and the new text compared line by line.
// A line in both is context; one line of it is kept on each side of a change, the rest is a "⋯" row.
// What the card shows is exactly what Claude writes: nothing here adds, drops or reorders a changed line.

/** c: in both texts (dim) · a: Claude adds it · d: Claude takes it out · gap: unchanged lines left out here */
export type CardLine = { cls: "c" | "a" | "d" | "gap"; text: string };
export type CardDiff = { lines: CardLine[]; add: number; del: number };

/** A text part as Rust sends it: what is shown, its whole length, and whether a cut left lines out */
type Side = { text: string; lines: number; cutLines: number; cutBytes: number };

const SIGN = { c: "  ", a: "+ ", d: "- ", gap: "" } as const;
/** The cells of the comparison table; a bigger change is not compared (every old line out, every new line in) */
const LIMIT = 250_000;
/** Rows folded at (the card shows this many, then "Show N more lines") */
export const FOLD = 6;
/** A fold hides at least this many rows: "Show 1 more line" would save nothing */
const FOLD_MIN = 3;
export const GAP = "⋯";

/** The lines of a text (one trailing newline ends the last line, it adds none; no text: no lines) */
export const splitLines = (t: string): string[] => (t === "" ? [] : t.replace(/\n$/, "").split("\n"));
const cut = (p: Side) => p.cutLines > 0 || p.cutBytes > 0;

/** The ops that turn `a` into `b`: equal lines "c", then each change as its "d" lines before its "a" lines */
function compare(a: string[], b: string[]): CardLine["cls"][] {
  let p = 0;
  while (p < a.length && p < b.length && a[p] === b[p]) p++;
  let s = 0;
  while (s < a.length - p && s < b.length - p && a[a.length - 1 - s] === b[b.length - 1 - s]) s++;
  const x = a.slice(p, a.length - s);
  const y = b.slice(p, b.length - s);
  const mid: CardLine["cls"][] = [];
  if (x.length * y.length > LIMIT) {
    mid.push(...x.map(() => "d" as const), ...y.map(() => "a" as const));
  } else {
    // longest common subsequence, from the ends (t[i][j]: the common length of x[i..] and y[j..])
    const w = y.length + 1;
    const t = new Uint32Array((x.length + 1) * w);
    for (let i = x.length - 1; i >= 0; i--) for (let j = y.length - 1; j >= 0; j--) t[i * w + j] = x[i] === y[j] ? t[(i + 1) * w + j + 1] + 1 : Math.max(t[(i + 1) * w + j], t[i * w + j + 1]);
    let i = 0;
    let j = 0;
    while (i < x.length || j < y.length) {
      if (i < x.length && j < y.length && x[i] === y[j]) (mid.push("c"), i++, j++);
      else if (j >= y.length || (i < x.length && t[(i + 1) * w + j] >= t[i * w + j + 1])) (mid.push("d"), i++);
      else (mid.push("a"), j++);
    }
    // a run of changes reads "all out, then all in" whatever order the table walked it
    for (let k = 0; k < mid.length; ) {
      if (mid[k] === "c") { k++; continue; }
      let e = k;
      while (e < mid.length && mid[e] !== "c") e++;
      const run = mid.slice(k, e);
      mid.splice(k, run.length, ...run.filter((o) => o === "d"), ...run.filter((o) => o === "a"));
      k = e;
    }
  }
  return [...Array<"c">(p).fill("c"), ...mid, ...Array<"c">(s).fill("c")];
}

/** Only the context next to a change stays; each place where lines were left out is one `gap` row */
function trim(rows: CardLine[]): CardLine[] {
  const near = rows.map((r, i) => r.cls !== "c" || rows[i - 1]?.cls === "a" || rows[i - 1]?.cls === "d" || rows[i + 1]?.cls === "a" || rows[i + 1]?.cls === "d");
  const out: CardLine[] = [];
  rows.forEach((r, i) => {
    if (near[i]) out.push(r);
    else if (out.length === 0 || out[out.length - 1].cls !== "gap") out.push({ cls: "gap", text: GAP });
  });
  return out;
}

/**
 * The change of a Claude write: `old` (an Edit's old text; none for a Write) against `text`.
 * If a cut left out any lines of either part, the lines shown are not lined up (the cut falls at different places of the
 * two texts, so a line could look added or removed that is not): every old line is out, every new line in, and the counts
 * are the whole lengths Rust reports.
 */
export function cardDiff(old: Side | undefined, text: Side): CardDiff {
  const sign = (k: "a" | "d" | "c", l: string): CardLine => ({ cls: k, text: SIGN[k] + l });
  if (!old) {
    const lines = splitLines(text.text).map((l) => sign("a", l));
    return { lines, add: cut(text) ? text.lines : lines.length, del: 0 };
  }
  const a = splitLines(old.text);
  const b = splitLines(text.text);
  // only the last newline changed: say it as an empty last line (+1 or −1), not as "nothing changed"
  if (old.text.endsWith("\n") !== text.text.endsWith("\n")) (old.text.endsWith("\n") ? a : b).push("");
  if (cut(old) || cut(text)) return { lines: [...a.map((l) => sign("d", l)), ...b.map((l) => sign("a", l))], add: text.lines, del: old.lines };
  const rows: CardLine[] = [];
  let i = 0;
  let j = 0;
  for (const op of compare(a, b)) {
    if (op === "d") rows.push(sign("d", a[i++]));
    else if (op === "a") rows.push(sign("a", b[j++]));
    else (rows.push(sign("c", b[j])), i++, j++);
  }
  return { lines: trim(rows), add: rows.filter((r) => r.cls === "a").length, del: rows.filter((r) => r.cls === "d").length };
}

/** How many rows a folded diff shows: all of them unless the fold would hide `FOLD_MIN` rows or more */
export const shownRows = (n: number): number => (n >= FOLD + FOLD_MIN ? FOLD : n);
/** The lines a fold hides (a "⋯" row is no line of its own, so it is not counted) */
export const hiddenLines = (lines: CardLine[]): number => lines.slice(shownRows(lines.length)).filter((l) => l.cls !== "gap").length;
