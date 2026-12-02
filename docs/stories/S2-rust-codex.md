# S2: Rust talks to Codex

Status: done · Owner: Dev 2 · PR: #6 · Plan step: 2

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
- [x] `src-tauri/src/codex.rs`: `ask(program, text, timeout)`; read-only sandbox, approval `never`, shell/exec/browser/computer-use/plugins/apps/web search off, the user's MCP servers turned off, code-mode host, shell snapshot and hooks off too; private 0700 work folder as cwd; effective config checked before the thread; errors carry no Codex text; writes on their own thread, messages up to 64 KB; any approval request declined, current UTC time passed in `developerInstructions` (Codex has no tools to read a clock)
- [x] One real run on this Mac (`cargo run --example ask`), numbers, README

## Numbers
| Measure | Value | Source |
|---|---|---|
| CI build and test times | in the PR #6 description (no docs-only push after the PR, see the S1 retro) | CI |
| App size change from S1 | 0 B: release binary still 3,187,616 B (the app does not call `codex::ask` until S3) | this Mac |
| Memory with Codex running | app-server 40 MB footprint at peak (the short first start that reads the MCP list has exited by then); caller 1.7 MB | this Mac, `footprint` every 0.2 s |
| Time to answer | 12.8 s from the call to the full answer (two app-server starts, because this Mac's config has MCP servers, + one model turn) | this Mac, one run |
| Real run | "what time is it?" → "It's approximately **5:14 PM in Bangkok** (10:14 AM UTC)." (Mac clock 17:14) | this Mac, `cargo run --example ask` |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | Round 1 at af71918: 4 fixes asked. Round 2: pass; one low note deferred to S3 (deadline check when events arrive nonstop) | 436a41d | [comment](https://github.com/hotaq/agent-workspace/pull/6#issuecomment-7342349617) |
| Tester | Pass at af71918, re-checked and pass at 436a41d (22 Rust tests, timeout case, no leftover process; one real run taken from Dev 2) | 436a41d | [comment](https://github.com/hotaq/agent-workspace/pull/6#issuecomment-7342362721) |

## Log
- 2026-12-02: created (draft); waiting for the owner to approve and sign in to Codex
- 2026-12-02: owner approved → ready
- 2026-12-02: Dev 2 started → in-progress (branch `feat/s2-rust-codex`)
- 2026-12-02: PR #6 opened → review (Tester, Security)
- 2026-12-02: Security asked for 4 fixes (hooks, cwd/config check, error text, blocking writes); fixed with Tester's 2 notes
- 2026-12-02: Security and Tester passed at 436a41d; merged by Engineering Lead → done (merge 11fe51d)
