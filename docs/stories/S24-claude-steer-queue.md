# S24: queue and steer while Claude answers

Status: draft · Owner: Engineering Lead · PR: — · Plan step: Claude parity, item 3 ("steer and queue", `decisions.md` 2026-12-15; S21 §Log lists it after the Thinking slider, S23)

## Goal
In a Claude chat the owner can type the next message while Claude is still replying, the way they can in a Codex chat (S7): **Tab queues it** (it is sent by itself when the answer ends) and **Enter adds it to the running answer** (steer). Today neither works in a Claude chat.

## How to read this draft
- Facts first, each with its source. Anything not seen running is marked **unverified**.
- **0 real Claude calls** were made (budget for the feature: 3, none used). Sources: the Thoth code at `main` `9ff1c127`; the pinned CLI **2.1.309** (the runtime Thoth downloads, `runtime::VERSION`): its `--help`, its `initialize` answer (asked in an empty temporary config folder and an empty folder, with no user message, so no model request and no sign-in), the text strings of the binary, and the types of `@anthropic-ai/claude-agent-sdk` **0.3.309** (`sdk.d.ts`, read from npm in a temp folder, deleted); the earlier probe in S15 (CLI 2.1.332).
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
| 2 | **`later`** waits and runs as **its own turn** after the current one (its own `result`). S15 saw this: a second input sent after a stream event came back **after** the first answer, as a second result. | S15 probe (2.1.332, no priority sent), binary | Observed once (2.1.332) |
| 3 | **`next`** is **folded into the running turn**: the turn takes the queued message in between its model requests ("`queued_command` attachments … command(s) queued mid-turn" in the binary; `sdk.d.ts`: "a queued user message folded in mid-turn"). One turn, one `result`. | binary strings, `sdk.d.ts` | Read, **not run** |
| 4 | **`now`** puts the message first and acts as "send now": it interrupts the running turn (the `interrupt` request has a `send_now` option; the queue code treats `now` as ahead of everything). | binary strings | Read, not run. Thoth does not need it |
| 5 | **No `priority` is not a safe default.** The CLI picks `next` or `later` from a server-side feature flag (`tengu_pencil_farmer`, default off in the binary). Thoth must always write the priority it means. | binary | Read |
| 6 | **Knowing which message the turn took:** `--replay-user-messages` re-emits stdin user messages on stdout with `isReplay: true` and the `uuid`; `command_lifecycle` frames say `queued`, `processed`, `cancelled`; assistant messages carry the uuid of the send they answer. | `--help`, `sdk.d.ts`, binary | Read, not run |
| 7 | **Taking a message back:** control request `cancel_async_message { message_uuid }` drops a pending message from the queue; it does nothing once the turn took the message in. | `sdk.d.ts`, binary | Read, not run |
| 8 | **Stop and the queue:** a plain `interrupt` leaves queued messages alive and lists them under `still_queued` in its answer; they then run as the next turns. `interrupt` with `cancel_queued: true` drops them. This is not what S7 does (after Stop the queue goes back into the box and nothing is sent). | `sdk.d.ts`, binary | Read, not run |
| 9 | These abilities are advertised in `system/init` `capabilities` (`interrupt_receipt_v1`, `interrupt_cancel_queued_v1`, `interrupt_send_now_v1`, `msg_lifecycle_v1`, …). The `initialize` answer of 2.1.309 lists only `ui_surface_v1` and `mcp_call_result_not_for_model_v1`: the rest shows with the first turn, so it cannot be read for 0 tokens. | the `initialize` probe, binary | Probed (0 tokens) |

### F4. What is still unknown, and why it decides the design
- **A text-only turn has no tool call, so it is one model request.** `next` is folded in *between* model requests. In today's Thoth Claude chats (`--tools ""`) it is **unknown** whether a `next` message during the answer (a) joins the same turn with a second model request after the first answer (one `result`), or (b) waits and becomes its own turn like `later` (two `result`s). Reading the code does not settle it; it needs one real turn. (Folder chats have tools and so real boundaries, but they are S17 and the Security gate, not this story.)
- If Rust ever writes a message that turns into its own turn, a **second `result` arrives that the reader does not expect**, and the next `chat_send` would take it as its own answer. Any steer therefore needs the uuid and the replay echo, and a guard for an extra `result` (see the proposal).

