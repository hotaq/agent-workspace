# Retro: S23, a Thinking level for Claude chats (2026-12-17)

Covers [#242](https://github.com/hotaq/agent-workspace/pull/242) (PR A, merged `019693b9`), [#241](https://github.com/hotaq/agent-workspace/pull/241) (PR B, `6b96f80a`), [#243](https://github.com/hotaq/agent-workspace/pull/243) (tests, `e5c35e51`), [#244](https://github.com/hotaq/agent-workspace/pull/244) (PR C, `4ed2f27d`) and [#245](https://github.com/hotaq/agent-workspace/pull/245) (`9ff1c127`). All five merged within about 50 minutes on 2026-12-17.

## What shipped
- **A Thinking slider for Claude chats, the same as Codex's** (owner's direction A, "same as Codex"). The pill reads `<model> · <level>`; a started chat keeps its model (locked rows and the hint "This chat stays on <model>. Start a new chat to use another.") and the slider stays live. Five stops: Low, Medium, High, Extra high, Max.
- **[#242](https://github.com/hotaq/agent-workspace/pull/242), PR A (Rust):** one table `MODEL_EFFORTS` (model, levels, start level), `--effort` at spawn, the live change by the control request `apply_flag_settings` before the next message, a refused level is `bad_model`, a new chat starts at the last pick. 1 commit, +685/−50, 11 files.
- **[#241](https://github.com/hotaq/agent-workspace/pull/241), PR B (web):** a per-engine model list, the locked view, one `effortWord` map, one line of copy per stop. 3 commits, +330/−60, 11 files. Bundle +0.93 kB (gzip +0.36).
- **[#243](https://github.com/hotaq/agent-workspace/pull/243), tests only:** closes Tester's gaps G1, G2, G3 of #242. 1 commit, +129/−0, 3 files.
- **[#244](https://github.com/hotaq/agent-workspace/pull/244), PR C (docs, screenshots):** the real-app run and the story. 1 commit (squashed), +27/−6, 7 files.
- **[#245](https://github.com/hotaq/agent-workspace/pull/245):** Sonnet 5.5 starts at `medium`. 3 commits, +30/−16, 4 files.

## What went well
- **The split let A and B run in parallel.** B was built against a written contract (`claude_models_list`, `chat_model` with `inUse` always set, `chat_model_set` with `bad_model`) and mocked until A landed; they merged in either order without a rework.
- **A 0-token probe came before the code.** The CLI's `initialize` answer showed five levels for every alias, no default, and that `apply_flag_settings` accepts any value, so Rust validates the level itself.
- **Tester's mutations were real checks.** In #242 each of the new behaviours had a mutant that failed a test; in #243 five deliberate breaks were all caught. The folder-chat test asserts the exact order `apply, turn, apply, turn, turn` and that all nine gate answers stay `deny`.
- **The real run used 3 Claude messages and proved the live change.** Same process, Low then Max, request level `low` → `max`, thinking tokens 65 → 313, no restart. `.env` stayed refused after the apply (Read refused by the CLI's own path check, `cat` got EPERM from the sandbox).
- **The owner approved the screenshots before the merge of #241**, so no look was changed late.

## What cost rounds and what slipped
- **#241, the copy blocker (UX/UI round 1).** Three level lines in `strings.ts` had lost words ("Thinks harder, most work" instead of "…for most work", and the same for Extra high and Max). The story in the same PR had the right text. Fixed in `3dd1902e` (3 strings and their expected titles); round 2 passed, Tester PASS at the same SHA, with a mutation check (the old text back makes one test fail).
- **#242 / #243, gaps G1–G3 found by mutation.** Tester removed `want_effort` from the `run_dyn` path and all 213 tests still passed (G2); a folder chat with a pick had no test that its gate still refuses (G1); the commands `claude_models_list`, `chat_model` and `chat_model_set` had no routing test (G3). They were no bugs, only unguarded code, and #243 closed them. The old folder fixture did not answer control requests, so the new test first took 121 s instead of 23 s; the fixture was extended.
- **The Sonnet default, a mismatch only the real run exposed.** The table had Sonnet 5.5 at `high`, from the API docs. The real run showed the Haiku pill (Medium) matched the CLI, and a docs summary said Sonnet is `medium` too. The Lead then read the model catalog the CLI itself downloads: `runtime.default_effort` is `medium` for all three models (CLI 2.1.332 picks: user setting, remote flag, catalog default, then `high`). Fixed in #245 with a comment naming the source. It cost one more commit: a second test in `chat/claude_tests.rs` still expected `high` and failed CI, and the e2e mock needed the same change (Tester's L1).
- **A local path leaked into a public repo (L1 on #244).** The story quoted the full path of the shared screenshot folder, with the macOS user name. Security found it. Fixed by replacing it with "the team's shared folder", squashing the branch to one commit and `--force-with-lease` on the own branch, so no commit of the PR holds the path. Old commit SHAs can stay fetchable on GitHub for a while.
- **#245 conflicted with main.** #244 and #245 both appended to the story's Log; after the #244 squash the tails collided. Resolved by keeping every line.

## Lesson
- **Rule change (two):**
  - **Take a default from the source the program really reads, not from a docs summary.** For the Claude levels that is the served model catalog (and the CLI's own order of precedence). Where a real run can check it, do that first; a summary can be right for the API and wrong for the CLI.
  - **Before pushing docs, grep the diff (and every commit of the branch) for the home-folder prefix of a Mac path and for the user name.** A story that quotes a path is easy to write and a public repo cannot unpublish it.
- **Habit, not a rule:** when two open PRs both append to the same log or list, the second one rebases right after the first merges; or put the line in only one of them.
- **Habit:** when a value changes in a table, grep the whole repo for the old value (tests, e2e mocks, fixtures) before the first push; the `engine::claude` test filter missed a test in `chat::claude_tests`, and only the full `cargo test --lib` (822 tests) covered it.

## Numbers
| Measure | Value |
|---|---|
| PRs | 5 (A, B, tests, C, Sonnet fix) |
| Real Claude messages | 3 (budget 3; the third was one turn with 3 model requests) |
| Level proof | request level `low` → `max`; thinking tokens 65 → 313 |
| Review rounds | #242: Tester and Security PASS first round; #241: UX/UI 2 rounds, Tester PASS; #243: PASS; #244: Security 1 finding (L1), fixed; #245: Tester PASS twice (555d51c9, f2ec4bce) |
| Tests | `cargo test --lib` 822 passed (full, at #245); Playwright `claude-thinking` 6/6 |
| CI | 3/3 (web, rust, e2e) at each merge |
| Bundle (#241) | +0.93 kB (gzip +0.36) |

## Follow-ups (in the story)
- **G4** (low): an apply that times out with no Stop, and a message that is not a control answer arriving during an apply. Not tested; by reading, both fail the turn with a protocol error like the refused case.
- **G5** (low): the Codex → Claude handoff (`claude_start_effort`) has no test that the level is inherited.
- **Candidate:** read the model catalog at runtime instead of a constant table, so a served change of a default cannot make the pill wrong. Not decided; the table has a comment and a test that pins the three defaults for now.
- **The level is not kept after reopening a chat from history**, as designed (like Codex today): a reopened chat starts at its model's default. A saved start level (`settings.json`) is only for the owner to ask for.

## Not checked yet
- Opus 5.5 and Sonnet 5.5 were never called with a real level (same code path as Haiku; the table is data). The catalog values come from the Lead's read on 2026-12-17.
- The rebuilt Thoth with #245 was built by the Lead; whether the Sonnet pill reads Medium in the real app was checked by the e2e mock only.
