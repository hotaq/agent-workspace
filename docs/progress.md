# Progress

Status words and rules: `workflow.md`. Update this table whenever a story changes status.

| Story | Title | Status | Owner | PR | Updated |
|---|---|---|---|---|---|
| S0 | Planning docs and workflow | done | Engineering Lead | #1, #2, #3 | 2026-12-02 |
| [S1](stories/S1-empty-app.md) | An empty Tauri 2 app that builds, with CI | done | Dev 2 | #4, #5 | 2026-12-02 |
| [S2](stories/S2-rust-codex.md) | Rust talks to Codex (`codex app-server`) | draft | Dev 2 | — | 2026-12-02 |
| S3 | A chat screen with streamed answers | not written | — | — | — |

## Waiting on the owner
- Look at S1 (screenshot) and approve S2 (say "เริ่มขั้น 2").
- Run `codex login` once on this Mac before S2.

## Log
- 2026-12-02: Repo opened. First TypeScript CLI plan stopped by the owner; stack changed to Tauri 2 + Rust + Codex. Workflow and progress tracking added.
- 2026-12-02: Owner approved the workflow and S1 (S1 → ready).
- 2026-12-02: Dev 2 started S1 (S1 → in-progress).
- 2026-12-02: S1 PR #4 opened, CI passed (S1 → review).
- 2026-12-02: Tester and Security passed; PR #4 merged (S1 → done). S2 written as draft. Retro: `retro/2026-12-02-s1-empty-app.md`.
