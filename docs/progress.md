# Progress

Status words and rules: `workflow.md`. Update this table whenever a story changes status.

| Story | Title | Status | Owner | PR | Updated |
|---|---|---|---|---|---|
| [P5](stories/P5-claude-start.md) | Claude binary verification cache | done | Optimize | #130 | 2026-12-07 |
| [P4](stories/P4-codex-start.md) | Codex text-chat startup | done | Optimize | #129 | 2026-12-07 |
| [P2](stories/P2-webcontent.md) | Streaming WebContent footprint | done | Optimize | #17 | 2026-12-02 |
| S0 | Planning docs and workflow | done | Engineering Lead | #1, #2, #3 | 2026-12-02 |
| [S1](stories/S1-empty-app.md) | An empty Tauri 2 app that builds, with CI | done | Dev 2 | #4, #5 | 2026-12-02 |
| [P3](stories/P3-ci-apt.md) | Ubuntu package installation in CI | done | Optimize | #18 | 2026-12-02 |
| [S2](stories/S2-rust-codex.md) | Rust talks to Codex (`codex app-server`) | done | Dev 2 | #6, #7 | 2026-12-02 |
| [S3](stories/S3-chat-logic.md) | Chat logic in Rust: turns, streaming, stop, Tauri commands | done | Dev 2 | #9, #10 | 2026-12-02 |
| [S4](stories/S4-chat-screen.md) | A chat screen with streamed answers | done | UX/UI, then Dev 2 | #11, #12 (design), #13 (code), #14 | 2026-12-02 |
| [P1](stories/P1-first-piece.md) | Time to the first piece | done | Optimize | #16 | 2026-12-02 |
| [S5](stories/S5-polish.md) | Polish the chat screen (audit items 1, 2, 4–13) | done | Dev 2, UX/UI (item 12) | #21 (audit), #23 (item 12), #26 (code) | 2026-12-02 |
| [S6](stories/S6-markdown.md) | Markdown and code in answers | done | UX/UI, then Dev 2 | #24 (spec), #34 (code) | 2026-12-02 |
| [S7](stories/S7-queue-steer.md) | Queue or steer while Codex answers | done | UX/UI (design), Dev 2 (logic + markup) | #37 (spec), #38 (notes), #40 (code) | 2026-12-03 |
| Small fixes | Follow-ups after S5–S7 (no story) | done | UX/UI, Dev 2 | #42, #43, #44, #45, #47 | 2026-12-03 |
| [S8](stories/S8-saved-chats.md) | Saved chats you can open again | done | Dev 2, then UX/UI | #48, #50 (probes), #49, #51, #52 (story), #53 (code) | 2026-12-04 |
| [S9](stories/S9-search.md) | Search chats, bottom bar, English UI, design system B, title bar | done | Dev 2, UX/UI, Dev | #58, #59, #61, #63, #60, #69 | 2026-12-05 |
| [S10](stories/S10-work-folder.md) | Codex works in a folder you pick | done | Engineering Lead, Dev 2, Dev, UX/UI | #65, #66, #68 (plan and probes), #67 (folder checks), #72, #75 (engine), #76 (screens), #80 (history and MCP) | 2026-12-05 |
| [S11](stories/S11-memory.md) | Memory and standing instructions | done | Engineering Lead, Dev 2, Dev, UX/UI | #86 (research and decisions), #87 (screen spec), #91, #92, #93, #94 (code), #95 (retro) | 2026-12-05 |
| [S12](stories/S12-manage-chats.md) | Manage saved chats | done | Engineering Lead, Dev, UX/UI | #82, #83, #84, #85, #88 | 2026-12-05 |
| [S13](design/context-ring/spec.md) | Context ring in the text box, in place of the spinner | done | Engineering Lead, UX/UI, Dev 2 | #96, #98 (spec), #97 (code) | 2026-12-06 |
| S14 | Model and reasoning-effort picker | done | Dev 2, Dev, UX/UI | #101, #103 (spec), #105, #107, #108 (code), #109 (retro) | 2026-12-06 |
| [S15](stories/S15-providers.md) | More than one provider (Claude text chat, saved history, rename/archive/unarchive shipped; saved transcripts draft #125) | in-progress | Engineering Lead, Dev, Dev 2, UX/UI | #104, #122 (plan and spec), #111–#114, #116–#120, #123, #126, #127, #132, #133, #134 | 2026-12-09 |

## Backlog (เจ้าของสั่งทำทีหลัง 2026-12-06)
1. A skill-suggestion card, like the memory card of S11: after a long piece of work Codex proposes a skill, and the owner confirms it.
2. Do something when Codex compacts its context (it compacts at about 90 %, not yet confirmed): for example a line in the chat that says so, and the context ring drops.

## Waiting on the owner
- Nothing.

## Log
- 2026-12-02: Repo opened. First TypeScript CLI plan stopped by the owner; stack changed to Tauri 2 + Rust + Codex. Workflow and progress tracking added.
- 2026-12-02: Owner approved the workflow and S1 (S1 → ready).
- 2026-12-02: Dev 2 started S1 (S1 → in-progress).
- 2026-12-02: S1 PR #4 opened, CI passed (S1 → review).
- 2026-12-02: Tester and Security passed; PR #4 merged (S1 → done). S2 written as draft. Retro: `retro/2026-12-02-s1-empty-app.md`.
- 2026-12-02: Owner approved S2 (S2 → ready); Dev 2 started S2 (S2 → in-progress).
- 2026-12-02: S2 PR #6 opened (S2 → review).
- 2026-12-02: Security (round 2) and Tester passed at 436a41d; PR #6 merged (S2 → done). S3 written as draft. Retro: `retro/2026-12-02-s2-rust-codex.md`.
- 2026-12-02: Owner: logic first, screens after. S3 is now chat logic (ready); the chat screen moved to S4 (draft).
- 2026-12-02: Dev 2 started S3 (S3 → in-progress).
- 2026-12-02: S3 PR #9 opened (S3 → review).
- 2026-12-02: Security (round 4) and Tester passed at a7e4d07; PR #9 merged (S3 → done). Open: CI apt time (the .deb cache was dropped for safety) → Optimize later. Retro: `retro/2026-12-02-s3-chat-logic.md`.
- 2026-12-02: owner approved design start for S4 (S4 → in-progress); UX/UI drew 3 directions on `design/s4-chat`.
- 2026-12-02: owner chose S4 direction "1 เธรด"; UX/UI wrote the spec (`design/S4-chat/spec.md`); design PR #11 ready.
- 2026-12-02: Dev 2 started the S4 code (screen state machine first, in the story).
- 2026-12-02: S4 code in the Hermes theme, real run on the Mac done → review (Tester, UX/UI, Security).
- 2026-12-02: Tester, UX/UI and Security passed at 0f90e82; PR #13 merged (S4 → done). Retro: `retro/2026-12-02-s4-chat-screen.md`.
- 2026-12-02: Optimize P1 (#16, report only: Rust→DOM 4 ms), P2 (#17, report only: memory follows piece count), P3 (#18, CI apt from the Ubuntu archive, 26 s) passed review and merged (P1–P3 → done). Mirror fallback checked from config only, not by a simulated outage.
- 2026-12-02: Owner asked to remove the blue window frame; Tester passed; PR #20 merged.
- 2026-12-02: Owner: "improve ux and ui ก่อน". UX/UI audit (12 items) merged as PR #21. Owner chose all items: S5 polish (ready), S6 Markdown (draft, before S7), queue / steer renamed S7.
- 2026-12-02: Owner chose option B for the user block (PR #23) and tables in S6; S6 spec merged (PR #24).
- 2026-12-02: S5 code done on `feat/s5-polish` (items 1, 2, 4–12, owner's pick B for item 12) → review (Tester, UX/UI).
- 2026-12-02: Tester and UX/UI passed at 417c19a; PR #26 merged (S5 → done). Retro: `retro/2026-12-02-s5-polish.md`.
- 2026-12-02: Owner: no harness of our own (Codex is the harness), roadmap after S7 agreed; S6 → ready.
- 2026-12-02: Owner approved `tauri-plugin-opener` for S6 links (http, https, mailto only; Security before merge). S6 code done on `feat/s6-markdown` (marked 18.4.0 Lexer → React, +18.41 kB gzip JS) → review (Tester, Security, UX/UI).
- 2026-12-02: Gray theme + capsule text box coded by UX/UI (PR #33, Tester + Dev 2 passed) merged.
- 2026-12-02: S6 PR #34 merged after Tester, Security and UX/UI passed at 51831d9 (S6 → done). Retro: `retro/2026-12-02-s6-markdown-gray.md`.
- 2026-12-03: Owner saw S6, said "ต่อ". S7 written as draft; Codex 0.169.0 has `turn/steer`.
- 2026-12-03: Owner approved the S7 design (PR #37, option B); logic notes merged (PR #38). S7 → ready.
- 2026-12-03: S7 code (Rust `chat_steer` + `parts`, screen queue/steer, option B) → review (Tester, Security, UX/UI).
- 2026-12-03: S7 PR #40 merged after 6 review rounds (Tester + Security pass at 1e3fe63). Retro: `retro/2026-12-03-s7-queue-steer.md`.
- 2026-12-03: Owner: "เก็บงานเล็กก่อน". Small fixes merged: #44 (stuck question bar hides over steer blocks), #45 (test isolation), #42 (bar in `--you-bg`/`--you-ink`, queue buttons 40×40), #43 (round-button and queue-button layout tests in real WebKit via Playwright). Rust CI time checked: back to ~2 min, no Optimize task. Retro: `retro/2026-12-03-small-fixes.md`.
- 2026-12-03: #47 merged (corner-radius check, `E2E_PORT`, own build and results folder per run; the run id is made by the runner and checked, so a shell value cannot point the cleanup outside `test-results`). 34 merged remote branches deleted (owner approved). No branch protection on the repo: the Engineering Lead merges only when every check passes, e2e included.
- 2026-12-03: S8 written: owner chose layout A, background answering, delete/rename later (S8 → ready). Probe PR #48 merged.
- 2026-12-03: Owner chose the review rules A–D (severity labels, one round with everyone at once and a cap of 2, author self-check, no Tester for docs). Written in the team FLOW, section 6.
- 2026-12-03: S8 code PR #53 opened (S8 → review).
- 2026-12-04: Security and Tester passed at 3ef3b02; owner approved the real-run screenshots. PR #53 merged (S8 → done). Styling of the list and drawer goes to UX/UI in the next PR. Retro: `retro/2026-12-04-s8-saved-chats.md`.
- 2026-12-05: S9 done: search (#61), system B (#63), title bar (#60), sticky-top test (#69). S10 story + Security rules (#65, #66), folder checks (#67) merged; S10 probes in #68. Retro: `retro/2026-12-05-s9-search.md`.
- 2026-12-05: S10 done after #80 merged. Open follow-ups are in the [story](stories/S10-work-folder.md#open-follow-ups). [Retro](retro/2026-12-05-s10-work-folder.md).
- 2026-12-05: S11 draft: memory probe (`probes/s11-memory-probe.py`), options, recommendation and owner questions.
- 2026-12-05: S11 decided by the owner (B, both scopes, suggestion card, direction 1); story ready with a 3-PR build plan.
- 2026-12-05: S12 done. Rename, Archive, Unarchive and Delete shipped with the MCP restart refresh and the mouse focus-ring fix. [Retro](retro/2026-12-05-s12-manage-chats.md).
- 2026-12-05: S11 done. Saved notes for all chats and per folder (#91), the Memory page (#92), suggestions in Rust (#93) and the suggestion card (#94). [Retro](retro/2026-12-05-s11-memory.md).
- 2026-12-06: S13 context ring: the owner asked to take out the spinner beside Stop and show how much context is used; then picked 28 px buttons. Spec merged (#96, #98); code in #97 (review).
- 2026-12-07: Claude text chat merged (#127) after the owner signed in and got an answer in the app. Faster start merged: #129 (Codex sign-in checked in the background), #130 (Claude binary verified once per app run), #128 (type and send while Codex starts). #125 (saved transcripts) parked as a draft. [Retro](retro/2026-12-07-s15-claude-and-start-speed.md).
- 2026-12-09: An empty Claude chat takes another Claude model in the same pane (the menu marks the model in use); a chat with a message keeps its model.
- 2026-12-09: Saved Claude chats (#132, #133) and cache/resend fixes (#134) merged; Claude Rename, Archive, Unarchive, and Archived listing added via `ChatIndex` without touching session JSONL files.