## Proposal
Match Codex in Thoth step by step. Queue first, because it is fully web-side and needs nothing from the CLI; steer only if the one real call shows that it works in a text-only chat.

### Keys and look (the same as Codex, S7 design reused)
- **Tab queues**, **Enter steers**, Esc stops. The strip, its edit / remove / send-now, the steer blocks, the notices and the put-back rules are Codex's, with the `claude` gates lifted. No new design.
- Until steer ships, in a Claude chat **Enter does nothing, as today**, and the hint says only what works ("Esc to stop · Tab to queue"). When steer ships, Enter steers, as in Codex.
- The strip's "send now" button is the steer, so it is hidden for Claude until steer ships.

### PR split
| PR | Part | What | Reviewers |
|---|---|---|---|
| **1** | Web | Queue for Claude: lift the `!claude` gate in `queueFromBox`, the strip and the put-back; a Claude working hint; `Capabilities` read from Rust so the web asks "can this chat steer / queue" and no longer "is it Claude". No Rust change. | Tester, UX/UI (look) |
| **2** | Rust (only if the call shows steer works) | `Steer::Midturn` for Claude. `Session::steer` writes a `user` line with a `uuid` and `priority: "next"`; `--replay-user-messages` added to the text args; the decoder reads the replay echo (`isReplay`) and `command_lifecycle`; the turn loop treats an extra `result` as the end of a *queued turn*, not as the next send's answer; a steer whose turn ended first is withdrawn with `cancel_async_message` and answered `not_running`; Stop uses `interrupt` with `cancel_queued: true` so a steer never outlives Stop. | Tester, **Security** (process args and stdin protocol change) |
| **3** | Web (after 2) | Enter = steer for Claude: lift the remaining gates, steer blocks, steer button and strip "send now"; copy for the Claude refusals. | Tester, UX/UI (look) |
| **C** | Real-app run | At most **3 real Claude turns** (below). Not before the PRs above are merged. | Tester |
| **if the call shows steer does not fold in** | — | Claude says `Steer::Queue` (the variant that already exists): only PR 1 ships, the steer button and Enter-adds are hidden for Claude, and the story records that mid-turn steer is not available in text-only chats. Folder chats can be probed on their own later. | — |

### The one call that settles F4 (not made; the Engineering Lead approves it)
- **What:** one CLI process, the pinned 2.1.309, the exact `text_args` Thoth uses (model `claude-haiku-5-5`, effort `low`, text-only) plus `--replay-user-messages`, run in an empty temporary folder through the sandboxed probe script pattern of S15/S19 with the owner's approved CLI login, a $0.50 cap, nothing kept.
- **Steps:** send `initialize`; send user message A (uuid u1): "Count from 1 to 40, one number per line, nothing else."; on the first `stream_event` text delta send user message B (uuid u2, `priority: "next"`): "After the numbers, add the word DONE."; read until two `result`s or 60 s; send `interrupt` if still running; close.
- **Record, as event types and uuids only (no answer text kept except whether result 1 contains `DONE`):** the `system/init` `capabilities` list; the order of `isReplay` echoes, `command_lifecycle` states, `assistant` uuid stamps and `result`s; the **number of `result`s** (1 = B was folded into the same turn; 2 = B waited and ran as its own turn); whether result 1 contains `DONE`.
- **Cost:** 1 call counted against the budget (it is a probe, not a Thoth turn), at most 2 model requests on the smallest model at low effort.

### Real-app run (PR C): at most 3 real turns, count stated in the PR
1. Queue: turn 1 "count 1 to 30" + Tab queues "say OK" → the queued message goes by itself as turn 2 after `done` (**2 turns**).
2. Steer (only if PR 2 and 3 shipped): a long answer + Enter steers a short instruction → the steer block shows and the answer follows it (**1 turn**).
- Stop-then-queue-back, `not_running`, `stopping`, and the extra-`result` guard are checked with the fake CLI and the seeded test, not with real calls.

