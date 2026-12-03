# Retro: S7 queue or steer while Codex answers (2026-12-03)

## What happened
- UX/UI and Dev 2 answered the design questions separately; Engineering Lead merged them into one choice for the owner. The owner picked option B (Enter steers, Tab queues), one queue, give-back on stop, then shrank the queued strip to one line and made the steer button a bare ↳ icon (PR #37). Dev 2 checked `turn/steer` against real Codex 0.169.0 before any code (PR #38).
- Code in PR #40: `chat_steer` bound to a turn and checked in Rust, reply routing in the reader thread, `Answer.parts`, queue strip and steer blocks. Six review rounds.
- Numbers: JS +7.3 kB (+2.3 kB gzip), app +16.6 kB, Rust tests 44 → 64, web tests 110 → 168 (one seeded test runs 250 event orders in CI; 20,000 on the Mac).

## What went well
- Probing the real protocol first found the shapes and the "no active turn" error before design was fixed, and the real run found a Codex quirk (no `item/completed` for a cut message) that tests with a fake server would have missed.
- Reviewers sent results to the Engineering Lead, who posted them; no author wrote a reviewer's result this time.
- Switching from case-by-case fixes to one `putBack(turn, seq)` path plus a seeded order test closed the bug class: the seeded test found 3 more real bugs on its own.

## What to improve
- Rounds 2–5 each found one more ordering case. Any feature with async results racing each other should get a seeded or exhaustive order test in round 1, with a generator that covers repeated actions per turn, not only one.
- The spec's ordering rule was written for the simple case; the edge rules (steer vs queue vs draft, several steers per turn) were only settled during review. Write the full ordering table into the spec up front.
- Six rounds on one PR is long. If a PR reaches round 3 on the same class of bug, the Engineering Lead stops point fixes and asks for a root-cause change at once.
