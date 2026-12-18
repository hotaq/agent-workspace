# S25: `/compact` in a Claude chat

Status: draft, probe done 2026-12-17 (F5), decisions D1 to D4 taken · Owner: Engineering Lead · PR: story (docs only) · Plan step: Claude parity, item 4 ("`/compact`, memory, MCP, in that order"; S21 §Log, `decisions.md` 2026-12-15)

## Goal
In a Claude chat the owner types `/compact`, Claude summarizes the talk so far to free context, and the chat shows it the way a Codex chat does today (S19): a pending line while it runs, then a divider line where it happened, and a context ring that drops. Today `/compact` in a Claude chat answers "isn't available in Claude chats yet" and sends nothing.

## How to read this draft
- Facts first, each with its source. Anything not seen running is marked **unverified**. **2 real Claude calls** so far: the probe (F5). Rows of F1 were read from the binary before the probe; F5 says where the run agreed and where it did not.
- Sources: Thoth at `main` `7d29eb9d`; the **installed CLI 2.1.332** (the one on this Mac; read only: `--help` and the text strings of its binary, never run for a model request); the pinned runtime in `src-tauri/src/runtime/manifest.json` is **SDK 0.3.309 = CLI 2.1.309**, so every CLI fact must be re-checked on the pinned one (S19 notes the same trap).
- The control protocol of the CLI is not a stable public interface (S15). Field names below come from the binary's text, not from a run.

## Facts

### F1. What CLI 2.1.332 offers for compacting in stream-json mode
| # | Finding | Source | Status |
|---|---|---|---|
| Tester | PASS (PR 1) | a17a474a | #253 |
| Security | PASS (PR 1; Info I1 key allowlist and empty content, I2 allowance tied to one turn: both closed in PR 2) | a17a474a | #253 |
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

**Still not known after the probe:** whether `--disable-slash-commands` (folder chats only, `protocol.rs` `folder_args`) turns `/compact` off; the exact shape of the lines the CLI writes to its session file (the probe ran without persistence); the failure texts of fact 7 and a Stop during a compaction (never run); how long a compaction of a big chat takes.

### F5. The probe (2026-12-17, 2 real calls, 0 used by anything else)
**What ran:** `docs/probes/s25-compact-probe.py` at `b1fa4c12`, once, on the **pinned CLI 2.1.309** (the file with the manifest's sha256 in the test app's runtime folder; read, not changed), Thoth's own text arguments (haiku 5.5, low, no tools, no MCP, no persistence), sandbox that refuses writes under HOME. Call A: "Reply with the single word OK." Call B: the user line `/compact`. Only event names, key names and numbers were printed.

| Step | What came out |
|---|---|
| A, a normal turn | `command_lifecycle` ×2 > `system/init` > `system/status` (`requesting`) > stream events > `assistant` > `rate_limit_event` > `result/success` (`num_turns 1`) |
| `get_context_usage` after A | success: `totalTokens 2796`, `maxTokens 1,000,000`, `rawMaxTokens 1,000,000`, `autoCompactThreshold 967,000` |
| **B, `/compact`** | `command_lifecycle` ×2 > **`system/status` `compacting`** > **`system/status` with `compact_result: success`** (its `status` is null) > **`system/init` again** > **`system/compact_boundary`** > **`user` with `isSynthetic: true`** > **`user` with `isReplay: true`** > **`result/success`, `num_turns 0`, `result` text empty**, `modelUsage` has the model |
| `compact_metadata` | `trigger: "manual"`, `pre_tokens 2800`, `post_tokens 521`, `cumulative_dropped_tokens 2279`, `duration_ms 2507`. No `messages_summarized`. |
| `get_context_usage` after B | success: `totalTokens 3150` (same window numbers) |
| Calls | `model_calls=2`, exit 0, no stream events or `assistant` message in B |

