# S4: A chat screen with streamed answers

Status: done · Owner: UX/UI (design), Dev 2 (code) · PR: #11, #12 (design), #13 (code) · Plan step: 4

## Goal
The owner opens the app, types a message, and sees Codex's answer appear as it streams in. One conversation, nothing saved yet.

## Acceptance criteria
- [x] UX/UI writes a short spec and wireframe in `docs/design/S4-chat/` (`spec.md`) before any UI code; the owner sees it first
- [x] Screens move to React + TypeScript + Vite (left out of S1 on purpose)
- [x] One window: message list, text box, send button; Enter sends, Shift+Enter adds a new line
- [x] Answer text appears as it streams (not only at the end); a visible "working" state while Codex runs; a Stop button ends the turn and the Codex process
- [x] Clear messages for: Codex not installed, not signed in, process died, timeout; the app never shows raw Codex error text
- [x] Codex keeps the S2 safety settings: it cannot run commands or edit files
- [x] Uses the Tauri commands and events from S3; no new Rust logic unless S3 missed something (S3 missed a turn number on events: added with EL's OK, see Log)
- [x] Web tests for sending, streaming, stop, and each error message
- [x] PR lists: app size change from S3, JS bundle size, window memory while idle and while answering, time to first streamed word, CI times; screenshots of an answer mid-stream and of one error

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
- The window gets narrower or the text box grows while following: the bottom stays in view; once you scrolled up, nothing pulls you down.
- A piece of an ended turn arrives late, while the next turn runs (events and command results travel apart): Rust gives each `chat_send` the next turn number and puts it in the result, the error and every event; the screen drops any piece whose number is not above the last ended turn (Tester, reviews of ab5e3cf and 853b28f).
- "ส่งข้อความเดิมอีกครั้ง" after a timeout, when Rust had closed Codex (S3 closes it if the turn's end is not confirmed): `chat_send` rejects `closed` → `chat_start`, then the same text is sent once, after the line "เปิด Codex ใหม่แล้ว Codex จะจำบทสนทนาก่อนหน้านี้ไม่ได้" (UX/UI copy; it stays); if the start fails, only the start error shows. This happens once: not after Stop, not once text came (the turn ends as usual with its text), and the send after the start cannot start Codex again.
- Send pressed with the keyboard: focus goes to the text box, never stays on Stop (spec 7).

## Tasks
- [x] UX/UI: 3 directions with mockups for every state, screenshots, contrast and Delivery Gate (`docs/design/S4-chat/README.md`)
- [x] Round 1 turned down by the owner; round 2 research + 2 directions
- [x] Owner picks a direction: "1 เธรด"
- [x] UX/UI: full spec for the chosen direction (`docs/design/S4-chat/spec.md`)
- [x] Dev 2: state machine (above), then React + TypeScript + Vite with web tests for every row and edge
- [x] Dev 2: bundled font + license, window min size, event permission for `chat://piece` only
- [x] Dev 2: one real run on the Mac (2 turns + 1 stop), screenshots, numbers, PR

## Numbers
Mac (Apple silicon), release build `tauri build --no-bundle`, theme Hermes. Real Codex run 2026-12-02.

| Measure | Value | Source |
|---|---|---|
| App binary | 3,452,672 B (+198,128 B, +6.09% vs S3 3,254,544 B) | `ls -l target/release/agent-workspace` |
| JS bundle | 232.61 kB (72.98 kB gzip): React 19 + Tauri API + app | `vite build` |
| CSS | 6.58 kB (2.07 kB gzip) | `vite build` |
| Fonts (WOFF2 subset, OFL) | Noto Sans Thai 94,020 B + Oswald 26,240 B = 120,260 B (TTF was 390,740 B) | `pyftsubset --flavor=woff2`, variable axes kept |
| Memory idle (footprint) | app 29 MB, WebKit WebContent 33 MB, GPU 56 MB, Networking 4.5 MB; codex app-server 35 MB | `footprint -p` |
| Memory while answering | app 30 MB, WebContent 132 MB, GPU 72 MB, Networking 5.4 MB; codex 39 MB | `footprint -p`, mid-stream at line 257 of a long answer |
| First piece on screen | 11.61 s after Send (turn 2; S3 saw 2.44 s from Rust, so this mostly is Codex time) | window frames at ~11 fps, first frame with answer text |
| Stop (Esc) to stopped screen | ≤ 2.3 s (Stop button turned back into Send; upper bound, the exact key time was not logged) | window frames |
| Window closed | app, WebKit and codex app-server processes all exit; none left | `ps`, `pgrep` before/after |
| Web tests | 61 (56 screen + 5 config), all pass; no real Codex | `npm test` |
| Rust tests | 42, all pass (S3 logic unchanged) | `cargo test` |
| CI times | in the PR body | GitHub Actions |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | Pass at ab5e3cf (CSP, React text only, OFL fonts, no npm advisories; low note: limit event names and commands per window before a second WebView). Re-review of the turn-number change: pass | 0f90e82 | [comment](https://github.com/hotaq/agent-workspace/pull/13#issuecomment-7346627620) |
| Tester | Failed 853b28f (late piece from an old turn mixed into the new one; 2 retry bugs). Pass at 0f90e82 | 0f90e82 | [comment](https://github.com/hotaq/agent-workspace/pull/13#issuecomment-7346636343) |
| UX/UI | Pass (round 3) against spec + Hermes theme | 0f90e82 | [comment](https://github.com/hotaq/agent-workspace/pull/13#issuecomment-7346612934) |

## Log
- 2026-12-02: created (draft); waiting for the owner to approve
- 2026-12-02: moved from S3 to S4; owner wants the logic first (S3), screens after
- 2026-12-02: owner approved design start ("ออกแบบเลย") → in-progress (UX/UI, branch `design/s4-chat`); 3 directions waiting for the owner to pick one
- 2026-12-02: owner turned down A, B, C ("ไม่ชอบสักอัน… เอามาปรับ"); round 2: research of shipped chat apps (`docs/design/S4-chat/research.md`) and 2 plain directions, waiting for the owner to pick
- 2026-12-02: owner chose "1 เธรด"; spec written (`docs/design/S4-chat/spec.md`); design PR #11 ready for review
- 2026-12-02: design merged (#11); Dev 2 started the code on `feat/s4-chat-screen`, screen state machine written first
- 2026-12-02: Hermes theme approved (#12) and used in place of spec section 1; real run on the Mac (2 turns, a long streamed answer, 1 stop); found and fixed: the view did not stay at the bottom after the window got narrower → review
- 2026-12-02: review round 1: Security pass; UX/UI (stream screenshot taken after the end, disabled error action, Stop icon corner) and Tester (late piece in the next turn, send again after a closed timeout, focus on Stop) fixed with tests
- 2026-12-02: review round 2: UX/UI pass (+ the line after Codex starts again); Tester found a late first piece of an ended turn and two "send again" paths. EL allowed one Rust change in this PR: a turn number on the `chat_send` result, its error and every event (S3 lock, stop, close and timer logic unchanged). Fixed with Rust and web tests
- 2026-12-02: Engineering Lead approved a Rust change: turn number on the `chat_send` result and every event (S3 logic unchanged)
- 2026-12-02: all three reviewers passed at 0f90e82; merged by Engineering Lead → done (merge c60751f)
