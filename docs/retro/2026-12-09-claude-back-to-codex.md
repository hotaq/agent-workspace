# Retro: Empty Claude Chat Back to Codex (2026-12-09)

## What shipped
- **Empty Claude chat goes back to Codex ([PR #144](https://github.com/hotaq/agent-workspace/pull/144), merged at `e3d7ce9`):** In a Claude chat with no message, clicking the Codex mark in the model menu opens a new Codex text chat in the same pane (`chat_new { replace }`). The empty Claude chat is released: its process is closed, no index row is written, and no entry stays in the chat map. A chat with a message, a saved chat, or a chat whose turn has begun cannot move (`chat_not_empty`).
- **Fail closed:** If Codex cannot start, the Claude chat stays as it was (open, process alive, next send works, turn numbers unchanged).
- **Web:** Arrow keys, Home/End, Tab and Esc only move focus in the menu; only Enter or a click on the Codex mark switches. A stale provider tab after the engine changed was found by the local E2E and fixed (`shown` resets when the current provider changes).
- **Mock difference:** The PR1 default (Codex mark `aria-disabled` in a Claude chat) differed from the owner-approved mock (mark still clickable). This PR made the back-switch match the mock.

## What went well
- **Two reviewers, same finding:** Security and Tester each blocked round 1 on the same race, found separately, and the fix passed both in round 2 (`fb3d74f`) with 0 blockers.
- **Fail-closed design held:** After the fix every ordering of "send" and "replace" ends safely: a send that began first makes the chat not empty; a send during the change is `busy`; a send after is `Missing`.
- **No collision with the Rename/Archive work:** `ChatIndex` was not touched, so [PR #140](https://github.com/hotaq/agent-workspace/pull/140) and this PR did not overlap.
- **Local E2E before review paid off:** Running Playwright WebKit locally found the stale `shown` tab before a human did.

## What caught us (Security and Tester round 1)
- **Race between replace and send (Medium, `51f7807`):** `replace_empty_claude` took a bare counter claim (`turns` 0 to 1) and then ran `new_chat`, which takes time (it starts Codex). During that gap the Claude session was still open and `chat_send` does not take the open lock, so a send got turn 2, wrote an index row, marked the chat saved, and got an answer. Then replace returned `Ok`, closed the session, and removed the entry. Result: a sent message moved away and an index row left behind. A code comment said such a send "finds the session closed", which was false in that gap. Tester reproduced it 3 of 3 with a Codex stand-in that sleeps 1.5 s.
- **Duplicate turn label (Low):** Rolling the counter back after a failed Codex start could repeat a turn label.
- **Fix (`fb3d74f`):** `Turns::claim_empty()` decides under the same lock as `Turns::begin` (not retired, not saved, no turn began, nothing running, no change or clean-up) and holds `changing` across `new_chat`. The turn counter is no longer touched, so the Low finding went away with it.

## Lesson
- **Work that closes or replaces a chat must claim the chat in `Turns`, under the same lock as `begin`, before any long step.** A counter or a check done earlier, outside that lock, only looks safe: the long step (starting a process) leaves a gap in which a send can still get in. Claim first, hold the claim to the end, and let a failure drop it. Review a claim by asking "what can `chat_send` do while this runs?", and write the test with a slow stand-in that sends in the gap.

## Numbers
| Measure | PR #144 (`fb3d74f`) |
|---|---|
| CI Rust (`check, test`) | 393 passed, 1 ignored (main 386 at `bb79525`) |
| CI E2E (`WebKit`) | 99 layout + 4 motion |
| CI JS / CSS bundle | `416.14 kB` (main `415.07 kB`, +1.07 kB; gzip `129.51` vs `129.24`) / `41.84 kB` (no change) |
| macOS local tests | `chat::` 123, `codex::` 106, vitest 589, QA `chat:: codex::turns` 125 |
| Review | Round 1 blocked by Security and Tester (same race); round 2 passed both |

## Follow-ups
- **An empty Claude chat cannot switch to another Claude model.** The Claude rows in the menu are disabled and none shows a check, so the current model is not visible. UX/UI proposed three small items on PR #144: a check on the current model row, the line "A Claude chat keeps its model. Start a new chat to use another." in `.eng-note`, and a tooltip for the Codex mark that says it switches the chat. No issue is open for these yet.
- **[#139](https://github.com/hotaq/agent-workspace/issues/139):** Model menu follow-ups from #138 (a vitest that the Claude group is inside `.pick-list` and the slider outside it; the list can shrink to 0 in very short windows).
- **[#137](https://github.com/hotaq/agent-workspace/issues/137):** Flaky Rust test `codex_dying_ends_every_running_chat_and_a_new_hub_opens_them_again` (`could not start the app-server`); no root cause yet.

## Not checked yet
- **Real Claude and Codex round-trip:** All checks used the fake Codex (`HubFake`), a fake Claude spawner and fake Tauri. The owner then approved a new Thoth build from screenshots, and it opens as "Codex · Ready".
