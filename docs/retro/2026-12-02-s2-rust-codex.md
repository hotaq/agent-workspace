# Retro: S2 Rust talks to Codex (2026-12-02)

## What happened
- Approved, built, reviewed twice and merged the same afternoon (PR #6).
- Real run: "what time is it?" answered correctly in 12.8 s; app-server 40 MB; app size unchanged; Rust tests 13 → 22.
- Security round 1 found 4 issues (hooks still on, cwd/config check, raw error text, blocking stdin writes). All fixed with tests; round 2 passed.

## What went well
- Dev 2 tried real Codex early and found risky defaults (code mode, shell snapshot, the user's own MCP servers still visible) before review.
- The S1 retro rule worked: reviewers did not push docs commits, so CI did not rerun for review notes.
- A low, non-blocking note was moved to the next story instead of restarting both reviews.

## What to improve
- Security reviews read-only and cannot comment on the PR; the Engineering Lead posted the result. Keep this as the normal path, and say it in `workflow.md`.
- Rust CI time swings with `apt` (122 s of 181 s). Cache or slim the system packages in S3.
- One real Codex run each by Dev only; reviewers reuse it to save the owner's quota. Fine for now; note it in each story.
