# Retro: S29, reply in real-time order with a fold (2026-12-21)
This retro covers PR #295. Merge dates are UTC.

| PR | What | Merged | Merge commit |
|---|---|---|---|
| [#295](https://github.com/hotaq/agent-workspace/pull/295) | steps and text in time order, then the A2 fold | 2026-12-21 | `8f8ab3bc` |

## What shipped
- **Steps and text appear in the order they happened.** Before, all steps sat above the reply text. Now an interim sentence, the step it leads to and the next sentence keep their real order.
- **One quiet fold line under the reply (owner direction A2).**
  - The final reply text is on top.
  - Under it, rows the user must see stay visible: "Saved to memory · Undo", the All-chats line, errors and blocked steps.
  - Then one line, `N steps · 12s ⌄`, closed by default. Opened, it lists the steps and the interim text (muted italic) in time order.
  - While running, the line reads `Working… · Running npm test · 9s ⌄` and can be opened.
- **Saved chats** show the step count without seconds. A reply with no steps has no fold. Copy still copies the whole reply.

## How the direction was chosen
1. The owner asked why the steps showed above the reply. Decision: order by real time.
2. The owner then asked whether a long list would be too much, and pointed at Codex, Claude Code and opencode.
3. UX/UI made mocks A, B and C. The owner chose A, "but not on top", and sent a screenshot of the OpenBot chat as the reference.
4. UX/UI made the A2 mock set (12 shots, 1200 and 420 px). Dev built it the same day.

## The real runs
- **4 real Codex calls in all, within budget.** Ordering used 2 (the same prompt on the branch and on main, to compare). The fold used 2 of its 3.
- **Shots from the real app** showed the closed line, the opened list in order, and the memory line above the fold. The owner approved them before the merge.
- **Claude was not run live.** The fake HOME is not signed in. Claude's `result` may hold only the last message (M1, not confirmed live); the fix keeps the streamed split either way. Unit tests and a Tester probe cover it.

## What went well
- **The owner's screenshot settled the open question** faster than another round of questions.
- **M1 was caught before the merge.** Tester gave `88ba8c22` a partial pass with M1 open, closed M1 at `c704f243` and passed `651c56f3`. UX/UI posted PASS on `88ba8c22` and `651c56f3`, and checked `c704f243` by message.
- **Dev dropped the `at` pin for the All-chats line.** That removed the `turnsRef` lag risk instead of patching it.

## What slipped
- **A trailing "…" was reported as a hang.** It was the normal More button and the context ring, seen in the fake-HOME setup. It cost an investigation, and it was not reproduced in the owner's profile.
- **A failed command folds with no hint** (Tester L1). The closed line does not show that a step failed.
- **No real-app shot of the running line.** Unit tests cover it.

## Follow-ups
- L1: pin a failed step above the fold, like errors in the A2 spec (UX/UI decision). A muted ` · N failed` on the fold line is only a stopgap.
- Security I1, I2 and I4 from S28, plus the UX/UI size items (28 px mini buttons, hover-only icons at 420 px, note icon alignment). These are sent to Dev as one PR.
- One real Claude text → command → text run, when the owner can run it in a signed-in profile.

## Lessons
- **Ask for a reference screenshot when the owner's words are short.** "A, but not on top" was open to more than one reading, and the screenshot settled it.
- **Compare against main before calling a bug new.** The "…" showed on main too, so it was not caused by this change.

## Numbers
- 3 commits, 9 files, +343 / −42.
- Local: vitest 925 passed, e2e WebKit 212 passed. CI run 50745258839: web, rust and e2e passed.
- Real engine calls: 4 (Codex). Claude: 0.
