# Retro: S30 and S31, fold follow-ups (2026-12-21)
This retro covers the follow-ups to #295. Merge dates are UTC.

| PR | What | Merged | Merge commit |
|---|---|---|---|
| [#297](https://github.com/hotaq/agent-workspace/pull/297) | S30: failed step above the fold, Security I1/I2/I4 from S28, 32 px mouse targets | 2026-12-21 | `121dfaee` |
| [#298](https://github.com/hotaq/agent-workspace/pull/298) | S31: a step that Stop cut off folds | 2026-12-21 | `eda2d8cb` |

## What shipped
- **A failed step stays visible.** A step with exit ≠ 0, or an edit, web or tool step with a real error, sits under the reply with a red exit code. It is not counted in "N steps". This follows the A2 spec, where errors sit above the fold (UX/UI decision; it replaced the " · N failed" idea).
- **A stopped step is not a failure.** A step that Stop or a turn error cut off folds, like a stopped command. A real end that comes later clears the flag.
- **Security S28 follow-ups closed.**
  - I2: the model card refuses edited text and stays open.
  - I4: Mongolian and Khmer invisible marks are stripped.
  - I1: no code change was needed. The Codex lane's allow-list already drops a `thoth/memoryRow` sent by Codex. #297 adds a test and a comment that pin this.
- **Mouse targets are 32 px.** The `.mini` buttons and the Memory ✎ × buttons are drawn at 28 px with a 32 px target. ✎ × show without hover at ≤ 560 px and on touch.

## Real runs
- 1 real Codex call (`ls nonexistent-file`) for #297. The owner approved the 1200 and 420 px shots.
- #298 had no real call. The new S31 integration test covers it, and nothing new shows on screen.

## Decisions
- **Tester Low A:** when every step is pinned, there is no fold line, and the step sits under all the text. Kept, because it matches A2: reply text first, then the visible rows.
- **Tester Low B:** a stopped edit/web/tool step showed as failed. Fixed in #298.

## What went well
- **The follow-ups were small and quick.** All three reviewers passed #297 in one round, and Tester passed #298 in one round.
- **The fact-check of the S29 retro caught a design conflict.** #295 had shipped failed steps inside the fold, which was against A2. #297 fixed it the same day.

## What slipped
- **Security cannot post to GitHub,** so Lead posted its report. Security sent the same report twice; one post was enough.

## Numbers
- #297: 1 commit, 10 files, +129 / −20. Local: vitest 926, e2e WebKit 215, cargo lib 1020.
- #298: 1 commit, 3 files, +23 / −3. Local: vitest 927.
- CI web, rust and e2e passed on both.
- Real engine calls: 1 (Codex).
