# S5: Polish the chat screen

Status: ready · Owner: Dev 2 (code), UX/UI (item 12 design) · PR: #21 (audit) · Plan step: after 4

## Goal
The chat screen from S4 feels finished: no layout bugs, a lighter text box, a clear status, and small conveniences (sticky question, copy). Same "1 thread" layout and Hermes theme.

## Acceptance criteria
Items are from `design/S5-polish/audit.md`; screenshots there show each proposal. `proposal.css` and `proposal.js` are design sketches, not code to copy as is.
- [ ] 1. Turn error title wraps normally in WebKit (no "2 / นาที" break): screenshot at 800 and 420 px
- [ ] 2. The "↓ ไปคำตอบล่าสุด" button floats over the footer; the text being read does not move when it shows or hides (test or measured 0 px shift)
- [ ] 4. One-row text box (text + button); hint under the box; "ถึง Codex" kept as an accessible label only
- [ ] 5. Empty and starting views sit just above the text box; heading uses the narrow-window size token
- [ ] 6. New empty-view copy from the audit
- [ ] 7. A disabled text box looks disabled (dashed edge, see-through)
- [ ] 8. Header: smaller app name, stronger status with an 8 px square (working = ink, error = err, other = ink-2)
- [ ] 9. Starting shows a seconds counter like waiting does
- [ ] 10. The question of the turn being read sticks under the header as one short line; works in a short window
- [ ] 11. A small "คัดลอก" button under each finished answer; not shown while streaming
- [ ] 12. Softer user message block. UX/UI draws 2 options with existing tokens, the owner picks one, then Dev 2 applies it as tokens
- [ ] Web tests cover 2, 4, 9, 10, 11; contrast for any new colour pair ≥ 4.5 (text) / 3 (edges)
- [ ] PR lists: JS bundle size change, app size change, CI times; before/after screenshots of every changed state at 800 and 420 px

## Out of scope
- Markdown and code in answers (S6, next)
- Queue or steer while Codex answers (S7)
- Saving chats, settings, other models

## Reviews needed
Tester, UX/UI (new UI). Security only if a change goes beyond CSS and React markup (for example the clipboard API needs a new Tauri permission).

## Tasks
- [ ] Filled in by Dev 2 when work starts

## Numbers
| Measure | Value | Source |
|---|---|---|

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-02: owner asked "improve ux and ui ก่อน"; UX/UI audit in PR #21 (12 items).
- 2026-12-02: owner chose all items; item 3 (Markdown) moved to its own story S6, to be done before S7; item 12: make the user block softer. Created as ready.
