# Retro: S18 L4, moving a chat from Codex to Claude (2026-12-12)

## What shipped
- **[PR #174](https://github.com/hotaq/agent-workspace/pull/174), segments:** a chat row can own later sessions on another engine (`Entry.later`).
  - The home engine owns list, archive and rename.
  - The latest segment owns open and send.
- **[PR #175](https://github.com/hotaq/agent-workspace/pull/175), segment plumbing:** open, send and delete follow the segments.
- **[PR #178](https://github.com/hotaq/agent-workspace/pull/178), delete hardening:**
  - Delete removes the later sessions first, then the home thread, and stays retryable.
  - Open and delete take one lock per chat, keyed by the home thread (`lock_thread`).
- **[PR #184](https://github.com/hotaq/agent-workspace/pull/184), `chat_engine_switch` and the model-menu UI:**
  - Pick a Claude model in a Codex chat and the chat moves at once.
  - A note that only Codex may see blocks the move, and the menu names it before the tap (B11).
  - A pick made while Codex is still answering waits until the reply ends.
  - Shipped behind a flag that was off by default, because Claude would otherwise have started without the earlier talk.
- **[PR #188](https://github.com/hotaq/agent-workspace/pull/188), handoff:**
  - Claude's first send after the move carries a summary of about 6 KB plus the newest messages (`HANDOFF_BYTES`).
  - The divider has a 32 px "Show what it got" link.
  - The flag is now on by default, and the Rust side gates the switch too.
  - The owner approved the look A screenshots before merge.

## What went well
- **Small PRs per layer:** each L4 PR stayed reviewable in one sitting, and the risky parts (delete, locks, redaction) each got their own review.
- **The flag kept the owner's promise.** In #184 the switch worked, but Claude had no context. Dev suggested hiding it until the handoff PR instead of shipping a half feature.
- **Mutation checks every round:** reviewers broke the code on purpose and confirmed that a test failed. This found real gaps, for example `memo.track` in `chat_new` (F2), which then got a test in #188.
- **Owner decisions came before code:** the handoff size and look A were settled first, so the screenshots were approved in one pass.

## What caught us
- **Secrets at boundaries (#188):**
  - **B1, Tester:** a secret left open by the last shortened message leaked into the first newest one.
  - **L3, Security:** a value split across two Codex history items got through when the chat had no transcript.
  - **I17, Security:** a dropped older message broke the open-secret chain.
  - All three were fixed in the PR with tests; three review rounds in total.
- **One lock in some paths, another in others:** `conversation()` still used its own lock (I9), and Claude-home rows were not covered. Both were caught in review and fixed in #184.
- **Memory-only state after a restart:** B11 relied on an in-memory Memo.
  - #184 made it fail closed (L1).
  - L2 remains: after a restart, only the engine ceiling is checked. Tracked in [#189](https://github.com/hotaq/agent-workspace/issues/189).
- **Head moved after review:** #175 and #178 got new commits after a reviewer passed them. `git range-diff`, or a delta-only re-check, settled it before the merge.

## Lesson
- **Any text that crosses an engine boundary needs redaction that holds across message boundaries,** not message by message. Write the split test first: a secret name at the end of one item and the value in the next.
- **State that guards a privacy rule must survive a restart, or fail closed.** Decide which, in the design, not in review.
- **When a feature is only half useful, hide it behind a flag** and get the owner's screenshot approval once, on the full look.

## Numbers
| Measure | #184 (`cac15b3`) | #188 (`d3a1d25`) |
|---|---|---|
| Rust tests (`cargo test --lib`) | 630 passed | 647 passed |
| Web tests (vitest) | 691 (CI) | 692 |
| `index.js` change vs main | +4.37 kB (gzip +1.36 kB) | +0.92 kB (gzip +0.26 kB over all JS) |
| Review rounds | 2 | 3 |
| Mutation checks caught | Tester 5 of 7 | Dev 7 of 7, Tester 7 of 7 (round 3) |

Real Claude and Codex calls: none in these PRs. All tests use fakes.

## Follow-ups
- [#186](https://github.com/hotaq/agent-workspace/issues/186): an archived later thread is never deleted and never reported (I11).
- [#187](https://github.com/hotaq/agent-workspace/issues/187): the Claude session is left behind when its Codex home thread is deleted outside the app.
- [#189](https://github.com/hotaq/agent-workspace/issues/189): unknown Memo after a restart (Security L2).
- [#190](https://github.com/hotaq/agent-workspace/issues/190): forged turns and tags (I14), Rust gate versus web flag (I15), the rebuilt "got" view (I16), `passphrase` in `SECRET_NAMES`, a test for the steer messages.
