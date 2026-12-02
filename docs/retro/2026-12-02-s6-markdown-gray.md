# Retro: S6 Markdown + gray theme (2026-12-02)

## What happened
- Owner chose a gray theme with a capsule text box (PR #31) and let UX/UI write visual-only code. UX/UI coded it (PR #33, Tester + Dev 2 passed) in its own worktree while Dev 2 built S6 in another; the theme merged first and S6 rebased with one import-line conflict.
- S6 (PR #34): `marked` 18.4.0 Lexer rendered as React (no HTML strings), code blocks with Copy, GFM tables, links through `tauri-plugin-opener` limited to http/https/mailto (owner approved). Four review rounds.
- Numbers: JS +18.54 kB gzip, app +2.9%, first piece on screen 2.8–3.0 s in one run (S4: 11.61 s, mostly Codex time), web tests 110, Rust 44.

## What went well
- Library compared by measured size before any code; the 25 kB cap ruled out two options without a debate.
- Separate worktrees: two people changed the same app at the same time with only a one-line conflict.
- Security found a real availability bug (a big table could push the WebView past 4 GB) that tests had not covered.

## What to improve
- Reviewer results reached the PR through the author (UX/UI wrote Dev 2's result, Dev 2 wrote Security's). Read-only reviewers send results to the Engineering Lead, who posts them; authors do not.
- Nobody clicked a link in the real window. Add one real-click check to the Tester list for any change that touches native permissions.
- Rust CI doubled (2m24s → 4m46s) on the first run with a new crate; check the next run, and ask Optimize if it stays slow.
- Non-blocking leftovers: no test for the 40 px round buttons (smaller than the old 44 px control).
