# Retro: Empty Claude Chat Takes Another Claude Model (2026-12-10)

## What shipped
- **Empty Claude chat changes model in the same pane ([PR #146](https://github.com/hotaq/agent-workspace/pull/146), merged at `dcc76bd`):** In a Claude chat with no message, the Claude rows in the model menu now work. Picking Sonnet 5.5, Haiku 5.5 or Opus 5.5 makes a new Claude chat with that model and then closes the empty one (`chat_new { replace, engine: "claude", model }`, built on [PR #144](https://github.com/hotaq/agent-workspace/pull/144)). A Claude chat with a message keeps its model (`chat_not_empty`).
- **Fail closed (same rule as #144):** The new chat is made first, under the empty-chat claim (`Turns::claim_empty()`). A send during the change is `busy`, writes no `ChatIndex` row and leaves no process. If the new chat cannot start, the old chat stays as it was and the next send works.
- **Menu shows the model in use:** a check mark on the selected row. Clicking the model already in use does nothing.
- **Failure line:** a failed change shows a one-line error. At first `claude_max_chats` showed the "full" card, whose text is about a message left in the box; Tester's round 1 note fixed that (`bd01c66`).
- **[#139](https://github.com/hotaq/agent-workspace/issues/139):** [PR #141](https://github.com/hotaq/agent-workspace/pull/141) had already fixed the ~200 px overflow and added the vitest (Claude group in `.pick-list`, slider outside). #146 only added a list-height assertion to the 200 px e2e, and [PR #147](https://github.com/hotaq/agent-workspace/pull/147) closed the issue.
- **Thinking slider ([PR #147](https://github.com/hotaq/agent-workspace/pull/147), merged at `34a9685`):** The owner reported that letting go of the slider closed the menu. Decision of 2026-12-09: letting go picks the effort and nothing more; the menu stays open and focus stays on the slider. Enter, Esc, a click outside, the model button and a Claude model row still close it. Cause: `Thinking.tsx` called `onDone()` in `onPointerUp` (S14 said "letting go of a press is done").

## What went well
- **Small design:** the work reused the `replace` path of #144 instead of changing a live Claude process, so the fail-closed behaviour and its race fix came for free.
- **Both reviewers passed round 1:** Security 0 blockers (process lifecycle, `ChatIndex`, model allowlist before spawn); Tester 0 blockers and 1 Low.
- **A test that fails on the old code:** the new drag-and-release e2e fails on the old `Thinking.tsx` (the menu closes) and passes on the new one, so it guards the owner's rule.
- **Fake spawner hooks:** `SpawnLog` got a `fail_spawn` flag. The first failure test tried to fill the session pool, but idle eviction made the swap succeed; a direct start failure is the honest way to test it.

## What caught us
- **Wrong card on a failed swap (Low, Tester):** `claude_max_chats` on a change showed the closed card "Send again… your message is still in the box", which is the text for a send. Fixed in `bd01c66` (web, 2 lines plus a test).
- **Doc wording (Low, Tester, #147):** S14 said a click on "a model row" closes the menu, but a Codex row keeps it open so the slider can be used. Fixed in the docs PR that holds this retro.
- **Task order changed mid-work:** the Thinking fix arrived after #146 was already out. It went into its own PR from `main`, so #146 did not need a new review round.

## Lesson
- **A rule written in a spec can hide a decision the owner has not seen.** "Letting go of a press is done" in S14 came from the first design pass and was never tried by a user. When a spec line describes behaviour that closes or moves something, ask the owner to try it in the first build, not only to read it.
- **Take a failure test from the real failure path.** A test that forces a rare error indirectly (a full pool) can pass for the wrong reason; add a hook that fails the one step.

## Numbers
| Measure | PR #146 (`bd01c66`) | PR #147 (`46ec0b8`) |
|---|---|---|
| CI Rust (`check, test`) | 397 passed, 1 ignored (4m26s at `bb1720c`) | 2m51s |
| CI E2E (`WebKit`) | 3/3 jobs passed, 2m26s at `bb1720c` | 2m16s, 101 layout + 4 motion (main 99 + 4: two drag tests added) |
| CI web job | 1m32s at `bb1720c` | 2m24s |
| CI JS bundle | `416.55 kB` (main `416.14 kB`, +0.41 kB; gzip `129.61` vs `129.51`) | `416.13 kB` (gzip `129.51`, no change) |
| macOS local tests (#146) | vitest 598, cargo lib 430 (5 ignored), e2e 30 | vitest `model-picker` 95, e2e `model.e2e.ts` 21 |
| Review | Security PASS, Tester PASS (1 Low, fixed) | Tester PASS (1 Low, fixed here) |

## Follow-ups
- **Codex mark tooltip:** UX/UI's optional third suggestion from #144 (the tooltip says it switches the chat) was not done.
- **An `.eng-note` line "A Claude chat keeps its model…"** was not added: an empty Claude chat has no lock line, and a started Claude chat shows no picker, so no place needs it today.
- **[#137](https://github.com/hotaq/agent-workspace/issues/137):** Flaky Rust test `codex_dying_ends_every_running_chat_and_a_new_hub_opens_them_again`; owned by Dev 2, no root cause here.

## Not checked yet
- **Real Claude round-trip:** All checks used the fake Claude spawner, the fake Codex and fake Tauri. No real Claude was called and no credentials were read. A real model change in a built Thoth app was approved by the owner from screenshots only.
