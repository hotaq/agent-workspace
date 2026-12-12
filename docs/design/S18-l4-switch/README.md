# S18 L4: switch a chat to another engine, and "Show what it got"

Mockups only (WebKit on the built app with the fake Tauri bridge, sample data). No app code changed.

Rules every direction follows:

- Text chats only. A folder chat shows Claude disabled with the reason.
- If the chat used a note the target engine may not see (B11), the switch is refused and names the note.
- While a reply streams, the switch waits for it to end.
- After a switch: header, placeholder and picker show Claude; a divider says what Claude got.

## Directions

| | A · Switch in the menu, at once | B · Confirm, dialog for what it got | C · Pending until you send |
|---|---|---|---|
| Steps to switch | 1 (pick a Claude model) | 2 (pick, then "Switch to Claude") | 1, undo until you send |
| B11 shown | Up front, logo dimmed | After the attempt | Up front, logo dimmed |
| Divider | Centered line + "Show what it got" inline | Row with logos + button, opens dialog | Tag under the message + inline |
| New controls | 1 text button | 3 buttons + dialog | 1 bar with ×, 1 text button |

Recommendation: A. It keeps the S16 model menu as the one place to pick an engine, adds the fewest controls, and states B11 before the user tries.

## Open questions for the owner

1. B11: say it up front in the menu (A, C), or only after the user tries (B)?
2. Is undo before sending (C) worth an extra bar?
3. Divider style: centered line (A), row with button (B), or tag under the message (C)?

## Self-check

- Menu rows and tabs 32 px, `.act` 28 px (the app's small control), "Show what it got" link 24 px tall: below 32 px. If A wins, make it 32 px in the build.
- Group spacing uses `--s3`/`--s4` (12/16 px). Focus ring shown on the active row and the link.
- Bundle: no change (mock files only).

## Files

- `mock/l4.css`: mock-only styles, app tokens only.
- `mock/draw.e2e.ts.txt`: the draw script. Copy to `e2e/` as `*.e2e.ts` to run, then delete.
- Shots: `~/OpenBot/Shared/team/agent-workspace/S18/l4-mock/` (outside the repo).
