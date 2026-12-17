# Retro: S24, queue a message while Claude answers (2026-12-17)

Covers [#247](https://github.com/hotaq/agent-workspace/pull/247) (story and probe, merge commit `d7682669`), [#248](https://github.com/hotaq/agent-workspace/pull/248) (PR 1, `ea9299e7`), [#249](https://github.com/hotaq/agent-workspace/pull/249) (tests, `2afa0918`) and [#250](https://github.com/hotaq/agent-workspace/pull/250) (PR C, the real-app run, `b0cb9538`). All four merged on 2026-12-17: #247 to #249 within about 55 minutes (11:20 to 12:13 UTC), #250 about three hours later because the real run waited for the owner's screen to be unlocked.

## What shipped
- **Tab queues a message in a Claude chat, like Codex's queue.** The text goes into the S7 strip (edit, remove); when the turn ends it is sent by itself as the next turn; Stop, an error or `busy` put it back in the box. Enter adds nothing, there is no steer button, and "send now" is hidden for Claude (Claude cannot take a message mid-turn, so it would only be Stop and send).
- **Rust says what each engine can do, the web no longer guesses.** `Steer` lives on `EngineId` (Codex = midturn, Claude = queue); one static command `chat_capabilities` returns it; `chat_steer` is refused unless the engine is midturn. No `claude` flag decides it in the web any more.
- **Two new strings,** approved by UX/UI: `hint.queue` ("Tab queues it for later") and `hint.workingQueue` ("Esc to stop · Tab to queue").
- **[#247](https://github.com/hotaq/agent-workspace/pull/247), story and probe (docs):** facts, proposal and `docs/probes/s24-steer-probe.py`. 2 commits, +256/−0, 2 files.
- **[#248](https://github.com/hotaq/agent-workspace/pull/248), PR 1 (web, one small Rust command):** 3 commits, +256/−20, 15 files. Bundle JS 441.76 to 442.34 kB (+0.58), gzip +0.21, CSS unchanged.
- **[#249](https://github.com/hotaq/agent-workspace/pull/249), tests only:** the 250-seed put-back test runs for Claude too, and `busy` joins the Claude cases. 2 commits, +39/−17, 2 files.
- **[#250](https://github.com/hotaq/agent-workspace/pull/250), PR C (docs, 3 screenshots):** the real-app run and the story. 2 commits, 4 files.

## The probe, and why we took the Queue branch
- **One real call** (Haiku, Low, an empty folder, `--max-budget-usd 0.50`, under `sandbox-exec`) asked one question: does a user line with `priority: next` fold into a turn that is already running when that turn is text-only?
- **It does not.** The second message ran as its own turn: 2 results, and only the second had DONE. So Claude cannot take a message mid-turn in a plain chat, and steer has nothing to steer.
- **Result: the Queue branch.** Rust steer and web Enter-steer (PR 2 and 3) were dropped before any code was written, and PR C went from at most 3 turns to at most 2. The CLI could also hold the queue itself with `priority: later`; it was rejected because Stop must put the text back into the box (S7), which would need `cancel_async_message` and a second `result` in the reader.
- **Not probed:** a turn with tools (folder chats). The Lead put them out of scope.

## What went well
- **A probe of about 1 call saved two PRs.** The story named the one unknown, the call was approved and scripted, and its answer picked the branch the same day. The script reads no credentials, uses an env allowlist, and prints only event types and counts.
- **Tester's mutations were real checks.** #248: 9 of 9 web mutations and 3 of 3 Rust mutations were caught, and Codex's Enter-steer stayed unchanged (W1 and W9 show the gate follows `midturn` only). #249: 4 of 4 app-code mutations caught.
- **Tester's two gaps on #248 (L1, L2) were closed by #249 within 14 minutes of #248 merging,** with the same seeds and no app code changed.
- **The real run proved the whole path with 2 calls.** Tab put "Now reply with just OK." into the Queued strip while turn 1 streamed; the box emptied, Stop stayed, there was no "send now"; when turn 1 finished the queued text ran by itself as turn 2 and Claude answered "OK", with no extra call. The test copy of the app used its own data folder, so no test wrote the owner's real HOME or Library.

## What cost time and what slipped
- **The e2e fixture miss in #248.** The first e2e fixture did not answer `claude_models_list`, so the pill in the "after" shots had no level (S23 made the pill read model and level). The fix, `2b7de446`, added 7 lines to `e2e/claude-queue.e2e.ts` only (the fixture answers the models list and `chat_model`, and the test checks the pill reads "Medium" at 420). UX/UI and Tester both confirmed the app code was unchanged between `8fbfb205` and `2b7de446`. Lesson below.
- **A deliberate difference came out of #249.** A queue-sent Claude turn that then fails (timeout or error) keeps its text in that turn; Codex hands it back to the box (S8 table). The Lead decided to keep this on purpose: Claude already received the text, so putting it back would invite a duplicate send, and nothing is lost. An unsent queue still goes back on Stop, error or `busy` and is never sent by itself. The seeded test now states the rule per engine. Whether to show a notice for it is a UX/Lead call, not decided.
- **The real run was blocked for a while by the screen lock.** The first attempt found the owner's screen locked; it was not worked around, the owner was asked, and the run started once the Lead relayed the owner's go. The built test app stayed ready, so the run itself took one pass.
- **#250 conflicted with main** (the story's Log tail again, after #249 merged) and so GitHub showed "no checks reported". After the rebase and `--force-with-lease` on the own branch, CI started and was 3/3.
- **Tester's wording notes N1 and N2 on #250.** The ticked box said the working hint was "seen" at 1200 and 420 px; at 1200 px it is screen-reader-only while a turn runs (`hint sr`), so it was read from the accessibility tree, and at 420 px no turn was in flight. Fixed in `6791a1ab` (2 lines of the story); the 420 px hint is covered by the #248 e2e shots.
- **A worktree was created inside the main checkout** because `git worktree add` got a relative path while running with `-C` on the main checkout. It was moved at once with `git worktree move`; no file of the owner's was touched.

## The gaps, stated
- **`hint.queue` ("Tab queues it for later") was not seen live.** It shows while text sits in the box during a turn; in the run the text was typed and Tab pressed in one batch, so no shot was taken in between.
- **No 420 px shot of the strip.** The 420 px shot in #250 is the final result only; the strip at 420 comes from the #248 e2e shots (a mock with a fake Tauri and sample data).
- **Stop puts the text back was not run live.** It would have cost a third call; it is covered by the fake CLI and the seeded tests (#248, #249).
- **The working hint is in no shot,** by design: it is screen-reader-only while a turn runs with an empty box.

## Lesson
- **Rule change (one):** a status line or tick that says "seen" must say how it was seen (screen, accessibility tree, or mock). A hint that is screen-reader-only cannot be on a screenshot, and a box ticked as "seen at 420 px" when no turn was in flight is a claim the reader cannot check.
- **Habit:** plan the real run so every planned shot is possible inside the turns you have. Here, typing the queued text, taking a shot, and only then pressing Tab would have shown `hint.queue` for 0 extra calls; a longer turn 1 (more lines) would have left time to take the strip at 1200 and at 420 px.
- **Habit:** when a feature depends on something a previous story changed (here, the pill reading model and level), look at what the mock shows in the first "after" shot before sending it to reviewers, so the fixture miss is found by the author.
- **Habit:** "no checks reported" on an open PR can mean a merge conflict; check `mergeable` before waiting on CI.
- **Habit:** give `git worktree add` an absolute path when running it with `-C`.

## Numbers
| Measure | Value |
|---|---|
| PRs | 4 (story and probe, PR 1, tests, real run) |
| Real Claude calls | 3 of 3 (1 probe, 2 real-app run: Haiku 5.5, Low, sample prompts) |
| Probe result | `priority: next` did not fold into a text-only turn: 2 results, B ran as its own turn |
| Review rounds | #247: Lead merge evidence; #248: UX/UI PASS, 0 blocking (`8fbfb205`, `2b7de446`), Tester PASS at `2b7de446`; #249: Tester PASS at `4fedc413`, carried to `fd87a02d`; #250: Tester PASS with 2 wording notes, fixed in `6791a1ab` |
| Mutations caught | #248: web 9 of 9, Rust 3 of 3; #249: 4 of 4 |
| Tests | #248: vitest 846 (author), `cargo test --lib` 823 passed, 0 failed (Tester), vitest `ChatPane` and seeded 218/218; #249: vitest 848 (author), 220/220 (Tester) |
| CI | 3/3 (web, rust, e2e WebKit) at each merge |
| Bundle (#248) | JS 441.76 to 442.34 kB (+0.58), gzip +0.21, CSS unchanged |
| Web and Rust code in #248 | about 30 lines of web code and one static Rust command, called once per pane |

## Follow-ups
- **Decision for the owner or Lead:** show a notice when a queue-sent Claude turn fails and keeps its text? Today the text stays in that turn with its error and no extra line.
- **If a later real run happens:** capture `hint.queue` live, the strip at 420 px and Stop-puts-text-back in the same turns, at 0 extra calls.
- **Candidate, not decided:** probe a turn with tools (folder chats). Steer there is out of scope today, and the probe only covered a text-only turn on the pinned CLI 2.1.309; a CLI bump could change `next`.

## Not checked yet
- Opus 5.5 and Sonnet 5.5 were not used in the real run (Haiku only; the queue code does not depend on the model).
- Folder chats with tools were not probed and not run live.
