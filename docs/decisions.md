# Decisions

| Date | Who | Decision | Why | Ref |
|---|---|---|---|---|
| 2026-12-02 | Owner | Build our own agent bot like OpenBot and keep adding good ideas from others; not a full clone | Owner's goal | BRIEF |
| 2026-12-02 | Owner (via Lucifer) | Private GitHub repo `hotaq/agent-workspace`; license chosen later | Easy to make public later | PR #1 |
| 2026-12-02 | Owner | Desktop app on Tauri 2: logic in Rust, screens in React + TypeScript | Owner wants an app and Rust; the team already builds Tauri 2 apps | plan.md |
| 2026-12-02 | Owner | Codex first, through `codex app-server` (JSON-RPC over stdin/stdout); other models later behind the same Rust interface | Easy to try; Codex is already installed | plan.md |
| 2026-12-02 | Owner | Work one small step at a time; each step is one pull request that the owner reviews before the next starts | Easier to keep under control | plan.md |
| 2026-12-02 | Engineering Lead, **default until the owner confirms** | All data stays on this computer | Private by default | plan.md |
| 2026-12-02 | Engineering Lead | Earlier defaults (TypeScript CLI, Claude Agent SDK only) are **replaced** by the rows above | Owner chose a different stack | — |
| 2026-12-02 | Owner | Use our own story workflow (`workflow.md`, `progress.md`, `stories/`); start S1 | Track progress and work in order | PR #3 |
| 2026-12-02 | Owner | Build the chat logic first (S3), the chat screen after (S4) | Get the logic solid before UI work | PR #8 |
| 2026-12-02 | Owner | S4 chat screen uses direction "1 เธรด" (round 2); not round 1 A/B/C, not Transcript | Round 1 themes were turned down ("ไม่ชอบสักอัน… เอามาปรับ"); 1 เธรด is built from patterns of shipped chat apps (`design/S4-chat/research.md`) | PR #11 |
| 2026-12-02 | Owner | S4 uses the Hermes-style theme (`design/S4-chat/theme-hermes.md`) on the thread layout | Owner asked for it after seeing the mockup | PR #12 |
| 2026-12-02 | Engineering Lead | Add a turn number to the `chat_send` result and every chat event; the screen drops events from ended turns | Late pieces from a stopped turn mixed into the next one (Tester) | PR #13 |
| 2026-12-02 | Owner | Remove the blue frame around the window (`--frame-width: 0`); blue stays on your message, Stop and Send | "ไม่เอาอันที่เป็นเส้นฟ้า ๆ ได้ไหม" after trying the app | fix/s4-no-frame |
| 2026-12-02 | Owner | Polish the chat screen before new features: all 12 audit items | "improve ux and ui ก่อน"; audit found 2 layout bugs and raw Markdown | PR #21, S5 |
| 2026-12-02 | Owner | Markdown and code in answers (S6) before queue / steer (now S7) | Codex answers are mostly Markdown; raw `**` and fences hurt reading most | S6 |
| 2026-12-02 | Owner | Make the user message block softer than the solid Hermes blue; UX/UI draws options, owner picks | The solid block pulls the eye away from the answer | S5 item 12 |
| 2026-12-02 | Owner | User message block: option B, pale blue `--you-soft` #24246a (contrast 12.22); not A (side stripe looked like the removed frame) | Softer than solid blue, still Hermes blue | PR #23, S5 item 12 |
| 2026-12-02 | Owner | S6 supports GFM tables (scroll sideways when wide) | Codex often answers with comparison tables | PR #24, S6 |
| 2026-12-02 | Engineering Lead | Agents never switch branches in the main clone; each uses its own `git worktree` | UX/UI switched branches under Dev 2's uncommitted S5 work (no loss) | team FLOW |
| 2026-12-02 | Owner | The window opens centered at 1200×800 (was 800×600); min 420×480 kept; size not remembered yet (would need a plugin) | "เปิดมาน่าจะเล็กเกิน", asked for about 1180×800 | PR #26, S5 item 13 |
| 2026-12-02 | Engineering Lead | UX/UI's 3 optional S5 notes go to a small follow-up, not blocking the merge | Cosmetic; both reviewers passed | PR #26 |
| 2026-12-02 | Owner | No harness of our own: Codex app-server is the agent loop and tools; we build the layer on top (saved chats, work folder + approvals, memory, scheduler, agents, channels). Codex sits behind an `Engine` interface in Rust for other models later | Codex already has loop, tools, approvals and resume; writing our own needs a paid API key and weeks of work for less | plan.md |
| 2026-12-02 | Owner | Order after S7: saved chats → work folder + approvals → memory → scheduler, agents, channel, other models | Agreed roadmap | plan.md |
| 2026-12-02 | Owner | Start S6 (Markdown) after seeing S5 | "s6 ต่อเลย" | S6 |
| 2026-12-02 | Owner | S6 may add `tauri-plugin-opener` (Rust crate + JS package + `opener:allow-open-url` limited to http, https, mailto) so answer links open in the browser; Security must pass it before merge | Clickable links; the alternative was text-only links with a copy button | S6 |
| 2026-12-02 | Engineering Lead | S6 uses `marked` (Lexer only, tokens rendered as React, no HTML strings): +16.1 kB gzip, 0 dependencies; not react-markdown + remark-gfm (+48.8 kB, 85 deps) or markdown-it (+39.9 kB) | Under the 25 kB cap; pending Security review of the choice | S6 |
| 2026-12-02 | Owner | UX/UI may write visual-only code (CSS, tokens, copy, logic-free markup) in its own PRs, reviewed by Tester + Dev 2 + owner screenshots; logic, tests of logic, Rust and permissions stay with Dev 2 | UX/UI already wrote real CSS in S5 that Dev 2 rewrote; fewer handoffs, Dev 2 freed for bigger work | workflow.md |
| 2026-12-02 | Owner | Gray theme for the whole app and a capsule text box (spinner + round white Stop while working); replaces the Hermes navy/blue colours; fonts, sizes, layout stay | Owner disliked the text box after S5, sent a reference and picked the gray mock ("ผมชอบขวานะ") | PR #31, `design/theme-gray/spec.md` |
| 2026-12-02 | Engineering Lead | UX/UI codes the gray theme itself (first visual-only PR); it merges before S6, S6 uses tokens only and rebases | Smaller PR first; S6 turns gray with no extra work | `feat/theme-gray` |
| 2026-12-03 | Owner | S7 option B: while Codex answers, Enter steers (`turn/steer`), Tab queues (only when the box has text; Shift+Tab and an empty box move focus) | Owner's pick over A (Enter = queue) | PR #37 |
| 2026-12-03 | Owner | One queued message (new text appends); on stop, timeout or error the queued text goes back into the text box, never sent on its own | Simple and nothing is lost | PR #37, #38 |
| 2026-12-03 | Owner | Queued strip is one line (34 px) on top of the capsule, "รอส่ง · text…", click text to edit; steer button is a bare ↳ icon (no circle), ✕ removes; the 40 px white button in the capsule stays round | "กล่องใหญ่ไป", "เปลี่ยนเป็นไอคอน", "ไม่ต้องมีวงกลม" | PR #37 |
| 2026-12-03 | Engineering Lead | No Optimize task for Rust CI time: it was 322 s only on the first run with the new opener crate (cache miss) and is back to 118–121 s (104–114 s before) | Slow only on a cache miss | — |
| 2026-12-03 | Owner | Stuck question bar uses `--you-bg` / `--you-ink` (same as your message block) and no bottom rule; it hides over steer blocks (#44) so the two never blend | Owner approved the screenshots | PR #42, #44 |
| 2026-12-03 | Owner | Queue strip ↳ / ✕ click areas are 40×40 (option B): ↳ moves 9 px left, ✕ 1 px; strip stays one line, 34 px, no background, no circle | Old click area was 26×26; option A (32×40, same look) not chosen | PR #42 |
| 2026-12-03 | Owner | Layout tests run in a real browser: `@playwright/test` 1.65.2 (pinned devDependency) with WebKit in a new CI job `e2e (WebKit layout)` | Tests that read CSS missed cases 3 rounds running; option "pin exact values" and "close #43" not chosen | PR #43 |
| 2026-12-03 | Engineering Lead | No browser cache in the e2e job | Security's low note; with cache it was slower (2:07 vs 1:09) | PR #43 |
| 2026-12-03 | Engineering Lead | #43 gets one last fix round after round 4; any later small gap is written down as a limit, not fixed in the same PR | Same rule as the S7 retro: stop point fixes | PR #43 |
| 2026-12-03 | Owner | Delete the 34 remote branches already merged into main | Clutter; all work is in main and the PRs stay | — |
| 2026-12-03 | Owner | Follow-up test PR after #43: real corner-radius check and a configurable e2e port | 18 px radius passed the click-point checks; two people on one port clashed | PR #47 |
| 2026-12-03 | Engineering Lead | e2e run id is always made by the runner and must match `^\d{4,5}-\d+-\d+$`; never taken from the shell | Playwright empties outputDir; a shell value like `../../web` could delete files outside `test-results` | PR #47 |
| 2026-12-03 | Engineering Lead | No branch protection is set; "required checks" are the Engineering Lead's merge rule: every check must pass, e2e included | `gh api …/protection` returns "Branch not protected" | — |
| 2026-12-03 | Owner | S8 layout A: a 272 px chat list on the left, hidden with ⌘\, a drawer at ≤ 560 px | One click to switch; option B (list page) not chosen | `design/S8-saved-chats/` |
| 2026-12-03 | Owner | S8: a chat that is answering keeps answering in the background when you switch | Owner's pick over "switch after the answer ends" (recommended) and "switching stops the answer" | S8 |
| 2026-12-03 | Owner | S8 has no delete or rename; the name is the first question | Smaller S8; deleting real files needs its own confirm/undo design | S8 |
| 2026-12-03 | Engineering Lead | S8 uses Codex's own storage (`ephemeral: false`), no store of our own; one fixed 0700 app folder as `cwd` filters the list and is checked before every resume | Probe: resume restores history and memory; source cannot tell app chats from CLI chats, cwd can | PR #48, S8 |
