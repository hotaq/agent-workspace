# S2: Rust talks to Codex

Status: review · Owner: Dev 2 · PR: #6 · Plan step: 2

## Goal
The Rust side of the app can start `codex app-server`, send it one message, and get the full answer back. No screen yet: this is checked with tests and one manual run.

## Acceptance criteria
- [ ] A Rust module starts `codex app-server` as a child process and talks JSON-RPC over its stdin/stdout
- [ ] Message types come from `codex app-server generate-json-schema` for the Codex version on this Mac (0.169.0 today); the version is written in the code and README, and a version mismatch gives a clear error
- [ ] One function: send a text message, get the answer text back (or a typed error: Codex not installed, not signed in, process died, timeout)
- [ ] The child process is always stopped when the app closes or the call ends (test proves no leftover process)
- [ ] Tests use a fake app-server (a small test binary or script); CI never calls real Codex
- [ ] One manual run on this Mac answers "what time is it?"; the PR shows the answer text only (no tokens, paths of auth files, or environment)
- [ ] Codex runs with its safest sandbox and approval settings; this story does not let Codex run commands or edit files
- [ ] PR lists: CI build and test times, app size change from S1, memory with Codex running, time to first answer

## Out of scope
- Any chat screen or streaming to the UI (S3)
- Approving commands Codex wants to run (later story)
- Saving chats, other models

## Before starting
The owner runs `codex login` once on this Mac. Agents never see or handle the sign-in.

## Tasks
- [x] Copy the generated schema files we use (Codex 0.169.0) into `src-tauri/codex-schema/0.169.0/`
- [x] Tests first: fake app-server (`src-tauri/tests/fake-codex.py`) and Rust tests for answer, typed errors, declined approvals, safe settings, no leftover process, requests that match the schema
- [x] `src-tauri/src/codex.rs`: `ask(program, text, timeout)`; read-only sandbox, approval `never`, shell/exec/browser/computer-use/plugins/apps/web search off, the user's MCP servers turned off, code-mode host and shell snapshot off too, any approval request declined, current UTC time passed in `developerInstructions` (Codex has no tools to read a clock)
- [x] One real run on this Mac (`cargo run --example ask`), numbers, README

## Numbers
| Measure | Value | Source |
|---|---|---|
| CI build and test times | in the PR #6 description (no docs-only push after the PR, see the S1 retro) | CI |
| App size change from S1 | 0 B: release binary still 3,187,616 B (the app does not call `codex::ask` until S3) | this Mac |
| Memory with Codex running | app-server 40 MB footprint at peak (plus 31 MB for the short settings check before it, which has exited by then); caller 1.6 MB | this Mac, `footprint` every 0.2 s, once |
| Time to answer | 18.8 s from the call to the full answer (two app-server starts + one model turn) | this Mac, one run |
| Real run | "what time is it?" → "It's approximately **5:04 PM** in Bangkok." (Mac clock 17:04) | this Mac, `cargo run --example ask` |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-02: created (draft); waiting for the owner to approve and sign in to Codex
- 2026-12-02: owner approved → ready
- 2026-12-02: Dev 2 started → in-progress (branch `feat/s2-rust-codex`)
- 2026-12-02: PR #6 opened → review (Tester, Security)
