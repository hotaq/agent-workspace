# S4: A chat screen with streamed answers

Status: in-progress · Owner: UX/UI (design, done), Dev 2 (code) · PR: #11 (design), code PR to come · Plan step: 4

## Goal
The owner opens the app, types a message, and sees Codex's answer appear as it streams in. One conversation, nothing saved yet.

## Acceptance criteria
- [x] UX/UI writes a short spec and wireframe in `docs/design/S4-chat/` (`spec.md`) before any UI code; the owner sees it first
- [ ] Screens move to React + TypeScript + Vite (left out of S1 on purpose)
- [ ] One window: message list, text box, send button; Enter sends, Shift+Enter adds a new line
- [ ] Answer text appears as it streams (not only at the end); a visible "working" state while Codex runs; a Stop button ends the turn and the Codex process
- [ ] Clear messages for: Codex not installed, not signed in, process died, timeout; the app never shows raw Codex error text
- [ ] Codex keeps the S2 safety settings: it cannot run commands or edit files
- [ ] Uses the Tauri commands and events from S3; no new Rust logic unless S3 missed something
- [ ] Web tests for sending, streaming, stop, and each error message
- [ ] PR lists: app size change from S3, JS bundle size, window memory while idle and while answering, time to first streamed word, CI times; screenshots of an answer mid-stream and of one error

## Out of scope
- Saving chats or several conversations (later)
- Approving commands Codex wants to run (later)
- Settings screen, themes, other models

## Screen state machine (Dev 2, written before the UI code)
One screen, one Codex chat. `chat_send`'s promise is the only source for how a turn ends; the screen listens only to `chat://piece` (`chat://done` and `chat://error` repeat the promise, so they are not used). Commands and events are from S3.

**Phase** (one at a time): `starting` → `ready` ⇄ `working`; `starting` → `start_error` → `starting`. The current turn has a **turn state**: `waiting` → `stream` → `done` | `stopped` | `error`.

| Phase / turn | Enter when | Send | Stop / Esc | Text box | Header | Commands called |
|---|---|---|---|---|---|---|
| `starting` | window loads, or an error action "เปิด Codex ใหม่"/"ลองเปิด Codex อีกครั้ง" | hidden as disabled Send | — | disabled | กำลังเปิด | `chat_start` (once; never two at a time) |
| `start_error` | `chat_start` rejects (not with `closed` after we closed) | disabled | — | disabled; focus on the error action | เปิดไม่ได้ | action → `chat_start` → `starting` |
| `ready` | `chat_start` resolves; or the turn ended (done, stopped, error) | on when the text is not only spaces and ≤ 65,536 UTF-8 bytes | — | on; focus moves to it on start | พร้อม | Enter / Send → `chat_send { text }` → `working` |
| `working` + `waiting` | Send: the turn is added, the box cleared, follow mode on | replaced by Stop | on (first press only) | on: you can type the next message, Enter does nothing | กำลังทำงาน | Stop/Esc → `chat_stop` once; later presses ignored until the turn ends |
| `working` + `stream` | first `chat://piece` of this turn | Stop | on | on | กำลังทำงาน | — |
| turn `done` → `ready` | `chat_send` resolves with the full text | back | — | on | พร้อม | — (the shown text is replaced by the resolved text only if they differ) |
| turn `stopped` → `ready` | `chat_send` rejects `stopped` | back | — | focus to the box if it was on Stop | พร้อม | — (not an error: no error box) |
| turn `error` → `ready` | `chat_send` rejects with another kind | back | — | on | พร้อม | action: `chat_start` (process_died, closed, unknown) or a new turn with the same text (timeout, turn_failed) |
| `busy` | `chat_send` rejects `busy` | back | — | the text goes back in the box, busy hint | พร้อม | — (the added turn is removed) |
| `text_too_long` | `chat_send` rejects `text_too_long` (backup: Send is off above 64 KB) | back | — | the text goes back in the box | พร้อม | — (error box in the turn, no action) |
| closing | the window closes (`pagehide`) | — | — | — | — | `chat_close`; a later `closed` rejection is not shown (the app's exit also closes Codex, S3) |

**Edges, each with a web test:**
- Stop pressed and the answer finishes at the same time: whichever the `chat_send` promise says wins (full text → done, no "หยุดแล้ว"; `stopped` → stopped line).
- A second Stop/Esc while `chat_stop` is in flight: one `chat_stop` only.
- Enter, Send or a second send while working: no `chat_send`; `busy` from Rust still puts the text back.
- Pieces after the turn ended (late, or from an old turn) and `chat://done`/`chat://error` events: change nothing.
- An error during the stream: the partial answer stays, the error box goes under it.
- The window closes mid-stream: `chat_close` is called, and the `closed` rejection that follows shows nothing.
- An error action pressed twice: one `chat_start` (the button goes away once used).
- Enter while composing Thai with an IME (`isComposing`, or `keyCode` 229 in WebKit): does not send.
- Codex text is always shown as text (never parsed as HTML).

## Tasks
- [x] UX/UI: 3 directions with mockups for every state, screenshots, contrast and Delivery Gate (`docs/design/S4-chat/README.md`)
- [x] Round 1 turned down by the owner; round 2 research + 2 directions
- [x] Owner picks a direction: "1 เธรด"
- [x] UX/UI: full spec for the chosen direction (`docs/design/S4-chat/spec.md`)
- [ ] Dev 2: state machine (above), then React + TypeScript + Vite with web tests for every row and edge
- [ ] Dev 2: bundled font + license, window min size, event permission for `chat://piece` only
- [ ] Dev 2: one real run on the Mac (2 turns + 1 stop), screenshots, numbers, PR

## Numbers
| Measure | Value | Source |
|---|---|---|

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-02: created (draft); waiting for the owner to approve
- 2026-12-02: moved from S3 to S4; owner wants the logic first (S3), screens after
- 2026-12-02: owner approved design start ("ออกแบบเลย") → in-progress (UX/UI, branch `design/s4-chat`); 3 directions waiting for the owner to pick one
- 2026-12-02: owner turned down A, B, C ("ไม่ชอบสักอัน… เอามาปรับ"); round 2: research of shipped chat apps (`docs/design/S4-chat/research.md`) and 2 plain directions, waiting for the owner to pick
- 2026-12-02: owner chose "1 เธรด"; spec written (`docs/design/S4-chat/spec.md`); design PR #11 ready for review
- 2026-12-02: design merged (#11); Dev 2 started the code on `feat/s4-chat-screen`, screen state machine written first
