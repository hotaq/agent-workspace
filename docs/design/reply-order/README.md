# Reply order: fold steps (mock)

Every shot here is a **mock** (static HTML in `mock/`, sample data only), not the real app.
Open `mock/index.html?d=A|B|C|A2&s=running|closed|open|long` in a browser (A2 also has `runopen` and `longopen`).

## A2: the owner's pick (build this)

- **Done:** the final reply text is on top. Under it sit the always-visible rows (Saved to memory · Undo, the All-chats question, failed and blocked steps). Under those is one quiet fold line, `5 steps · 12s ⌄`, closed by default.
- **Open:** the fold opens downward and lists the rest of the turn in time order: steps, plus the interim texts in muted italic (`--ink-2`). The top text and the always-visible rows are not repeated inside it.
- **Running:** the latest text is on top and the live line is at the bottom: `Working… · Running npm test · 9s ⌄`. It can be opened while running (`runopen`).
- **Control:** native `<details>`/`<summary>`, so Enter and Space work (checked in WebKit: Enter opens, Space closes). It is 28 px, with no border or box. The chevron sits after the text, points down when closed and up when open.
- **Shots:** `shots/A2-{running,runopen,closed,open,long,longopen}-{1200,420}.png` (mock). No sideways overflow at 420 px.

Directions A, B and C below are kept for the record.

## Directions

| | While running | When done |
|---|---|---|
| **A** (one fold) | One live line: `Working… · Running npm test 9s` | One line: `Worked for 12s · 5 steps ›`, only the final answer is open |
| **B** (fold each run) | Texts stay in time order; each run of steps between texts is one line, e.g. `Read 1 file, searched once ›`; the live run shows the spinner | Same as running |
| **C** (B then A) | Same as B | Same as A, with B's run lines inside the fold |

## Rules for all three

- **Always visible, never folded:** `Saved to memory · Undo`, the All-chats question (`Save` / `Cancel`), failed steps (`exit 1`) and blocked steps. A pinned row also ends a run of steps in B.
- **Fold control:** native `<details>`/`<summary>`. Enter and Space work by default; the open state is announced to screen readers (the `aria-expanded` equivalent for `summary`).
- The chevron sits after the label and turns when open. No border, no box; hover uses `--hover`.
- Each row is 28 px (`--control-small`); there is 12 px (`--s3`) between text and the next step group.

## Buttons and folds per shot (visible in the reply)

All are 28 px tall. Measured at both 1200 and 420 px; the counts are the same at both widths.

| Direction | running | done, closed | done, open | long (12 steps, 3 texts) |
|---|---|---|---|---|
| A | 7 | 8 | 7 | 21 |
| B | 8 | 9 | 9 | 19 |
| C | 8 | 11 | 10 | 25 |

No sideways overflow at 420 px, and no borders on folds.

## Shots

`shots/{A,B,C}-{running,closed,open,long}-{1200,420}.png` (24 files, all mock).
