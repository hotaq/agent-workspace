# Retro: S25, `/compact` in Claude chats (2026-12-19)
Covers [#252](https://github.com/hotaq/agent-workspace/pull/252) (story and probe, merge commit `a26108ef`), [#253](https://github.com/hotaq/agent-workspace/pull/253) (PR 1, decoder, `a60021a3`), [#254](https://github.com/hotaq/agent-workspace/pull/254) (PR 1b, context ring, `aa610ef7`), [#255](https://github.com/hotaq/agent-workspace/pull/255) (PR 2, `chat_compact`, `adc0c525`), [#256](https://github.com/hotaq/agent-workspace/pull/256) (PR 3, web, `c4128d1a`) and [#257](https://github.com/hotaq/agent-workspace/pull/257) (PR C, real-app run, `ec20b4f6`). All six merged between 2026-12-17 and 2026-12-18 (UTC): #252 to #254 on 12-17, #255 and #256 on 12-18, #257 on 12-18.

## What shipped
- **Typing `/compact` in an idle Claude chat compacts it.** Rust writes one fixed `/compact` line (a raw `/compact` through `chat_send` still stays `unsupported`). The chat shows a pending line with a spinner ("Compacting the context…"), then a divider "Context compacted". The next message still sees the thread.
- **The context ring works for Claude** (`get_context_usage` after each result and after a compaction, event `chat://context`), because the CLI's `post_tokens` is not the new size.
- **Everything else is refused with a plain line and nothing is sent:** `/compact keep x` (compact_args), another slash command in a Claude chat (slash_claude), an empty chat (compact_empty), a busy or starting chat, and Claude folder chats ("Not available in folder chats yet").
- **The reader hides the CLI's own summary and command lines** (`isCompactSummary`, `isMeta`, the command wrapper), so a reopened chat shows real messages only.
- **[#252](https://github.com/hotaq/agent-workspace/pull/252), story and probe (docs):** 2 commits, +345/-0, 2 files.
- **[#253](https://github.com/hotaq/agent-workspace/pull/253), PR 1 (Rust decoder):** 1 commit, +358/-9, 9 files. The two `user` records and the second `init` of a compaction are accepted only inside a compaction Rust asked for.
- **[#254](https://github.com/hotaq/agent-workspace/pull/254), PR 1b (ring):** 2 commits, +393/-13, 7 files.
- **[#255](https://github.com/hotaq/agent-workspace/pull/255), PR 2 (`chat_compact`):** 2 commits, +405/-56, 9 files. Lib tests 846 pass, 0 fail (author).
- **[#256](https://github.com/hotaq/agent-workspace/pull/256), PR 3 (web):** 3 commits, +514/-101, 11 files. New `e2e/claude-compact.e2e.ts` (22 tests at 1200 and 420 px); whole e2e suite 195 passed (author).
- **[#257](https://github.com/hotaq/agent-workspace/pull/257), PR C (docs, 9 shots):** 1 commit, +53/-4, 11 files.

## The probe, and what it changed
- **2 real calls** (Haiku, Low, pinned CLI 2.1.309) before any code. Result: `/compact` runs and a `result` closes it; `compact_boundary` is `manual` with `pre_tokens`; `post_tokens` is **not** the new size (`get_context_usage` said 3150 where `post_tokens` said 521); the compaction turn carries two `user` records and a second `init`, which the old decoder refused.
- **What changed because of it:** the ring got its own PR (1b) fed by `get_context_usage`, and the decoder rule (accept those records only inside Rust's own compaction) became PR 1. The divider shows no numbers (`post_tokens` would have lied).
- **The owner raised the call cap for S25 to 5** (probe 2, real-app run 3). An exception for S25 only, not a new cap.

## What went well
- **The probe's facts were used, not argued.** Each of the three Rust PRs names which probe fact it relies on, and the real-app run later agreed with them (same record order, `post_tokens` not the new size).
- **Tester's mutations were real checks.** #253: 7 of 7 caught. #254: 8 of 10 in round 1; G1 (the `Context(_)` arm in `apply_wanted_effort`) was closed in round 2, G2 (the drain-loop arm, low and optional) still has no test. #256: 8 of 8, then 2 of 3 on later rounds (see below).
- **Security reviewed the one place Rust writes a command** (#255) and closed its I1 and I2 from #253 (PASS at `e184cfc5` and `abee3e72`, 2 new Info).
- **The real run settled R3 on the real session file:** one `compact_boundary` (manual) and one `isCompactSummary` line in the CLI's file, neither in Thoth's own transcript. Reopened chat: real messages only, no divider (D3), no summary or command text.
- **Numbers from the real run:** 3 real calls, compaction 2877 ms in the CLI's record (about 2.7 s on screen), 2504 tokens before and 712 after, ring back a few seconds later at "1% used, 3k of 1.0M".
- **No test wrote the owner's real HOME or Library;** the real run used its own app identifier and data folder.

## What cost time and what slipped
- **#255 conflicted after #254 merged.** PR 2 was based on `main` before the ring landed, and both touched the Claude fake CLI and test fixtures. The rebase (`8557cdbd`) needed a second Security and Tester round, and #255 merged a day after it was opened (12-17 to 12-18). The follow-up `abee3e72` also made the compaction turn pass its `Usage` on, so the ring comes back after `/compact`. A rebase onto a just-merged sibling PR should happen the moment the sibling merges, not when review is nearly done.
- **A divider bug in #256 was caught on shots, not by tests.** The divider at the end of a finished turn jumped (it was drawn above the reply's actions, while the pending line sat below them). The fix (`5d21b67f`) draws the end-of-turn divider after the reply actions, same place as the pending line; a mid-reply divider stays inside the turn. The tests had passed with the wrong order because they asked "is there a divider", not "where".
- **The owner asked for a spinner on the pending line,** which added a round: `3f4a9d35` puts the existing `spin-s` span (decorative, `aria-hidden`) before the text in both pending lines (Claude and Codex), no new CSS; under reduced motion the global rule stops it. 3 Tester rounds in total on #256, UX/UI PASS at the first head and on the delta.
- **The real run could not use the first setup.** A copy of the app with a link to the smoke data folder showed "Claude · not set up yet": Claude's sign-in seems to belong to the data folder's path, not to its content (inferred, not proven). The run was rebuilt from the same commit with the smoke folder's own identifier (a build setting, no code change; 45 s on a cloned build folder). It is now written here and in the README of the shots.
- **Tester's note on #257:** the README said the shots are "1200 and 420 px wide" while the files are 1366×912 and 716×1366 (shot at that window width, files scaled to 1366 px on the long side). Fixed with this retro.

## Gaps, stated
- **Folder-chat row not seen live.** The native folder picker could not be driven in the background; the e2e (mock) covers the row and the notice.
- **`get_context_usage` reply size (Security I1 to I3) is unverified.** The app does not log it; the code caps it, but no real reply was measured.
- **No 420 px shot of the pending line.** Only one try at it was allowed for the real run (the pending line lasts about 3 s); the 420 px pending shot is the e2e mock's.
- **Auto compaction in the middle of a normal turn is not handled** (pre-existing, from #253): its `user` record is refused, so such a turn would fail visibly. Not seen in any real run.
- **N3 not seen,** because no error happened and it was not forced.

## Lesson
- **Rule change (one):** a status line or tick that says "seen live" must say what was real. The ring check in the real run was read from the accessibility tree and a shot; the folder-chat row was only a mock. Say which.
- **Habit:** when a PR shows something in a position (a divider, a line under a reply), test the position, not only the presence. The jump was visible in one shot and invisible to tests that only counted dividers.
- **Habit:** rebase a stacked or sibling PR as soon as the sibling merges; each rebase on a Rust PR costs two review rounds.
- **Habit:** before a real run that needs sign-in, check the data folder's path matches the one that was signed in. If it does not, build with that identifier first (about a minute on a cloned build folder), instead of testing a link.
- **Habit:** state the size of a shot as how it was taken ("taken at a 1200 px wide window, files scaled to 1366×912"), not as the file's size.

## Numbers
| Measure | Value |
|---|---|
| PRs | 6 (story and probe, PR 1, PR 1b, PR 2, PR 3, real run) |
| Real Claude calls | 5 of 5 (2 probe, 3 real-app run: Haiku 5.5) |
| Compaction (real) | 2877 ms CLI record, about 2.7 s on screen; 2504 tokens before, 712 after; ring 1% (3k of 1.0M) |
| Review rounds | #253: Tester PASS, Security PASS (7 of 7 mutations); #254: 2 rounds each, Tester G1 closed; #255: 2 rounds each (rebase after #254); #256: Tester 3 rounds, UX/UI PASS and PASS on the spinner delta; #257: Tester PASS, one low wording note |
| Mutations caught | #253 7 of 7; #254 8 of 10 (round 1); #255 12 of 14 at `e184cfc5` (N5 survived as equivalent, N10 low) and 2 of 3 at `abee3e72` (the miss is G3); #256 8 of 8 and later 2 of 3 |
| Tests | #255 lib 846 pass (author); #256 e2e 195 passed (author), vitest `ChatPane`, `slash`, `compact` 259 passed (Tester, round 1) |
| CI | 3/3 (web, rust, e2e WebKit) at each merge |

## Follow-ups
| # | Item | Where it comes from | Owner / next step |
|---|---|---|---|
| N1 | An owner message that starts with `<command-name>` is hidden after the chat is reopened (the reader treats it as the command wrapper). | #255 | Low priority; Lead decides whether to narrow the filter |
| N3 | The ring updates once before an error on a compaction turn (Tester's G4 on #255). Not seen in the real run. | #255 | Check if it ever shows; a fake CLI test first |
| G3 | No test for the `window.is_some` filter (the miss in the 2 of 3 mutations on #255). | Tester, #255 | Add a test, 0 real calls |
| G2 | #254: the drain-loop arm has no test (low, optional; G1 was closed). | Tester, #254 round 2 | Optional test, 0 real calls |
| N10 | #255: the only `isMeta` test line is also wrapper-shaped, so the reader test passes even if it shows plain `isMeta` lines. | Tester, #255 | Add one `isMeta` line that is not wrapper-shaped |
| CF | `contextFrom` is not reset when the engine changes (the effect clears `context` only). | Tester, #256 | Reset it with `context`, or write down why not |
| SP | No test for the spinner on the empty-chat pending line (ChatPane, around the empty-chat pending render). | Tester, #256 | Add a test for the empty-chat pending line |
| I1–I3 | `get_context_usage` reply size not measured (Security). | #253, #255 | Log the size once in a real run, or accept the code cap as the guard |
| F | Folder-chat row not verified live (native picker). | #257 | Check in a real run if the picker can be driven, otherwise keep the e2e |
| AC | Auto compaction in the middle of a turn: its `user` record is refused (pre-existing). | #253 | Probe on a long chat before enabling; needs a real call and Lead's OK |
| SF | Smoke data folder login: a link to the folder shows "not set up yet"; the run needs an app built with the folder's own identifier. | #257 | Keep the recipe in the README; check by building, not by linking |

## Not checked yet
- Opus 5.5 and Sonnet 5.5 not used in the real run (Haiku only; the compaction code does not depend on the model).
- Claude folder chats: `/compact` is refused (R7) and never tried against the real CLI.
- Compaction of a large chat: the real run compacted a tiny chat (2504 tokens); the 10-minute limit has no number measured on a big one.
