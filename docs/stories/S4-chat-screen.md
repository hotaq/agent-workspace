# S4: A chat screen with streamed answers

Status: in-progress · Owner: UX/UI (design), then Dev 2 · PR: design draft (this branch) · Plan step: 4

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

## Tasks
- [x] UX/UI: 3 directions with mockups for every state, screenshots, contrast and Delivery Gate (`docs/design/S4-chat/README.md`)
- [x] Round 1 turned down by the owner; round 2 research + 2 directions
- [x] Owner picks a direction: "1 เธรด"
- [x] UX/UI: full spec for the chosen direction (`docs/design/S4-chat/spec.md`)
- [ ] Dev 2: build the screen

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
