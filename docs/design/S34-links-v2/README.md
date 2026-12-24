# Links page, the map

The owner chose direction A, the map, on 2026-12-24. [`spec.md`](spec.md) says how it works; this folder's mock shows it.
Directions B (the scale) and C (the fold) are not used. They stay in the history at 0abd798b.

Mock only, with made-up Thai data and the app's own `tokens.css` and `app.css`. What a card may change and who may read what is in
`docs/stories/S34-links.md`; that story wins over the mock.

## Open it

Serve the repo root, then open `docs/design/S34-links-v2/mock/index.html`.
For a file that opens with a double click: `python3 mock/standalone.py <folder>`.
To check it: `node docs/design/S34-links-v2/mock/check.mjs` from the repo root. It takes about 20 seconds, in WebKit at 1200, 1000, 700 and 420 px,
and opens every state below and 60 made-up sets of links. It fails if words, labels and lines touch, if a label stands on another line, if a related link costs a suggestion its line,
if the same data gives another map, if a pair does not light up by mouse, keyboard or touch, or if the keyboard loses its place.

| File | What it is |
| --- | --- |
| `mock/map.js` | Where words and lines go. Pure functions, no dependency, made to be moved to `layout.ts` |
| `mock/data.js` | The made-up memories, notes and links |
| `mock/links.js`, `mock/links.css` | The page, its words and its look |

| Parameter | What it shows |
| --- | --- |
| `part=1` | PR 3 only: read, run and dismiss, with nothing that changes a memory |
| `n=3`, `4`, `18`, `200` | How many items |
| `long=1` | Long Thai text and long bot names |
| `only=all` | All chats memory only, no bots and no notes |
| `same=1`, `2` | 14 items, 6 suggestions. `1`: with 2 related links, and every suggestion has its line. `2`: two links inside All chats need labels at both ends |
| `s=never`, `few`, `fewnow`, `running`, `none`, `review`, `dismissed`, `changed`, `dropped`, `error`, `errorfirst`, `codex`, `unread`, `reread`, `left`, `over` | One state. `fewnow&pressed=1` is after a refused press |
| `tab=con`, `dup`, `old`, `idea`; `bot=rev`, `tut`, `tri`; `scope=mem`, `note` | Filters |
| `open=exam`, `tone`, `test`, `pack`, `node`, `plan` | One open suggestion |
| `open=cross&cross=con`, `dup`, `old`, `new`, `web` | All chats memory against a bot's memory |
| `open=train&beside=1` | A memory beside a note that some bots can't read. Add `loses=names`, `limited`, `both`, `unknown` |
| `focus=z11` (with `n=200`), `lit=a3` | One pair lit: a label in focus, an item pressed |
| `lean=a3` | What a button would do, while it is pointed at |
| `step=ask`, `edit`, `lost` | The second press, the edit view, the changed card. `moved=1` changes the list of readers at the press |
| `after=1`, `edited`, `deleted`, `back`, `full`, `bot` | The line after a press or an Undo. `earlier=1` adds a change before it |

## Where the idea came from

[Music Bild](https://memorabl.es/work/music-bild-ai-music-app) by Slava. No image, code or layout was copied.