**What this settles:**
1. A typed `/compact` **runs** under Thoth's flags, in a one-turn chat, and a **`result` closes it** (`num_turns 0`, empty text). So the turn ends at the `result` as for any turn; no "boundary plus quiet period" rule is needed.
2. The order is `compacting` > `compact_result: success` > `init` > `compact_boundary` > two `user` records > `result`. `trigger` is `manual`, `post_tokens` is present.
3. **`post_tokens` is not the chat's new size.** `pre_tokens` (2800) matches the use before (2796), but `post_tokens` (521) is far below the use after (3150, measured by the CLI). The summary alone seems to count 521 and the rest of the chat's fixed part is outside it (inference, not proven). So "2.8k → 521" would look like a drop the ring does not show, and **the ring must not be set from `post_tokens`**.
4. **`get_context_usage` is the one good source for the ring**: it answers under Thoth's flags (3 of 3 times now: S19 and here), is a control request (no model call), and gives both the use and the window (`maxTokens`) in one answer, before and after a compaction.

**Where the run differs from what the binary text suggested (fact numbers of F1):**
- Row 5: the end of a typed compaction is a **second `status` message with `compact_result`**, not a flag on the first; `compact_output_chars` did not appear.
- Row 6: `cumulative_dropped_tokens` and `duration_ms` are present; `messages_summarized` is not. `post_tokens` exists but is not the whole new size (3).
- Not in the binary text: **two `user` records and a second `system/init`** come inside the compaction turn. **Thoth's decoder refuses a `user` record in a text chat** (`Unsafe: Claude emitted a tool or hook event`, `engine/claude/protocol.rs`) and refuses an `init` after content. Today a compaction would therefore **fail the turn**; PR 1 must accept exactly these records, only while a compaction that Thoth itself asked for is running.
- Row 10 is **not settled**: the `user` record with `isSynthetic: true` is a stream record; the session file's `isCompactSummary` line was not seen (no persistence). Thoth's reader already skips `isSynthetic` lines, which may or may not cover the summary. R3 stays open until the real-app run reads the file's key names.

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
- Decoder: `status:"compacting"` → nothing new for the screen (the pending line comes from Enter, as for Codex); `compact_boundary` → `Event::Compacted` (carries `pre` only; `post_tokens` is not used, F5-3); `compact_result:"failed"` or the failure texts of fact 7 → the Codex error kinds (`rpc`/`turn_failed`), no new kinds. **The turn ends at the `result`** (F5-1). **While a compaction that Rust asked for runs, the decoder accepts the two `user` records and the second `init`** (F5), and nothing else: any `user` record outside a compaction still fails the turn as today (test for both).
- Own time limit for a compaction (it is a model request over the whole chat, not a quick turn): the turn limit of a normal reply is **not** reused blindly; the 30 s `compacting` heartbeat of the CLI counts as activity. The probe's compaction of a tiny chat took 2.5 s; the limit for a big chat has no number yet (set generously, e.g. like the Codex 10-minute turn limit, and check in the real run).
- **Auto compaction** inside a normal turn: the same decoder path sends `chat://compacted` with `turn` = the running turn, so the divider shows where it happened (Codex behaviour).
- **Ring (D2, own PR):** after each turn's `result`, and after a compaction, Rust sends one `get_context_usage` control request (no model call) and emits `chat://context` with `totalTokens` and `maxTokens`; if it does not answer in a few seconds there is no ring (never a guess, S13 rule). `post_tokens` is **not** used for the ring (F5-3). Window and use come from the same answer, so the ring after a compaction shows the CLI's own number (3150 of 1,000,000 in the probe).

### Screen (copy and look are UX/UI's; nothing invented here)
- Reuse the S19 divider "A" and pending line. New or changed strings for UX/UI to approve (**not written here**): the pending/divider lines for Claude (mocks `1200-A-3-compacted-claude-nums`, `-A-4-…pre-only`, `-A-7-failed` exist in `Shared/team/agent-workspace/S19-compaction/`). **The probe changes the numbers question:** the mock "186k → 41k tokens" assumes `post_tokens` is the new use, but it is not (F5-3). Options for UX/UI: the "was 2.8k tokens" line (mock 4, `pre_tokens` only), or no numbers like Codex; the ring carries the after-number; the menu row text (today "Not available in Claude chats yet"); `compact_busy` ("Wait until **Codex** finishes this reply…" names Codex, needs an engine-neutral line); `compact_claude` and the Claude branch of `slash_claude` ("only /compact is planned") change meaning once it works; an arguments note for `/compact <text>`.
- **Saved chat:** the divider is live only, like Codex (S19 decision; D3 asks the Lead to confirm it holds for Claude since the CLI keeps a boundary in its file). What the **reopened** chat must not show is the CLI's own summary text as a user message (R3): the reader skips `isCompactSummary` and the command wrapper lines (fixture-tested).

