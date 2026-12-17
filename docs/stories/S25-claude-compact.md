# S25: `/compact` in a Claude chat

Status: draft, waiting for the probe (not run) · Owner: Engineering Lead · PR: story (docs only) · Plan step: Claude parity, item 4 ("`/compact`, memory, MCP, in that order"; S21 §Log, `decisions.md` 2026-12-15)

## Goal
In a Claude chat the owner types `/compact`, Claude summarizes the talk so far to free context, and the chat shows it the way a Codex chat does today (S19): a pending line while it runs, then a divider line where it happened, and a context ring that drops. Today `/compact` in a Claude chat answers "isn't available in Claude chats yet" and sends nothing.

## How to read this draft
- Facts first, each with its source. Anything not seen running is marked **unverified**. **0 real Claude calls** were made for this draft.
- Sources: Thoth at `main` `7d29eb9d`; the **installed CLI 2.1.332** (the one on this Mac; read only: `--help` and the text strings of its binary, never run for a model request); the pinned runtime in `src-tauri/src/runtime/manifest.json` is **SDK 0.3.309 = CLI 2.1.309**, so every CLI fact must be re-checked on the pinned one (S19 notes the same trap).
- The control protocol of the CLI is not a stable public interface (S15). Field names below come from the binary's text, not from a run.

## Facts

