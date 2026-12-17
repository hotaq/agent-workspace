# S24: queue and steer while Claude answers

Status: decided, Queue branch (probe done 2026-12-17) · Owner: Engineering Lead · PR: #247 (story) · Plan step: Claude parity, item 3 ("steer and queue", `decisions.md` 2026-12-15; S21 §Log lists it after the Thinking slider, S23)

## Goal
In a Claude chat the owner can type the next message while Claude is still replying, the way they can in a Codex chat (S7): **Tab queues it** (it is sent by itself when the answer ends) and **Enter adds it to the running answer** (steer). Today neither works in a Claude chat. **Decision after the probe (below): Tab queue ships; Enter-steer does not, because in a text-only chat the CLI never folds a message into the running answer.**

## How to read this draft
- Facts first, each with its source. Anything not seen running is marked **unverified**.
- **1 real Claude call** was made, the probe in "The probe" below (budget for the feature: 3; the real-app run uses the other 2). Sources: the Thoth code at `main` `9ff1c127`; the pinned CLI **2.1.309** (the runtime Thoth downloads, `runtime::VERSION`): its `--help`, its `initialize` answer (asked in an empty temporary config folder and an empty folder, with no user message, so no model request and no sign-in), the text strings of the binary, and the types of `@anthropic-ai/claude-agent-sdk` **0.3.309** (`sdk.d.ts`, read from npm in a temp folder, deleted); the earlier probe in S15 (CLI 2.1.332).
- The control protocol of the CLI is not a stable public interface (S15). Every field below is read from the pinned version only.

## Facts

