# S3: A chat screen with streamed answers

Status: draft · Owner: UX/UI (design), then Dev 2 · PR: — · Plan step: 3

## Goal
The owner opens the app, types a message, and sees Codex's answer appear as it streams in. One conversation, nothing saved yet.

## Acceptance criteria
- [ ] UX/UI writes a short spec and wireframe in `docs/design/S3-chat.md` before any UI code; the owner sees it first
- [ ] First commit fixes the S2 low note from Security: the deadline is checked before reading the queue when Codex sends events nonstop, with a fake-server test that sends events without stopping
- [ ] Screens move to React + TypeScript + Vite (left out of S1 on purpose)
- [ ] One window: message list, text box, send button; Enter sends, Shift+Enter adds a new line
- [ ] Answer text appears as it streams (not only at the end); a visible "working" state while Codex runs; a Stop button ends the turn and the Codex process
- [ ] Clear messages for: Codex not installed, not signed in, process died, timeout; the app never shows raw Codex error text
- [ ] Codex keeps the S2 safety settings: it cannot run commands or edit files
- [ ] Tests: Rust streaming with the fake server; web tests for sending, streaming, stop, and each error message
- [ ] PR lists: app size change from S2 (3.19 MB), JS bundle size, window memory while idle and while answering, time to first streamed word, CI times; screenshots of an answer mid-stream and of one error

## Out of scope
- Saving chats or several conversations (later)
- Approving commands Codex wants to run (later)
- Settings screen, themes, other models

## Tasks
- [ ] Filled in when work starts

## Numbers
| Measure | Value | Source |
|---|---|---|

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-02: created (draft); waiting for the owner to approve
