# S3: Chat logic in Rust (no screen)

Status: review · Owner: Dev 2 · PR: #9 · Plan step: 3

## Goal
The Rust side can hold a real conversation with Codex: several turns in one thread, answers streamed piece by piece, and a stop that ends the turn. It is exposed as Tauri commands and events so the S4 screen only has to call them.

## Acceptance criteria
- [ ] First commit fixes the S2 low note from Security: check the deadline before reading the queue when Codex sends events nonstop, with a fake-server test that sends events without stopping
- [ ] A conversation object keeps one `codex app-server` process and one thread across turns; a second message in the same conversation sees the first (checked with the fake server, and once with real Codex)
- [ ] Answer text arrives as a stream of pieces (callback or channel), then a final "done" with the full text; tested with the fake server
- [ ] Stop: ends the current turn quickly (time measured), the conversation can continue afterwards; closing the conversation always stops the process (test proves no leftover process)
- [ ] Only one turn at a time per conversation; a second send while busy returns a clear "busy" error (no queue yet)
- [x] Tauri commands `chat_start`, `chat_send`, `chat_stop`, `chat_close` and events for piece, done, and error, with typed payloads; tested without a screen (Tauri's test runtime, or tests on the layer right under the commands if that is not practical)
- [ ] Errors stay typed and never carry raw Codex text (same rule as S2)
- [ ] Codex keeps the S2 safety settings: it cannot run commands or edit files; approval requests are refused automatically
- [x] `cargo run --example chat` runs two turns plus one stop on this Mac for the manual check
- [ ] CI: Rust job no longer spends most of its time installing system packages (cache or slimmer packages); before/after times in the PR
- [ ] PR lists: time to first streamed piece, time from stop to turn ended, memory during a turn, app size change from S2 (3,187,616 B), CI times

## Out of scope
- Any screen or web code (S4)
- Saving chats, several conversations at once, approving commands, other models

## Real Codex use
One manual run by Dev 2 only (two turns plus one stop). Reviewers reuse it to save the owner's quota.

## Tasks
- [x] S2 low note first: deadline checked before every read from the queue; unit test with a queue that is never empty, and a fake server that sends events without stopping
- [x] `codex::Conversation`: one app-server and one thread for many turns; `send(text, on_piece)` streams pieces and returns the full answer; `stop()` interrupts the turn; one turn at a time (`Busy`); dropping it stops the process
- [x] Tauri commands `chat_start` / `chat_send` / `chat_stop` / `chat_close` and events `chat://piece`, `chat://done`, `chat://error` with typed payloads; tests on Tauri's mock runtime
- [x] `cargo run --example chat`: two turns plus one stop, once on this Mac
- [x] CI: system packages for the Rust job from a cache instead of apt mirrors
- [x] Numbers in the PR

## Numbers
| Measure | Value | Source |
|---|---|---|
| Time to first streamed piece | 7.71 s (turn 1, a fresh thread), 2.44 s (turn 2) | this Mac, `cargo run --example chat`, one run |
| Stop → turn ended | 0.002 s with real Codex; under 1 s is checked in the tests | this Mac, same run |
| Memory during a turn | app-server 41 MB footprint at peak | this Mac, `footprint` every 0.2 s |
| App size change from S2 | +50,368 B: release binary 3,237,984 B (was 3,187,616 B) | this Mac, `tauri build --no-bundle` |
| CI times (before/after the package cache) | in the PR #9 description (no docs-only push after the PR) | CI |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-02: created; owner said logic first ("ทำงาน logic ก่อน") → ready
- 2026-12-02: Dev 2 started → in-progress (branch `feat/s3-chat-logic`)
- 2026-12-02: PR #9 opened → review (Tester, Security)