### Tests
- **Web (vitest):** PR 1: the existing S7 queue tests and the seeded test (`chat-schedule.ts`, 250 seeds) run with a Claude chat (no steer in the plan: the plan generator takes `steers = 0` for it): Tab queues, strip edit / remove, queue sent after `done`, queue back in the box after Stop / error / `busy`, the working hint for Claude, no steer button. PR 3: the full seeded plan (0 to 3 steers per turn) for Claude, a refused steer (`not_running`, `stopping`, `bad`) puts the text where Codex's does.
- **Web (e2e WebKit, 1200 and 420 px):** a Claude chat with a running turn: Tab queues, the strip shows, Esc stops and the text goes back; focus never lands on Stop; the hint at both widths.
- **Rust (PR 2), with the fake CLI in `process.rs` extended:** the `user` line carries `uuid` and `priority: "next"` (and never a bare line without a priority); a steer is answered only after the echo; a turn that ends before the echo gives `not_running` and a `cancel_async_message` is sent; an extra `result` is not taken as the next send's answer; a message that became its own turn is counted as a queued turn; Stop sends `interrupt` with `cancel_queued: true`; `bad` input (no uuid, a turn for another chat, text too long) is refused before anything is written; mutation checks on each of these.
- **Security (PR 2):** the new stdin lines are built only from validated text and a generated uuid; the args stay a fixed list; no new environment.

## Acceptance criteria
- [ ] In a Claude chat Tab queues the typed text; it is sent by itself after `done`; Stop, an error or `busy` put it back in the box and send nothing (Codex's S7 rules, same seeded test).
- [ ] The working hint in a Claude chat names only keys that work in it, at 1200 and 420 px.
- [ ] The web asks Rust what a chat can do (steer / queue); no `claude` flag decides it.
- [ ] If the call shows steer works: Enter adds the text to the running answer; the steer block shows where Claude took it; a steer that missed the turn goes first in the queue; Stop never leaves a queued or steered message running.
- [ ] If it does not: the steer controls are absent for Claude, and the story says so.
- [ ] Real run: at most 3 real turns, the count stated in the PR; screenshots of the strip and (if shipped) a steer block at 1200 and 420 px, sample prompts only.
- [ ] Bundle and test numbers come from CI.

## Out of scope
- Folder chats (tools on): their own boundaries and the Security gate; a later story.
- `priority: "now"` (interrupt and send at once) and any "edit a sent message".
- More than one queued message, a queue that survives an app restart (Codex has neither).
- Steering during a compaction (`/compact`).

## Open questions for the owner
1. Approve the one probe call above (1 call, haiku, low effort, $0.50 cap)? It decides whether steer is built at all.
2. While steer is not there, should Enter in a Claude chat stay as it is (does nothing; hint says Tab queues), or also queue? Recommendation: stay, so the keys mean the same as in Codex once steer ships.

## Tasks (proposed split)
- [ ] PR 1 (web): queue for Claude, hint, capabilities read from Rust
- [ ] Probe call (needs approval), result recorded here
- [ ] PR 2 (Rust) and PR 3 (web), only if the probe shows steer folds into a text-only turn
- [ ] PR C: real-app run (≤ 3 turns)
- [ ] Reviews: Tester (every PR), UX/UI (look: PR 1 and 3), Security (PR 2)

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Sources
- S7 (`docs/stories/S7-queue-steer.md`), S15 (`docs/stories/S15-providers.md`, probe table), S17, S21, S23.
- Code at `main` `9ff1c127`: `src-tauri/src/chat/commands.rs`, `engine/mod.rs`, `engine/claude/{mod,process,protocol}.rs`, `codex/conversation.rs`; `web/src/app/ChatPane.tsx`, `web/src/copy/strings.ts`, `web/src/lib/test/chat-schedule.ts`.
- CLI 2.1.309: `--help` (`--input-format`, `--replay-user-messages`), the `initialize` answer (key names and the capabilities list only), the binary's text strings. SDK 0.3.309 `sdk.d.ts` (`SDKUserMessage.priority`, `SDKControlCancelAsyncMessageRequest`, `SDKControlInterruptRequest.cancel_queued`, `SDKControlInterruptResponse.still_queued`).

## Log
- 2026-12-17: created (draft). Facts and proposal only; no code, 0 real Claude calls.
