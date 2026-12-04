# Retro: S8 saved chats (2026-12-04)

## What happened
- **Owner's choices:**
  - layout A, a 272 px list on the left and a drawer at ≤ 560 px
  - a chat keeps answering in the background when you switch
  - no delete or rename yet
- **Probes before design:** two probes on real Codex 0.169.0 (#48, #50) settled the design first:
  - `thread/list` filtered by cwd can tell app chats from CLI chats.
  - Resume restores history and memory.
  - One app-server answers many threads at once.
- **Story and notes:**
  - The story (#49), Dev 2's logic notes with the order table (#51), and UX/UI's answers (#52) were merged before any code.
  - S8 was size L, but the code still went in as one PR (#53: Rust hub plus screen). It was not split by layer as FLOW 6E asks.
- **Review rounds:** the full tables are in the PR body.
  - A round before the new rules, then rounds 1, 2 and 3 under FLOW 6, then two extra small commits.
  - Round 2 had 3 races between send, Stop, timeout and release, decided under different locks. The Engineering Lead stopped point fixes and asked for one turn state machine per chat under one lock (9c2cd2d).
  - The first Stop rule from the Engineering Lead ("cut only that chat after 1 s") was wrong. Security showed from upstream code that `thread/unsubscribe` does not end a Codex turn. The rule was replaced, and FLOW now says to check a rule against real behaviour before announcing it.
- **Real run:** release build, real Codex, 6 chats with example prompts.
  - Memory: 260.7 MiB with 1 chat, 301.0 MiB with 3, 282.6 MiB with 6 (app + WebKit + Codex).
  - Going from 1 to 6 chats adds about 14 MiB to Codex and 14 MiB to WebKit, since all chats share one Codex process.
- **Numbers:**

  | Measure | Before S8 (e32f0ef) | After S8 (3ef3b02) |
  |---|---|---|
  | JS | 301.8 kB (93.2 kB gzip) | 318.6 kB (98.9 kB gzip): +16.8 kB, +5.6 kB gzip |
  | App binary | 3,568,784 B | 3,635,008 B: +66 kB |

  - Tests at merge: web 236, Rust 108.
  - The seeded tests run 250 rounds in CI; 20,000 rounds passed once on the Mac.
- **Merged** at 3ef3b02 as 87f2530, after Security and Tester passed, UX/UI passed the real-run screenshots, and the owner approved them.

## Did the new review rules (FLOW 6) cut rounds?
Partly.
- **Labels worked:** 6 findings were marked follow-up and did not hold the merge. They are listed in the story.
- **One round with everyone worked:** round 1 brought 8 findings from Security, Tester and UX/UI at once, fixed in one commit (c30db20).
- **The cap of 2 rounds did not hold:**
  - After round 2 the Engineering Lead chose a root-cause rewrite, which the rule allows. But that opened a round 3 and then two more small commits.
  - Each small commit fixed a real text-loss case. But 3b0ca2a also brought 2 regressions on the temporary row (click, marks), which 3ef3b02 fixed along with the older title follow-up.
- **Two people's messages crossed:**
  - Dev 2 reported 3b0ca2a after the Engineering Lead had already asked for the next fix.
  - Dev 2 pushed a test-only commit (691e923) after the merge, so it missed main. It went in as its own small PR (#55).

## What went well
- Probing real Codex before writing the design found the cwd filter and the fact that one process can serve many chats. Background answering would have been a guess without it.
- The seeded tests found real bugs on their own: the isolation test on the screen, and the turn-move test in Rust with mutation checks. Every fix came with a test that fails on the old code.
- Security checked rules against upstream code. That caught a wrong rule from the Engineering Lead before it shipped.
- The Engineering Lead posted reviewers' results in the PR. No author posted a reviewer's result.

## What to improve
- **Split L stories from the start:** Rust hub in one PR, screen in the next (FLOW 6E). Most of the S8 rounds were Rust races that the screen reviewers had to wait through.
- **Write the turn state machine into the logic notes before code** for any feature with Stop, timeout or release racing a send. Round 2's root-cause fix should have been the design.
- **One fix commit per round, never a "small" commit on its own:** each small commit after round 3 broke something next to it. When a small commit is needed, the author runs the full seeded tests and checks the temporary or edge rows next to the change before sending (FLOW 6C).
- **Freeze the branch once the merge decision is out:** the author pushes nothing more until the Engineering Lead says the PR is merged or reopened. Anything later goes in a new PR.

## Follow-ups
- UX/UI: styling of the list and drawer, merged as PR #56 after 5 rounds. Rounds 3–5 were the owner's own picks on screenshots: a round + at the top right, ◫ at the left, more space under the top row. Lesson: for a visible control, show the owner 2–3 options before coding, not one at a time.
- Dev 2: search across chats (owner wants it next).
- Dev 2: test-only PR with the 2 tests from 691e923 (merged as #55).
- Dev 2: move focus to the list button when the list is hidden (after #56).
- The 6 follow-up findings in `stories/S8-saved-chats.md`, under Reviews.
