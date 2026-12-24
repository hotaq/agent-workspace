# Links page, three directions

Mock only. Nothing here changes the approved story in `docs/stories/S34-links.md` or the app.

All three use the same made-up Thai data (18 memories and notes, 6 links) and the app's own `tokens.css` and `app.css`.

## Open it

Serve the repo root, then open `docs/design/S34-links-v2/mock/index.html?d=a` (or `b`, `c`).
For files that open with a double click: `python3 mock/standalone.py <folder>`.

| Parameter | What it does |
| --- | --- |
| `d=a`, `b`, `c` | The direction |
| `open=exam`, `tone`, `test`, `pack`, `node`, `idea` | Opens one pair |
| `lean=a3` | Shows what happens if this one is kept |
| `ask=n7` | The second step before a note is deleted |
| `n=200` | 200 items |
| `gold=1` | Direction B with brand colours, see below |

## The directions

- **A, the map.** The map fills the page and every item with a link has its text. Press a thread and both full texts open on that spot, with the thread still between them.
- **B, the scale.** One pair at a time on Thoth's scale. Point at a side, or move to it with the keyboard, and it sinks: that one stays, the other is struck through.
- **C, the fold.** Memories and notes are lines on one sheet, with links as arcs in the margin. Press an arc and the sheet folds until the two lines meet. The lines in between stay visible as folded ticks.

In all three, pointing at or focusing "Keep this one" shows "Will be kept" and "Will be deleted" before anything happens. Notes, and anything marked "from file or web", ask once more. Undo stays until you leave the page.

## One exception to decide

`gold=1` colours the scale with `--brand-stone`. Brand colours belong to the header mark and bot avatars only, so this needs the owner's yes. The default is grey.

## Where the ideas came from

One idea from each, rebuilt for this page. No image, code or layout was copied.

- A: [Music Bild](https://memorabl.es/work/music-bild-ai-music-app) by Slava
- B: [Vaultline Cards](https://memorabl.es/work/vaultline-cards) by Batuhan Kara. It tilts when pointed at, so here the side you point at sinks.
- C: [macOS Folder Icon Timeline](https://memorabl.es/work/macos-folder-icon-timeline) by Raul Dronca. Its tick marks became the folded lines.