### Interaction with the S24 queue and Stop
- **While compacting:** like Codex, the box is blocked for sending; Enter and Tab keep the text in the box with the busy notice (no queue grows during a compaction). Esc/Stop: Claude's Stop interrupts the process (S7/S21 rules); a stopped compaction shows `compact_stopped` ("Your messages are unchanged"). **Unverified:** that an interrupt really leaves the chat unchanged; the probe does not test it (fake CLI only).
- **Queue before:** `/compact` runs only when the chat is idle, and the S24 queue is flushed at `done`, so there is no queue to lose. A queue-sent turn that starts at once after `done` simply makes the chat busy, and `/compact` waits (`hold`).
- **`/compact` typed during a reply:** `hold`, nothing sent, text stays (Codex rule). With Tab it must not be **queued as plain text**. Today `queueFromBox` already refuses it (`onEnter(...).kind !== "send"` returns without queueing, S19); that stays true when the Claude row becomes `ok`, and PR 3 adds the test for Claude.

### PR split
| PR | Part | What | Reviewers |
|---|---|---|---|
| **P** | Probe | `docs/probes/s25-compact-probe.py`. **Run once, 2 real calls** (F5). | Lead |
| **1** | Rust, decoder | `compact_boundary` and `compacting`/`compact_result` decoded to events; `Event::Compacted` carries `pre`; the two `user` records and the second `init` accepted **only** inside a compaction Rust asked for. Fake CLI shaped like F5 + fixtures. 0 real calls. | Tester, Security (decoder) |
| **1b** | Rust, ring | `get_context_usage` after each `result` and after a compaction, `chat://context` for Claude (D2, own PR). 0 real calls. | Tester, Security |
| **2** | Rust, command | `chat_compact` for Claude (fixed `/compact` line, label 0, busy/stop/timeout), session reader skips summary and wrapper lines (R3), folder-chat answer from the probe. 0 real calls. | Tester, Security (the one place Rust writes a command) |
| **3** | Web | Claude row `ok`, divider/pending/ring with the Claude strings, Tab on a command-shaped text, e2e at 1200 and 420 px, seeded test per engine. Copy only from UX/UI. | Tester, UX/UI |
| **C** | Real-app run | Own test copy of the app, separate data folder, at most **3 real calls** (below). After PR 3 merges. | Tester |
PR 1, 1b, 2, 3 are merged in order; until PR 3, the Claude row stays "Not available" so no half-built path is reachable.

### Real-app run (PR C): at most 3 real calls, sample prompts only, count stated in the PR
The probe was calls 1 and 2 of the owner's 5 (D4); this run is the other 3. Plan so every shot fits the turns (S24 retro lesson): **call 1** "Reply with just the number 42." (Haiku 5.5, Low); shot 0 = ring after the turn. **Call 2** type `/compact`, Enter; the pending line is shown for a few seconds: take **shot 1 at once in the same step as Enter** (if missed, the e2e shot of PR 3 stands in; no second try); shot 2 = divider and ring at 1200 px, then the **window is resized to 420 px** for shot 3 (no call). **Call 3** "What number did I ask you for?" to see that the summary kept the thread (answer says 42) and the ring after it. Read the session file's line **types and key names only** (not text) in the test app's own data folder to settle fact 10 and R3. The run must never exceed 3.
The Tab-while-compacting and Stop-while-compacting cases are fake CLI and e2e only (no call).