### F1. Codex today (the model to match)
**Rust** (`src-tauri/src/chat/commands.rs`, `codex/conversation.rs`, `engine/mod.rs`):
- `chat_steer { chat, text, turn }` adds `text` to the running turn through Codex `turn/steer`. `turn` is the `chat_send` turn the screen means; Rust sends `expectedTurnId`, so a steer that arrives late never joins the next turn. It answers `{ turn, after }` (`after` = how many of the turn's agent messages come before the steer) once Codex shows the steer in the turn; it emits no event. Refusals: `not_running` (no turn, or it ended first), `stopping`, `busy` (turn 0 = a compaction), `rpc`, `timeout`.
- `Capabilities.steer` is `Steer::{Midturn, Queue, Unavailable}`. Codex says `Midturn`, Claude says `Unavailable`. `Queue` exists and nothing uses it. The web does not read it for this; it tests "is this a Claude chat".

**Web** (`web/src/app/ChatPane.tsx`, `features/chat/chat.ts`; design in S7):
- The **queue lives only in the web**: one queued message (more text is joined on a new line), kept with the turn each line came from. It is sent by `chat_send` after `done`, once no steer of that turn is still in flight (`flushQueue`).
- Keys while Codex answers: **Enter = steer**, **Tab = queue**, Esc = Stop. Buttons: Stop (soft) and a steer button beside the box. A strip above the box shows the queued text with *edit*, *remove* and *send now* (steers it). Steer blocks sit in the thread where Codex took them.
- Stop, a timeout or an error never sends the queue by itself: everything goes back into the box, in turn order (`putBack`, S7 rounds 2 to 6; seeded test `web/src/lib/test/chat-schedule.ts` + `app/chat-lifecycle-seeded.test.tsx`, 250 seeds in CI).
- A steer refused with `not_running` goes first in the queue; other refusals put it back in the box with a notice.

### F2. Claude today
- Rust: `chat_steer` on a Claude chat answers `claude_unsupported` before anything else (`chat/commands.rs`); `Session::steer` for Claude returns the same (`engine/claude/mod.rs`). `chat_send` while a turn runs is `busy`.
- Web: the box takes text while Claude answers, but **Enter does nothing, Tab does nothing, no strip, no steer button** (`!claude` gates in `onKeyDown`, `queueFromBox` and the buttons). The text stays in the box and nothing is lost; the owner can send it after the answer.
- **Wrong hint (unverified in the running app, read from code):** the working hint `T.hint.working` is "Esc to stop · Enter to add · Tab to queue". On a wide window the whole line shows (on a narrow one only the first part, the rest is for screen readers); it is not switched off for Claude, so it promises two keys that do nothing there. Fix in the web PR.
- How Rust runs a Claude turn: one long-lived CLI process per chat (`-p --input-format stream-json --output-format stream-json --include-partial-messages`, text-only: `--tools ""`, `--permission-prompts none`). A turn writes one `user` line and reads until the first `result`; the reader does not expect a second `result` (`engine/claude/process.rs`).

### F3. What the pinned CLI 2.1.309 does with a message that arrives while a turn runs
| # | Finding | Source | Status |
|---|---|---|---|
| 1 | A `user` line on stdin has an optional `priority: "now" \| "next" \| "later"` and an optional `uuid`. The CLI keeps a **command queue**; a message that arrives mid-turn goes into it. | `sdk.d.ts` (`SDKUserMessage`), binary | Read, not run |
| 2 | **`later`** waits and runs as **its own turn** after the current one (its own `result`). S15 saw this: a second input sent after a stream event came back **after** the first answer, as a second result. The S24 probe saw the same for `next` (row 3). | S15 probe (2.1.332, no priority sent), binary | Observed (2.1.332) |
| 3 | **`next`** is **folded into the running turn** (in a turn with several model requests): the turn takes the queued message in between its model requests ("`queued_command` attachments … command(s) queued mid-turn" in the binary; `sdk.d.ts`: "a queued user message folded in mid-turn"). One turn, one `result`. **Not what a text-only turn does, see the probe.** | binary strings, `sdk.d.ts`, probe | Read; **probe: no fold in a text-only turn** |
| 4 | **`now`** puts the message first and acts as "send now": it interrupts the running turn (the `interrupt` request has a `send_now` option; the queue code treats `now` as ahead of everything). | binary strings | Read, not run. Thoth does not need it |
| 5 | **No `priority` is not a safe default.** The CLI picks `next` or `later` from a server-side feature flag (`tengu_pencil_farmer`, default off in the binary). Thoth must always write the priority it means. | binary | Read |
| 6 | **Knowing which message the turn took:** `--replay-user-messages` re-emits stdin user messages on stdout with `isReplay: true` and the `uuid`; `command_lifecycle` frames say `queued`, `processed`, `cancelled`; assistant messages carry the uuid of the send they answer. | `--help`, `sdk.d.ts`, binary | Read, not run |
| 7 | **Taking a message back:** control request `cancel_async_message { message_uuid }` drops a pending message from the queue; it does nothing once the turn took the message in. | `sdk.d.ts`, binary | Read, not run |
| 8 | **Stop and the queue:** a plain `interrupt` leaves queued messages alive and lists them under `still_queued` in its answer; they then run as the next turns. `interrupt` with `cancel_queued: true` drops them. This is not what S7 does (after Stop the queue goes back into the box and nothing is sent). | `sdk.d.ts`, binary | Read, not run |
| 9 | These abilities are advertised in `system/init` `capabilities` (`interrupt_receipt_v1`, `interrupt_cancel_queued_v1`, `interrupt_send_now_v1`, `msg_lifecycle_v1`, …). The `initialize` answer of 2.1.309 lists only `ui_surface_v1` and `mcp_call_result_not_for_model_v1`: the rest shows with the first turn, so it cannot be read for 0 tokens. | the `initialize` probe, binary | Probed (0 tokens) |

### F4. The probe (2026-12-17, 1 real call): `next` does NOT fold into a text-only turn
- **What ran:** one CLI process, pinned 2.1.309, Thoth's own text arguments (model `claude-haiku-5-5`, effort `low`, no tools, no MCP) plus `--replay-user-messages`, in an empty temporary folder, on the owner's approved CLI login, $0.50 cap. Script: `docs/probes/s24-steer-probe.py` (prints only event types, uuid labels, capability names, number of `result`s and whether a result contains `DONE`; no prompt or answer text).
- **Steps:** `initialize`; message A (uuid u1) "count from 1 to 40"; on the first text delta message B (uuid u2, `priority: "next"`) "After the numbers, add the word DONE."
- **Result: 2 `result` lines.** Result 1 (A's answer) has no `DONE`. B waited, then ran as **its own turn**: `queued` while A answered, then after A's `result` and `completed` came `started`, a fresh `system/init`, the replay of u2, B's answer, `result` 2 (contains `DONE`), `completed`. Order seen: `queued, started, init, status, user u1 replay, stream events, [B sent], queued, stream events, assistant, rate_limit_event, result 1, completed, started, init, status, user u2 replay, stream events, assistant, result 2, completed`.
- **Meaning:** with no tool call there is no point between model requests where `next` could be taken in, so it behaves like `later`. The CLI queues the message correctly and in order, but **it is a queue, not a steer**: the second message cannot change the answer already running. Steer in a text-only Claude chat is not possible with this CLI. The same happens whatever `priority` is written, so Rust will not try more.
- **Other things the probe showed:** the full capability list appears in `system/init` (13 names, including `msg_lifecycle_v1`, `interrupt_cancel_queued_v1`, `interrupt_send_now_v1`); every turn starts with its own `system/init`; user lines are echoed with `isReplay: true` and their uuid; `command_lifecycle` frames carry the states `queued`, `started`, `completed` (the `uuid` key was not on them, and Thoth does not need them).
- **Not probed (still unknown):** folder chats with tools on (S17). There a `next` message might fold in between tool calls. Out of scope here; if wanted, it is a later story with its own call and the Security gate.

## Proposal
Queue only, fully web-side. The CLI cannot steer a text-only turn, so Claude says `Steer::Queue` (the variant already exists and nothing uses it) and Thoth keeps the queue in the web, exactly as for Codex. **No Rust change in the queue path.**

### Keys and look (S7 design reused)
- **Tab queues**, Esc stops. Strip above the box (edit / remove), put-back rules and notices are Codex's, with the `claude` gates lifted. No new design.
- **Enter stays as it is for Claude while it answers (does nothing; the text stays in the box)**, decided by the Engineering Lead 2026-12-17. No steer button and no "send now" in the strip for Claude.
- **Working hint fixed:** in a Claude chat it says only "Esc to stop · Tab to queue" (no "Enter to add"). Before changing it, **check in the real app that the wrong hint really shows** (today it is unverified, read from code).
- The web asks Rust what a chat can do (`Capabilities.steer`: Codex `Midturn`, Claude `Queue`) and no longer "is this Claude". A Queue chat shows the strip and Tab; a Midturn chat also shows steer.

### PR split
| PR | Part | What | Reviewers |
|---|---|---|---|
| **1** | Web (+ one line in Rust) | Queue for Claude: lift `!claude` gate in `queueFromBox`, strip and put-back; Claude working hint; read `Capabilities.steer` from Rust. The one Rust line sets Claude to `Steer::Queue` so the web can read it; `chat_steer` still answers `claude_unsupported`. | Tester, UX/UI (look) |
| **C** | Real-app run | At most **2 real Claude turns** (below); with the probe that is the 3 of the budget. After PR 1 is merged. | Tester |
| ~~2, 3~~ | ~~Rust steer, web Enter-steer~~ | **Dropped** by the probe. Not built. | none |

### Real-app run (PR C): 2 real turns, count stated in PR (probe was call 1 of 3)
1. Look first (0 calls): while a turn runs, Claude chat shows the working hint; check what it says before the fix.
2. Queue (2 turns): turn 1 "count 1 to 30" + Tab queues "say OK" -> the queued message goes by itself as turn 2 after `done`.
- Stop-then-queue-back, `busy` and put-back are checked with the fake CLI and the seeded test, not real calls.

### Tests
- **Web (vitest):** the S7 queue tests and the seeded test (`chat-schedule.ts` + `chat-lifecycle-seeded.test.tsx`, 250 seeds) run for a Claude chat with the plan generator taking `steers = 0`: Tab queues, strip edit / remove, the queue is sent after `done`, goes back into the box after Stop / error / `busy`; Enter does nothing; no steer button; the working hint of a Claude chat has no "Enter".
- **Web (e2e WebKit, 1200 and 420 px):** Claude chat running a turn: Tab queues, strip shows, Esc stops and the text goes back; focus never lands on Stop; hint at both widths.
- **Rust:** `Capabilities` of a Claude chat reads `Steer::Queue`; `chat_steer` for Claude still answers `claude_unsupported`.
- **Not tested, by design:** any `user` line with `priority` (Thoth never sends one).

### Rejected: let the CLI hold the queue
The CLI would queue a `priority: "later"` line itself (`queued` -> `started` -> `completed`, proven by the probe). Not used: Stop must put the text back into the box (S7), which would need `cancel_async_message` and a decoder for the replay and lifecycle frames, and a second `result` would arrive in the reader. The web queue needs none of that and matches Codex.

## Acceptance criteria
- [ ] In a Claude chat Tab queues typed text; it is sent by itself after `done`; Stop, error or `busy` put it back in the box and send nothing (Codex's S7 rules, same seeded test).
- [x] The working hint in a Claude chat names only keys that work in it, at 1200 and 420 px; read in the real app after the fix from the accessibility tree at 1200 px (the hint is screen-reader-only while a turn runs, so no shot shows it); 420 px is covered by the e2e shots of PR 1 (see Log).
- [ ] The web asks Rust what a chat can do (`Capabilities.steer`); no `claude` flag decides it.
- [ ] Enter, the steer button and "send now" stay absent for Claude; Claude never writes a `priority` line.
- [x] Real run: at most 2 real turns (the probe was the 3rd call), count stated in the PR; screenshots of the strip at 1200 and 420 px, sample prompts only. Done: 2 turns; strip shot at 1200, 420 px shot is the result only (see Log).
- [ ] Bundle and test numbers come from CI.

## Out of scope
- Steer in a text-only chat: not possible with this CLI (F4).
- Folder chats (tools on): a `next` message may fold in between tool calls there; not probed, own story and Security gate.
- `priority: "now"` (interrupt and send at once) and any "edit a sent message".
- More than one queued message, a queue that survives an app restart (Codex has neither).
- Steering during a compaction (`/compact`).

## Decisions (Engineering Lead, 2026-12-17)
1. The one probe call: approved and made (call 1 of 3). Result in F4: no fold-in, so **Queue branch**.
2. Enter stays as it is for Claude until steer really exists; the misleading hint is fixed in PR 1 after the real app shows it.

## Tasks
- [x] Probe call, result recorded in F4
- [ ] PR 1 (web, one line Rust): queue for Claude, hint, `Capabilities.steer` read from Rust
- [x] PR C: real-app run (2 turns), hint seen after the fix (see Log)
- [ ] Reviews: Tester (each PR), UX/UI (look: PR 1)
- Dropped by the probe: Rust steer (old PR 2), web Enter-steer (old PR 3)

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Sources
- S7 (`docs/stories/S7-queue-steer.md`), S15 (`docs/stories/S15-providers.md`, probe table), S17, S21, S23.
- Code at `main` `9ff1c127`: `src-tauri/src/chat/commands.rs`, `engine/mod.rs`, `engine/claude/{mod,process,protocol}.rs`, `codex/conversation.rs`; `web/src/app/ChatPane.tsx`, `web/src/copy/strings.ts`, `web/src/lib/test/chat-schedule.ts`.
- Probe script and its one run: `docs/probes/s24-steer-probe.py`.
- CLI 2.1.309: `--help` (`--input-format`, `--replay-user-messages`), the `initialize` answer (key names and the capabilities list only), the binary's text strings. SDK 0.3.309 `sdk.d.ts` (`SDKUserMessage.priority`, `SDKControlCancelAsyncMessageRequest`, `SDKControlInterruptRequest.cancel_queued`, `SDKControlInterruptResponse.still_queued`).

## Log
- 2026-12-17: created (draft). Facts and proposal only; no code, 0 real Claude calls.
- 2026-12-17: probe done (1 real call, haiku, low, empty folder): `next` did not fold into a text-only turn, B ran as its own turn (2 results). Branch decided: Queue. Rust steer and web Enter-steer dropped.
- 2026-12-17: PR 1 (web + one small Rust command, 0 real Claude calls). Rust declares what each engine can do (`Steer` on `EngineId`, new static command `chat_capabilities`); the web reads it once per pane (until Rust answers: Claude can do nothing mid-turn, Codex steers as before). Claude: Tab queues into the S7 strip (edit, remove); Enter adds nothing; "send now" is hidden (Claude cannot take a message mid-turn, so it would be a second Stop-and-send). Finding: today Claude's hint ("Esc to stop · Enter to add · Tab to queue") is the screen-reader-only one (`hint sr`, 1x1 clipped) and Tab does nothing for Claude, so sighted users saw no wrong hint, but nothing told them Tab exists. New strings `hint.queue` ("Tab queues it for later") and `hint.workingQueue` ("Esc to stop · Tab to queue") need UX/UI approval. Before/after shots: e2e in WebKit with a fake Tauri; the look in the real app comes with PR C turn 1 (0 extra calls).
- 2026-12-17: follow-up (tests only, 0 real calls): the 250-seed put-back test runs for Claude too (no steers, no send-now); `busy` added to the Claude cases. Found: a queue-sent Claude turn that fails (timeout, error) keeps its text in its own turn (Claude had the message), where Codex (S8 table) gives it back to the box. Seeded test states this per engine.
- 2026-12-17: decision (Engineering Lead): on purpose, a queue-sent Claude turn that times out or errors keeps its text in that turn and does not go back to the box (unlike Codex's S8 table): Claude already received it and it is in the saved chat, so putting it back would invite a duplicate send. No app change.
- 2026-12-17: PR C real-app run done on the build of PR 1 (squash `ea9299e7`), own test copy of the app with a separate data folder; **2 real Claude calls** (Haiku 5.5, Low, plain chat, sample prompts only; with the probe that is 3 of 3). Turn 1: "Write the numbers 1 to 200, one per line, each followed by a one-word comment." While it streamed, "Now reply with just OK." was typed and Tab pressed: (1) the working hint, read from the accessibility tree (it is screen-reader-only, so it is in no shot), said "Esc to stop · Tab to queue"; (2) the text went into the Queued strip (edit and remove buttons), the box emptied, the Stop button stayed, no "send now" and no steer button; (3) when turn 1 finished the queued message went by itself as turn 2 and Claude answered "OK" (no extra call). Not captured: the `hint.queue` line ("Tab queues it for later") shown while text sits in the box during a turn, and a 420 px shot of the strip, because each needs a turn in flight and the budget was spent (the e2e shots of PR 1 cover both); step 4 (Stop puts text back) skipped for the same reason, covered by the fake CLI and seeded tests. Shots in `docs/design/S24-claude-steer-queue/`: `1200-queued.png` (turn 1 streaming, strip shown), `1200-after-turn2.png`, `420-after-turn2.png`. No test wrote the owner's real HOME or Library; the run used the test copy's own data folder.
