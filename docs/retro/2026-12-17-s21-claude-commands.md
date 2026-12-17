# Retro: S21, Claude commands in folder chats, the last three PRs (2026-12-17)

Covers [#236](https://github.com/hotaq/agent-workspace/pull/236), [#237](https://github.com/hotaq/agent-workspace/pull/237) and [#238](https://github.com/hotaq/agent-workspace/pull/238), all merged on 2026-12-17. The earlier S21 PRs (#227–#235) are in the story's log.

## What shipped
- **[#236](https://github.com/hotaq/agent-workspace/pull/236), the real-app run (merged `417a9125`):** 5 commits, +911/−69, 19 files, 4 review rounds. A Claude folder chat ran real commands in a real, signed build under its own identifier; the owner saw the screenshots and said "ผ่าน". The default stayed off in this PR.
- **[#237](https://github.com/hotaq/agent-workspace/pull/237), the compact approval card, direction A (merged `f63a2588`):** 4 commits, +517/−77, 12 files. The title, the +/− counts, a 6-line fold and Decline with `esc`. UX/UI checked the shots from the real app (not the mock).
- **[#238](https://github.com/hotaq/agent-workspace/pull/238), the flip (merged `ee258166`):** 1 commit, +43/−118, 16 files. Commands are on in every build. The Cargo feature `s21-commands`, its CI step, the `claude_commands` Tauri command and the two copy variants are gone; a guard test pins "no feature, the constant is exactly `cfg!(not(test))`".

## What went well
- **The default stayed off until the owner had seen real screenshots.** The flip was then a one-commit PR that mostly deleted code (+43/−118), CI 3/3 green, Security PASS and Tester PASS in the first round, 0 real Claude calls (the real check reopened the saved test chat).
- **The real run found what the fake could not.** After a Stop the CLI writes `[Request interrupted by user for tool use]` and, as an assistant message of model `<synthetic>`, "No response requested." Neither carries an `isSynthetic` flag. The fix matches the whole marker text and the `<synthetic>` model, never a part of a text (a real answer with the same words stays).
- **Reviewers' probes, not only reading.** Tester wrote a throw-away probe of `mcp::saved` (it found F1 below); Security ran a small real `sandbox-exec` probe for the link rule; Tester's mutation checks on the guard test caught `false`, `cfg!(test)` and the feature coming back.
- **UX/UI looked at the real app (#237).** A Claude card drew an empty `<dl>` with an 8 px margin, so the gap between title and diff did not match mock A; fixed in `336468e9` before merge.
- **CI numbers stayed flat:** #237 JS bundle `437.84 → 440.54 kB` (gzip 136.46 → 137.40); #238 `cargo test --lib` 794 passed (795 before: two removed tests, one added), vitest 801, Playwright (claude-commands, claude-folder) 16.

## What cost rounds
- **#236 round 2: the stop marker.** Only the exact `[Request interrupted by user]` was hidden, so the "for tool use" variant came back as a message of the owner (saved history, resume, live).
- **#236 round 3 (Tester FAIL, 1 medium; Security 2 Low):**
  - **F1, rows read back did not match the live row.** A probe of `mcp::saved` showed, for example, `not run: stopped by the owner` had no row live but a declined `command` row after reopening; the why codes `command_time`, `command_disk`, `command_failed` were lost on reading back.
  - **L1 and L2, the sandbox around links** (the profile's write rule for the ancestors of a link's target): found by Security's probe, fixed in round 4.
- **Why these were late:** the live path and the saved-chat path were two pieces of code that decide the same row, and the tests covered each by itself. The CLI's own messages were only seen in the real run, which came after round 1.

## Lesson
- **Rule change (one): when a screen shows something live and also from a saved file, the first PR has one table-driven test that runs the same cases through both and compares the rows** (the live row and the read-back row, case by case, including "no row"). Round 3's F1 was exactly this table.
- A note, not a rule: put the real CLI's quirks (what it writes after Stop, what it writes for an empty turn) into the story's fact list the first time they are seen, so the next reader of the decoder does not meet them first in a review.

## Numbers
| Measure | #236 | #237 | #238 |
|---|---|---|---|
| Review rounds | 4 | 1 (+ a UX/UI fix) | 1 |
| Diff | +911/−69, 19 files | +517/−77, 12 files | +43/−118, 16 files |
| CI | 3/3 (web, e2e WebKit, rust) | web 2m29s, e2e 3m05s, rust 3m37s | 3/3 |
| Real Claude calls | 3 of 3 (earlier) | 0 | 0 |
| Local tests | `cargo test --lib` 795 passed, 5 ignored (round 4, Tester) | — | `cargo test --lib` 794 passed, 5 ignored; vitest 801; Playwright 16 |

## Follow-ups
- **I1** (does the live `tool_use_id` arrive in `tools/call`): still **not verified**; the logs of the real run were removed in the clean-up. The saved-chat path does not depend on it.
- **I3:** sent to UX/UI.
- CI runs only on Ubuntu, so the macOS code is covered by local `cargo test` only.

## Not checked yet
- Thoth rebuilt with `build-thoth.sh` after #238 and the owner using commands in a normal chat: the Lead's step.
