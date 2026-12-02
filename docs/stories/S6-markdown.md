# S6: Markdown and code in answers

Status: ready · Owner: UX/UI (styles), Dev 2 (code) · PR: — · Plan step: after S5

## Goal
Codex answers show headings, lists, bold, inline code and code blocks properly instead of raw `**`, `#` and ```` ``` ````.

## Acceptance criteria
- [ ] UX/UI writes a short style spec in `design/S6-markdown/` (code block, inline code, lists, headings, links, tables or "not supported") with the Hermes tokens; the owner sees it first
- [ ] Safe rendering: no raw HTML from the answer ever reaches the DOM; links do not open inside the app window; Security reviews the library choice and the code
- [ ] Streaming still works: partial Markdown (an unclosed code fence) does not flash or break the layout
- [ ] Code blocks scroll sideways instead of widening the window; a copy button per block
- [ ] Web tests: each supported element, an unclosed fence mid-stream, an HTML/script injection attempt shown as text
- [ ] PR lists: JS bundle size change (new library), first piece on screen time compared with S4, CI times; screenshots at 800 and 420 px

## Out of scope
- Syntax colouring (later, if the bundle cost is small)
- Images, math, Mermaid

## Reviews needed
Tester, Security, UX/UI.

## Log
- 2026-12-02: created (draft) from audit item 3; the owner chose to do it before S7 (queue / steer). Moves to ready when S5 is done.
- 2026-12-02: UX/UI style spec merged (PR #24, `design/S6-markdown/spec.md`); owner chose to support tables. Still draft until S5 is done.
- 2026-12-02: owner saw S5 and said "s6 ต่อเลย" (S6 → ready).