### Tests
- **Rust:** fake CLI that prints the exact sequence of F5 (`compacting` → `compact_result: success` → `init` → `compact_boundary` → synthetic `user` → replay `user` → `result`), also without `post_tokens`; a `user` record **outside** a compaction still fails the turn; failed (`compact_result:"failed"`, each failure text); no boundary and no `result` (the limit ends it, kind `compaction_not_started` like Codex); auto boundary inside a turn; `is_slash_command` still refuses `/compact` through `chat_send`; the constant line is the only command the Claude writer can emit; session reader fixture with `isCompactSummary` and a wrapped `/compact` (neither shown). No test writes the owner's real HOME or Library (stated in each PR).
- **Web (vitest, e2e WebKit 1200 and 420):** Claude row ok; Enter runs; busy/hold; pending line; divider with numbers and with `pre` only; failed; ring; Tab on `/compact`; the seeded S24 queue test with a compaction step.
- **Not tested, by design:** `/compact <instructions>`; folder chats unless the probe says they work.

## Acceptance criteria
- [x] Typing `/compact` in an idle Claude chat compacts it: pending line, then the divider; the ring shows the CLI's own lower use (from `get_context_usage`); the next message still sees the thread.
- [ ] A raw `/compact` (or any command-shaped text) still never goes out as a message; only the fixed constant is written, by Rust, for this command.
- [ ] `/compact` during a reply, a start, or another compaction does nothing and keeps the text; Tab never queues it.
- [ ] Failure (each text of fact 7, a missing boundary, a stop) shows the failed/stopped line and the chat is unchanged; the chat keeps working.
- [ ] An auto compaction in a turn draws the same divider where it happened.
- [x] A reopened compacted chat shows the real messages only: no summary text, no command wrapper (divider is live only, D3).
- [ ] Every new string approved by UX/UI; both widths shot.
- [x] Real run: at most 3 real calls (the owner's 5 less the 2 of the probe), count in the PR (3 used, see Log and `docs/design/S25-claude-compact/README.md`); numbers (bundle, tests) from CI.

## Risks
| # | Risk | What we do |
|---|---|---|
| R1 | **Context loss.** A summary drops detail by design; Thoth's own transcript (`record_turn`, used for a move to Codex, S18) keeps the full text, so a handoff is not poorer than before (**unverified**: check in PR 2). A failed compaction must leave the chat as it was. | Copy says what it does; failed ≠ changed (fake CLI + real run); no auto "compact now" button (S19). |
| R2 | **Compact during a running turn.** The CLI could compact itself (auto) or the owner could type it. | Typed: `busy`/`hold`, one turn guard. Auto: decoded, same divider. A turn time limit must not kill a long compaction (own limit, heartbeat). |
| R3 | **Reopened chat shows the summary** as a user message (reader has no `isCompactSummary` filter, F2) or the title/preview takes it. | Reader filter + fixture in PR 2; confirmed on the real session file in PR C. |
| R4 | **S24 queue.** Tab on `/compact` becomes a queued plain message and goes out as text. | Already refused today (`queueFromBox`); stays so when the row turns `ok`; Claude test in PR 3. Rust refuses it anyway (`is_slash_command`). |
| R5 | **Pinned CLI 2.1.309 ≠ read 2.1.332.** Names or numbers may differ. | The probe ran on the **pinned** binary (F5); the Rust decoder ignores unknown fields; missing numbers show the "pre only" line. |
| R9 | **Loosening the decoder.** PR 1 lets two `user` records and an `init` through, in a chat where any `user` record is today a hard stop (Security gate: tool/hook events). | Only while Rust's own compaction is running; fixtures for both sides; Security reviews PR 1. |
| R6 | **Cost.** A manual compaction is one more model request over the whole chat; cheap on Haiku, large on a long Opus chat. | Only when typed; auto compaction already happens in the CLI (unchanged); note in the story, no extra UI. |
| R7 | **Folder chats** pass `--disable-slash-commands` ("Disable all skills and commands"): `/compact` may not run there. | Out of scope for the first cut; the Claude row stays "not available" in folder chats until the probe's answer is in. |
| R8 | **The probe had no persistence**: a persistent session may compact or write differently. | The real-app run uses a persistent session and re-checks (file key names only). |

## Out of scope
- `/compact <instructions>`, a "Compact now" button, a threshold warning (Codex has none either).
- Folder chats (R7), memory and MCP (next items), changing the auto-compact setting or window (`--autocompact`).
- Keeping the divider in the saved chat (D3).
- Other `/commands` (`/clear`, `/model`): still refused with the existing note.

## Decisions (2026-12-17)
- **D1 (Lead):** refuse `/compact <text>` in v1.
- **D2 (Lead):** the Claude context ring is part of S25, as its own PR in the split (PR 1b); source changed by the probe to `get_context_usage` (F5-4).
- **D3 (Lead):** the divider is live only, like Codex.
- **D4 (owner):** "ยกเว้นเป็น 5 ครั้ง": S25 may make **5 real calls**, 2 for the probe and 3 for the real-app run. An exception for S25 only, not a new cap.
- **Open for UX/UI:** what numbers the Claude divider shows now that `post_tokens` is not the new size (F5-3).

## Tasks
- [x] Research (this draft), 0 real calls
- [x] Probe script written and run once (F5)
- [x] D1 to D4 decided
- [ ] UX/UI: divider numbers and every new string
- [x] PR 1 (decoder, #253 merged)
- [x] PR 2 (#255), PR 1b, PR 3 (#256) merged
- [x] PR C: real-app run (3 real calls, see Log)
- [ ] Reviews: Tester (each PR), Security (PR 1, 2), UX/UI (copy and look: PR 3)

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Follow-ups
- N1 (#255): an owner message that starts with `<command-name>` is hidden after the chat is reopened. Low priority, decide later.

## Sources
- S7 (queue), S13 (context ring), S15 (providers, probe table), S19 (`docs/probes/S19-compaction.md`, Codex and Claude compaction facts, owner decisions), S21 (`docs/stories/S21-claude-commands.md`), S23, S24.
- Code at `main` `7d29eb9d`: `web/src/features/chat/{slash,compact,ContextRing}`, `web/src/app/ChatPane.tsx`, `web/src/copy/strings.ts`, `src-tauri/src/chat/{commands,mod,claude}.rs`, `engine/{mod.rs,claude/protocol.rs,claude/storage.rs}`; CLI 2.1.309 (pinned) run in the probe.
- CLI 2.1.332 on this Mac: `--help` and the binary's text strings only (command definition of `compact`, `compact_boundary` and `status` schemas, failure texts, session-file key names). SDK 0.3.309 `sdk.d.ts` (`SDKCompactBoundaryMessage`, `SDKStatusMessage`, `getContextUsage`).
- UX/UI mocks: `Shared/team/agent-workspace/S19-compaction/` (direction A, Claude states 2, 3, 4, 7).
- Probe: `docs/probes/s25-compact-probe.py` (run once, F5).

## Log
- 2026-12-17: created (draft). Facts and proposal only; **0 real Claude calls**, nothing under the CLI's config folder touched. Probe script written, not run, waiting for D4.
- 2026-12-17: decisions: D1 (Lead) refuse `/compact <text>` in v1; D2 (Lead) ring is part of S25 as its own PR; D3 (Lead) divider live only; D4 (owner): "ยกเว้นเป็น 5 ครั้ง", so S25 may make 5 real calls (2 probe, 3 real-app run), for S25 only, not a new cap.
- 2026-12-17: probe run once on the pinned CLI 2.1.309 (**2 real calls**, haiku, low, `model_calls=2`, exit 0; the Lead approved the run). Result in F5: `/compact` runs and a `result` closes it; `compact_boundary` `manual`, `pre_tokens 2800`, `post_tokens 521`; `post_tokens` is not the new size (`get_context_usage` says 3150), so the ring uses `get_context_usage`; the compaction turn carries two `user` records and a second `init`, which Thoth's decoder refuses today (PR 1 must accept them only inside Rust's own compaction). Not seen: `isCompactSummary` (no persistence in the probe), left to the real-app run. Story updated: PR 1b added, ring source, decoder rule, divider numbers open for UX/UI.
- 2026-12-17: PR 1 (Rust decoder), **0 real Claude calls**. `compact_boundary` becomes `Event::Compacted { pre }` (`pre_tokens` only; `post_tokens` is never read). The two `user` records (`isSynthetic`, then `isReplay`) and the second `init` are taken only in a compaction Rust asked for (`compaction_asked`, used up by the next turn), in the probe's order, same session, text only; any other `user` record stays `Unsafe`. Fake CLI follows the F5 order; fixtures for both sides. Not known: the CLI's failure texts (fact 7), so `compact_empty` ("No messages to compact") cannot be told apart yet and PR 3 falls back to `compact_failed`. An auto compaction inside a turn emits the divider event, but its `user` records stay refused (unverified, left to PR C).
- 2026-12-17: PR 2 (Rust command `chat_compact` for Claude), **0 real Claude calls**. Rust writes the constant line `/compact` itself (the allowance is an argument of that one turn, not a flag that waits: a `chat_send` turn can never use it; a `chat_send` of `/compact` stays `unsupported`). Compaction user record needs a key allowlist and a non-empty text array (Security I1). Reader skips the summary (`isCompactSummary`), `isMeta` lines and the command wrapper, so no title or message comes from them (R3). New error kinds: `compact_empty` (chat has no saved message, nothing started), `busy`, `stopped`, `timeout` (10 min, no heartbeat yet), `turn_failed` (a result with no boundary before it, or a failed one). Failed compaction: the CLI process closes and the next message resumes the saved session (chat stays usable, no ContextLost; test). A result that is ok with no boundary leaves the process. Folder chats: `unsupported` (not probed; whether `--disable-slash-commands` turns `/compact` off needs a real call, left to PR C). Auto compaction in a normal turn still not handled (its user records stay refused). Key list is from CLI 2.1.332 binary text: if the 2.1.309 record carries another key the compaction fails closed and visibly; PR C confirms.
- 2026-12-19: PR 2 rebased onto `main` after #254 (ring). The compaction turn emits `Usage` after its `result` like any turn; `compact_claude` now passes it on (`chat://context`, same turn label as the divider) so the Claude ring comes back after `/compact`; an error or missing answer gives no ring and the compaction still counts. Still **0 real Claude calls**.
- 2026-12-19: PR C real-app run on the build of PR 3 (`main` `c4128d1a`), own test copy of the app with its own data folder; **3 real Claude calls** (Haiku 5.5, Medium, plain chat, sample prompts only; with the probe that is 5 of 5). Call 1 "Remember the word pylon. Reply OK." answered OK. Call 2 `/compact`: pending line with spinner, then the divider "Context compacted"; the CLI's own record says 2877 ms, 2504 tokens before, 712 after; the ring came back a few seconds after the divider ("Context 1% used, 3k of 1.0M tokens"). Call 3 "What word did I ask you to remember?" answered "pylon". Zero-call checks: `/compact` on an empty chat shows `compact_empty`; `/compact keep x` shows `compact_args` and sends nothing. After an app restart the chat shows the two real exchanges only, no divider (D3) and no summary or command text. The CLI's session file has one `compact_boundary` (manual) and one `isCompactSummary` line, so R3 is confirmed on the real file; Thoth's own transcript has neither. CLI 2.1.309 in every record. Not done: folder-chat row in the real app (the native folder picker is not driven in the background; the e2e covers it), `get_context_usage` reply size (not logged: **unverified**), N3 not seen. Details and shots: `docs/design/S25-claude-compact/README.md`.

- 2026-12-19, retro: `docs/retro/2026-12-19-s25-claude-compact.md` (PRs #252 to #257, 5 of 5 real calls, follow-ups in one table). No real calls. The README of the shots now says the shots were taken at a 1200 and a 420 px wide window and the files are scaled (1366×912 and 716×1366) (Tester note on #257).
