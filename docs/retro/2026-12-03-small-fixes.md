# Retro: small fixes after S5–S7 (2026-12-03)

## What happened
- Owner chose "small fixes first" before the next story.
- Rust CI time: checked from CI. It was slow only on the cache miss after the opener crate, so no Optimize task.
- UX/UI's three S5 notes: two were already done in the gray theme. The third, the stuck question bar in `--you-bg`/`--you-ink`, went into PR #42.
- Dev 2's test PR #43 found that the queue strip's ↳ / ✕ had 26×26 click areas. UX/UI drew options and the owner picked B (40×40). It also went into #42.
- Tester found that the stuck question bar sat on top of steer blocks. This was already true on main; the new colour made it visible. Dev 2 fixed it in #44 (test first), merged before #42.
- Tester also found 2 S5 tests that failed when run alone (cleanup of a screen they never mounted). Dev 2 fixed this in #45.
- #43 took 5 rounds:
  - Rounds 1–3 read the CSS files (property names, then an allowlist). Each round Tester found a case that slipped through: hover size, logical properties, margins, flex direction, then wrong values with allowed names.
  - After round 3 the owner chose real-browser tests. Playwright + WebKit now runs in CI as a new job.
  - Round 4 found a rounded square passing as a circle; round 5 checks 16 points around the edge and passed.
- Numbers:
  - Web tests went 168 → 169. The CSS-reading tests were replaced by 8 WebKit e2e tests.
  - The e2e job takes about 1 min and runs in parallel with Rust, so total CI wall time did not grow.
  - #42 changed CSS by +0.02 kB; JS did not change.

## What went well
- A test-only PR found a real design gap (26 px click areas) and a real bug (bar over steer blocks).
- Reviewers' results reached the PR through the Engineering Lead. Two authors waited for that instead of posting reviewers' results themselves.
- Separate small PRs merged in a clear order (#44 → #45 → #42 → #43) with no rebase trouble.

## What to improve
- Tests about layout (size, shape, overlap) should run in a real engine from round 1. Reading CSS text is a losing race against all the ways to write the same thing.
- When a mutation slipped through in round 1, round 2 still missed the same two cases. Before asking for review, the author should re-run every case the reviewer listed.
- Follow-ups:
  - Make `e2e (WebKit layout)` a required check if the owner agrees.
  - Optionally add a `getComputedStyle` check for the radius of each corner, which would catch a single rounded corner (not done; noted in PR #43).
