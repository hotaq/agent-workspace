# Retro: S3 chat logic in Rust (2026-12-02)

## What happened
- Owner moved the chat screen to S4 so the logic came first. S3 merged as PR #9 after four Security rounds and three Tester rounds.
- Real run: first streamed piece 7.71 s (new thread) / 2.44 s (second turn), the second turn remembered the first, stop ended a turn in 0.002 s, app-server 41 MB, app +2.10%.
- Rust tests 13 → 42. CI Rust job 7m33s → 1m55s with the Rust build cache.

## What went well
- Every review round found a real start/stop/close race, and each round was narrower than the last.
- The real Codex run happened once; reviewers reused it, so the owner's quota was not spent again.
- The lead stopped open-ended CI re-runs once the numbers were good enough.

## What to improve
- Process start, stop and close have many overlapping timings. Next time, write the state machine (states, who holds the lock, what each call does in each state) in the story before coding; most review rounds were about these edges.
- A new safety fallback (the 1 s stop timer) brought its own race. New fallbacks get their own edge-case test in the same commit.
- The `.deb` cache cost two Security rounds and was then dropped. For CI speed-ups that touch what gets installed with sudo, ask Security before building them.
- apt time on CI still swings (37 s to 388 s) with the mirror. Left open for Optimize; not urgent.