### F1. What CLI 2.1.332 offers for compacting in stream-json mode
| # | Finding | Source | Status |
|---|---|---|---|
| 1 | `/compact` is a **built-in local command**: `type:"local"`, `supportsNonInteractive:true`, `thinClientDispatch:"post-text"`, description "Free up context by summarizing the conversation so far", `argumentHint:"<optional custom summarization instructions>"`, off only with env `DISABLE_COMPACT`. | binary | Read, not run |
| 2 | **No control request compacts.** The control `subtype` names in the binary (`interrupt`, `set_model`, `get_context_usage`, `set_max_thinking_tokens`, `apply_flag_settings`, `reload_plugins` ...) have none for compact. `compact_boundary` exists only as an **output** message. | binary | Read |
| 3 | So the way is a **`user` line whose text is `/compact`**. `post-text` means the command word travels as ordinary text and the CLI process runs it itself. Same route S19's probe B proved for `/model` (ran locally, `num_turns 0`, no model usage, `system/init` again). `/compact` itself was **never run**. | binary, S19 probe | Route read; `/compact` unverified |
| 4 | The command takes **optional text after it** (custom instructions for the summary). | `argumentHint`, call `customInstructions:r` | Read |
| 5 | **Output while it runs:** `system/status` with `status:"compacting"` (a heartbeat every 30 s while it runs); `compact_result: "success" \| "failed"` and `compact_error` on the status that ends it. Fields `compact_output_chars` exist but the binary says they are for an **automatic** compaction only ("absent on a typed /compact"). | binary, `sdk.d.ts` | Read, not run |
| 6 | **Output when it is done:** `system/compact_boundary` with `compact_metadata`: `trigger: "manual" \| "auto"`, `pre_tokens` (int), `post_tokens` (optional int), also optional `duration_ms`, `messages_summarized`, `user_context` (the typed instructions), `cumulative_dropped_tokens`, `preserved_segment`. A typed `/compact` should say `manual`. Display text in the CLI: "Conversation compacted". | binary, `sdk.d.ts` 3835-3868 | Read, not run |
| 7 | **Failure texts** (returned as the command's output, not as a crash): "No messages to compact", "Compaction failed · conversation could not be reduced below the context limit", "Compaction failed · attached media exceeds size limits", "Error during compaction: …", "Compaction canceled.", a `PreCompact` hook can block it (Thoth runs with no hooks). | binary | Read, not run |
| 8 | **Window numbers:** `compact_metadata` has tokens only, no window. The window comes from `result.modelUsage[model].contextWindow` (end of a turn) or a `get_context_usage` control request (S19 real probe: answered under Thoth's flags; haiku `maxTokens` 1,000,000, `autoCompactThreshold` 967,000). | S19, `sdk.d.ts` | Observed (S19, 2.1.309) |
| 9 | **Auto compaction** exists (`autoCompactEnabled`, flag `--autocompact <auto\|tokens>`, env `DISABLE_AUTO_COMPACT`). It emits the same `compacting` status and a boundary with `trigger:"auto"`, **inside a running turn**. | `--help`, binary | Read, not run |
| 10 | Session file: the compaction writes a boundary line and a **summary as a `user` line marked `isCompactSummary`** (also `isVisibleInTranscriptOnly`, and the typed command wrapped in `<command-name>` / `<local-command-stdout>` tags). | binary key names | Read; shapes **unverified** |

**Not known (the probe answers these):** that `/compact` runs under Thoth's flags at all (`--safe-mode`, no tools, no hooks); the order of events and whether a `result` closes it; whether `post_tokens` is present on a typed one; whether a one-message chat can be compacted; whether `--disable-slash-commands` (folder chats only, `protocol.rs` `folder_args`) turns `/compact` off.

### F2. What Thoth does today when a Claude user types `/compact`
- **Web:** `slash.ts` lists `COMMANDS = ["compact"]`; for a Claude chat `rowOf` says `claude` (the menu row reads "Not available in Claude chats yet") and `onEnter` returns `note`: nothing is sent, the text stays in the box, `compact_claude` shows ("/compact isn't available in Claude chats yet. Nothing was sent."). Any other `/word` shows `slash_claude`. Arguments or leading spaces are stopped too (`s.lead`, `s.any`).
- **Rust:** `chat_compact` answers `unsupported` for Claude. `Session::send` refuses any message that is command-shaped (`is_slash_command`, Security I26/I27) with `Unsupported`, **whatever the screen did**, so a raw `/compact` can never go out as a message.
- **Decoder:** `compact_boundary` and `system/status` go to `Message::Ignore` (`engine/claude/protocol.rs`). `Message::Usage` carries `window: None` and is dropped, so a Claude chat has **no context ring** at all (`ContextRing` hides without a window).
- **Saved chat:** a reopened Claude chat is read from the CLI's session file (`storage.rs`, `read_session_for`). It skips sidechain and `isSynthetic` lines and **nothing else**: no `isCompactSummary`, `isMeta` or command-wrapper filter. See risk R3.

### F3. What Codex does in Thoth today (the model to match)
- **Trigger:** the owner types `/compact` (menu row, or the exact text); **no button** (S19 decision). Only the bare command runs; with text after it Codex gets a normal message. Only when the chat is idle: a running reply or a starting chat is `hold`.
- **Rust:** `chat_compact(chat)` → Codex `thread/compact/start` as a **turn of its own, label 0** (the screen numbers messages from 1; a steer for turn 0 is refused `busy`). Resolves when Codex ends it. Rejects `busy`, `not_open`, `unsupported`, `rpc`, `turn_failed`, `stopped`, `compaction_not_started` (10 s rule). Events: `chat://compacted` ({chat, turn}) and `chat://context` (new use).
- **Screen:** from Enter until Rust answers, a pending line "Compacting the context…" (`role=status`), box locked for sending (a message waits "like for a reply": blocked, text stays, `compact_busy`). On success the divider "Context compacted" appears where it happened (the running turn, else after the last turn); failure shows `compact_failed` ("Couldn't compact the context. Your messages are unchanged. Type /compact to try again.") and the text is cleared; `busy`/`not_open` keep the text.
- **Saved:** **nothing.** The line is live only: gone when the chat is reopened (owner decision, S19). An **auto** compaction in a Codex turn draws the same line.
- **Codex numbers:** the line has no numbers (the item has none); the ring drops when `thread/tokenUsage/updated` arrives.

### F4. Parity gaps for Claude, in one view
| | Codex today | Claude today | After S25 |
|---|---|---|---|
| `/compact` runs | ✓ | — | ✓ |
| Pending line, divider | ✓ | — | ✓ (UX/UI mocks A exist: with numbers "186k → 41k tokens", or "was 186k tokens" when `post_tokens` is absent) |
| Context ring | ✓ | — (no window) | ✓ (S19: ring and line ship together) |
| Auto compaction line | ✓ | — | ✓ |
| Saved in chat | live only | n/a | live only (same) |

## Proposal

### Trigger and Rust (the one new rule: Rust writes the command, never the user's text)
- The owner types `/compact` exactly as in Codex (menu row, idle chat). Bare command only. `/compact <instructions>` (CLI supports it, fact 4) stays refused in v1 with the existing note; decision D1.
- New Rust path for a Claude chat in `chat_compact`: writes **one fixed line**, the constant `/compact`, as a user line of the chat's long-lived process, as a turn of its own (**label 0**, like Codex), under the same turn guard (so `busy` while a reply runs and a reply cannot start in the middle). **`is_slash_command` stays exactly as it is** for `chat_send`; the constant never comes from the screen's text. No priority field (S24: always write what you mean; this line goes when the chat is idle).
- Decoder: `status:"compacting"` → nothing new for the screen (the pending line comes from Enter, as for Codex); `compact_boundary` → `Event::Compacted` now carries `{pre, post}` (both optional) for Claude; `compact_result:"failed"` or the failure texts of fact 7 → the Codex error kinds (`rpc`/`turn_failed`), no new kinds. The turn ends at the `result` (or at the boundary plus a short quiet period if the probe shows no `result`: decided from the probe).
- Own time limit for a compaction (it is a model request over the whole chat, not a quick turn): the turn limit of a normal reply is **not** reused blindly; the 30 s `compacting` heartbeat of the CLI counts as activity. Number from the probe.
- **Auto compaction** inside a normal turn: the same decoder path sends `chat://compacted` with `turn` = the running turn, so the divider shows where it happened (Codex behaviour).
- **Ring:** window from `result.modelUsage[model].contextWindow` at each turn's end (no extra call), used from the turn's last usage, and after a compaction from `post_tokens`; no `post_tokens` → ring hidden until the next turn gives a real count (mock 4: never a guess, S13 rule). `get_context_usage` stays an optional later source (D2).

### Screen (copy and look are UX/UI's; nothing invented here)
- Reuse the S19 divider "A" and pending line. New or changed strings for UX/UI to approve (**not written here**): the pending/divider lines for Claude with numbers (mocks `1200-A-3-compacted-claude-nums`, `-A-4-…pre-only`, `-A-7-failed` exist in `Shared/team/agent-workspace/S19-compaction/`); the menu row text (today "Not available in Claude chats yet"); `compact_busy` ("Wait until **Codex** finishes this reply…" names Codex, needs an engine-neutral line); `compact_claude` and the Claude branch of `slash_claude` ("only /compact is planned") change meaning once it works; an arguments note for `/compact <text>`.
- **Saved chat:** the divider is live only, like Codex (S19 decision; D3 asks the Lead to confirm it holds for Claude since the CLI keeps a boundary in its file). What the **reopened** chat must not show is the CLI's own summary text as a user message (R3): the reader skips `isCompactSummary` and the command wrapper lines (fixture-tested).

### Interaction with the S24 queue and Stop
- **While compacting:** like Codex, the box is blocked for sending; Enter and Tab keep the text in the box with the busy notice (no queue grows during a compaction). Esc/Stop: Claude's Stop interrupts the process (S7/S21 rules); a stopped compaction shows `compact_stopped` ("Your messages are unchanged"). **Unverified:** that an interrupt really leaves the chat unchanged; the probe does not test it (fake CLI only).
- **Queue before:** `/compact` runs only when the chat is idle, and the S24 queue is flushed at `done`, so there is no queue to lose. A queue-sent turn that starts at once after `done` simply makes the chat busy, and `/compact` waits (`hold`).
- **`/compact` typed during a reply:** `hold`, nothing sent, text stays (Codex rule). With Tab it must not be **queued as plain text**. Today `queueFromBox` already refuses it (`onEnter(...).kind !== "send"` returns without queueing, S19); that stays true when the Claude row becomes `ok`, and PR 3 adds the test for Claude.

### PR split
| PR | Part | What | Reviewers |
|---|---|---|---|
| **P** | Probe | `docs/probes/s25-compact-probe.py` (in this PR, not run). **2 real calls**, run only after Lead and owner approve. Result recorded in F1/F5 and decides the open "not known" items. | Lead |
| **1** | Rust, decoder | `compact_boundary` and `compacting`/`compact_result` decoded to events; `Event::Compacted` carries numbers; `window` from `result.modelUsage`; ring numbers on `chat://context` for Claude. Fake CLI + fixtures. 0 real calls. | Tester, Security (decoder) |
| **2** | Rust, command | `chat_compact` for Claude (fixed `/compact` line, label 0, busy/stop/timeout), session reader skips summary and wrapper lines (R3), folder-chat answer from the probe. 0 real calls. | Tester, Security (the one place Rust writes a command) |
| **3** | Web | Claude row `ok`, divider/pending/ring with the Claude strings, Tab on a command-shaped text, e2e at 1200 and 420 px, seeded test per engine. Copy only from UX/UI. | Tester, UX/UI |
| **C** | Real-app run | Own test copy of the app, separate data folder, at most **3 real calls** (below). After PR 3 merges. | Tester |
PR 1 to 3 are merged in order; until PR 3, the Claude row stays "Not available" so no half-built path is reachable.

### Real-app run (PR C): at most 3 real calls, sample prompts only, count stated in the PR
Plan so every shot fits the turns (S24 retro lesson): **call 1** "Reply with just the number 42." (Haiku 5.5, Low); shot 0 = ring after the turn. **Call 2** type `/compact`, Enter; the pending line is shown for a few seconds: take **shot 1 at once in the same step as Enter** (if missed, the e2e shot of PR 3 stands in; no second try); shot 2 = divider and ring at 1200 px, then the **window is resized to 420 px** for shot 3 (no call). **Call 3** "What number did I ask you for?" to see that the summary kept the thread (answer says 42) and the ring after it. Read the session file's line **types and key names only** (not text) in the test app's own data folder to settle fact 10 and R3. If the probe already answered the sequence, call 3 may be dropped; the run must never exceed 3.
The Tab-while-compacting and Stop-while-compacting cases are fake CLI and e2e only (no call).

### Tests
- **Rust:** fake CLI that prints `compacting` → `compact_boundary` (with and without `post_tokens`) → `result`; failed (`compact_result:"failed"`, each failure text); no boundary at all (the limit ends it, kind `compaction_not_started` like Codex); auto boundary inside a turn; `is_slash_command` still refuses `/compact` through `chat_send`; the constant line is the only command the Claude writer can emit; session reader fixture with `isCompactSummary` and a wrapped `/compact` (neither shown). No test writes the owner's real HOME or Library (stated in each PR).
- **Web (vitest, e2e WebKit 1200 and 420):** Claude row ok; Enter runs; busy/hold; pending line; divider with numbers and with `pre` only; failed; ring; Tab on `/compact`; the seeded S24 queue test with a compaction step.
- **Not tested, by design:** `/compact <instructions>`; folder chats unless the probe says they work.

## Acceptance criteria
- [ ] Typing `/compact` in an idle Claude chat compacts it: pending line, then the divider; the ring shows the lower use; the next message still sees the thread.
- [ ] A raw `/compact` (or any command-shaped text) still never goes out as a message; only the fixed constant is written, by Rust, for this command.
- [ ] `/compact` during a reply, a start, or another compaction does nothing and keeps the text; Tab never queues it.
- [ ] Failure (each text of fact 7, a missing boundary, a stop) shows the failed/stopped line and the chat is unchanged; the chat keeps working.
- [ ] An auto compaction in a turn draws the same divider where it happened.
- [ ] A reopened compacted chat shows the real messages only: no summary text, no command wrapper (divider is live only, D3).
- [ ] Every new string approved by UX/UI; both widths shot.
- [ ] Real run: at most 3 real calls, count in the PR; numbers (bundle, tests) from CI.

## Risks
| # | Risk | What we do |
|---|---|---|
| R1 | **Context loss.** A summary drops detail by design; Thoth's own transcript (`record_turn`, used for a move to Codex, S18) keeps the full text, so a handoff is not poorer than before (**unverified**: check in PR 2). A failed compaction must leave the chat as it was. | Copy says what it does; failed ≠ changed (fake CLI + real run); no auto "compact now" button (S19). |
| R2 | **Compact during a running turn.** The CLI could compact itself (auto) or the owner could type it. | Typed: `busy`/`hold`, one turn guard. Auto: decoded, same divider. A turn time limit must not kill a long compaction (own limit, heartbeat). |
| R3 | **Reopened chat shows the summary** as a user message (reader has no `isCompactSummary` filter, F2) or the title/preview takes it. | Reader filter + fixture in PR 2; confirmed on the real session file in PR C. |
| R4 | **S24 queue.** Tab on `/compact` becomes a queued plain message and goes out as text. | Already refused today (`queueFromBox`); stays so when the row turns `ok`; Claude test in PR 3. Rust refuses it anyway (`is_slash_command`). |
| R5 | **Pinned CLI 2.1.309 ≠ read 2.1.332.** Names or numbers may differ. | The probe runs on the **pinned** binary; decoder ignores unknown fields; missing numbers show the "pre only" line. |
| R6 | **Cost.** A manual compaction is one more model request over the whole chat; cheap on Haiku, large on a long Opus chat. | Only when typed; auto compaction already happens in the CLI (unchanged); note in the story, no extra UI. |
| R7 | **Folder chats** pass `--disable-slash-commands` ("Disable all skills and commands"): `/compact` may not run there. | Out of scope for the first cut; the Claude row stays "not available" in folder chats until the probe's answer is in. |
| R8 | **`--no-session-persistence` in the probe**: a non-persistent session may compact differently. | The real-app run uses a persistent session and re-checks. |

## Out of scope
- `/compact <instructions>`, a "Compact now" button, a threshold warning (Codex has none either).
- Folder chats (R7), memory and MCP (next items), changing the auto-compact setting or window (`--autocompact`).
- Keeping the divider in the saved chat (D3).
- Other `/commands` (`/clear`, `/model`): still refused with the existing note.

## Decisions needed (Engineering Lead)
- **D1.** `/compact <instructions>`: refuse in v1 (recommended; Codex has no arguments) or pass them on?
- **D2.** Ring in S25 (recommended: S19 said ring and line ship together) with window from `result.modelUsage` and use from `post_tokens`, or only the line now?
- **D3.** Divider live only, like Codex (recommended), although the CLI keeps a boundary in its file?
- **D4.** The probe: **2 real calls** (one `Reply with the single word OK.` turn, then `/compact`, haiku, low, empty folder, sandbox, nothing printed but event names and numbers). With the real run's 3 calls that is **5** for the story (S24 had 3). Approve it, or shrink the real run to 2 calls (drop call 3).

## Tasks
- [x] Research (this draft), 0 real calls
- [x] Probe script written (`docs/probes/s25-compact-probe.py`), not run
- [ ] D1 to D4 decided; probe run and recorded in the Log
- [ ] PR 1, PR 2, PR 3, PR C
- [ ] Reviews: Tester (each PR), Security (PR 1, 2), UX/UI (copy and look: PR 3)

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Sources
- S7 (queue), S13 (context ring), S15 (providers, probe table), S19 (`docs/probes/S19-compaction.md`, Codex and Claude compaction facts, owner decisions), S21 (`docs/stories/S21-claude-commands.md`), S23, S24.
- Code at `main` `7d29eb9d`: `web/src/features/chat/{slash,compact,ContextRing}`, `web/src/app/ChatPane.tsx`, `web/src/copy/strings.ts`, `src-tauri/src/chat/{commands,mod,claude}.rs`, `engine/{mod.rs,claude/protocol.rs,claude/storage.rs}`.
- CLI 2.1.332 on this Mac: `--help` and the binary's text strings only (command definition of `compact`, `compact_boundary` and `status` schemas, failure texts, session-file key names). SDK 0.3.309 `sdk.d.ts` (`SDKCompactBoundaryMessage`, `SDKStatusMessage`, `getContextUsage`).
- UX/UI mocks: `Shared/team/agent-workspace/S19-compaction/` (direction A, Claude states 2, 3, 4, 7).
- Probe: `docs/probes/s25-compact-probe.py` (not run).

## Log
- 2026-12-17: created (draft). Facts and proposal only; **0 real Claude calls**, nothing under the CLI's config folder touched. Probe script written, not run, waiting for D4.
