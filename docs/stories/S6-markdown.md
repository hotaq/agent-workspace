# S6: Markdown and code in answers

Status: done · Owner: UX/UI (styles), Dev 2 (code) · PR: #24 (spec), #34 (code) · Plan step: after S5

## Goal
Codex answers show headings, lists, bold, inline code and code blocks properly instead of raw `**`, `#` and ```` ``` ````.

## Acceptance criteria
- [x] UX/UI writes a short style spec in `design/S6-markdown/` (code block, inline code, lists, headings, links, tables or "not supported") with the Hermes tokens; the owner sees it first
- [x] Safe rendering: no raw HTML from the answer ever reaches the DOM; links do not open inside the app window; Security reviews the library choice and the code
- [x] Streaming still works: partial Markdown (an unclosed code fence) does not flash or break the layout
- [x] Code blocks scroll sideways instead of widening the window; a copy button per block
- [x] Web tests: each supported element, an unclosed fence mid-stream, an HTML/script injection attempt shown as text
- [x] PR lists: JS bundle size change (new library), first piece on screen time compared with S4, CI times; screenshots at 800 and 420 px

## Out of scope
- Syntax colouring (later, if the bundle cost is small)
- Images, math, Mermaid

## Reviews needed
Tester, Security, UX/UI.

## Tasks
- [x] Dev 2: library choice, measured in a Vite build next to React 19 (Security saw the comparison and passed it with conditions)
- [x] Dev 2: web tests first, then `markdown.tsx` (marked Lexer → React elements), `Copy.tsx`, styles from `design/S6-markdown/markdown.css` ported onto tokens; mutation check: 25 planted bugs, each caught by a test
- [x] Dev 2: links open in the system browser through `tauri-plugin-opener` (owner approved), refused schemes tested at the Tauri layer; the webview stays on the app page
- [x] Dev 2: one real run on the Mac: release build, two Codex turns, screenshots at 800 and 420 px (retaken in the gray theme after the rebase), first piece timed from window frames

## Library choice
Measured as `vite build` of React 19 + the library, gzip increase over React alone:

| Library | + gzip | Extra packages | Result |
|---|---|---|---|
| react-markdown + remark-gfm | +48.8 kB | 85 | rejected (over the 25 kB limit) |
| markdown-it | +39.9 kB | 6 | rejected (over the limit) |
| marked 18.4.0, Lexer only | +16.1 kB | 0 | chosen |

Pinned versions: `marked` `18.4.0` (npm, exact), `tauri-plugin-opener` `=2.7.3` (Rust crate, exact). No `@tauri-apps/plugin-opener` JS package: the page calls `invoke("plugin:opener|open_url", { url })` itself.

## How it stays safe
- marked only turns the answer into tokens (`new Lexer({ gfm: true, breaks: true }).lex`); `markdown.tsx` alone makes React elements from them. No HTML string anywhere in `web/src` (a test reads every source file). Raw HTML tokens and tokens the renderer does not know are shown as the text that was typed. Entities are decoded in text only, never in code.
- Links: only `http:`, `https:` and `mailto:` (`new URL(href)`); the app sends exactly `new URL(href).href`, the value it checked and shows in the title, to the opener. Anything else (`javascript:`, `file:`, `data:`, `tel:`, relative, no scheme) is plain text. Click and middle click open the browser; right click and other buttons do nothing; a failed open does nothing more (no in-app navigation).
- Tauri: the opener is built with `open_js_links_on_click(false)`; the capability allows only `opener:allow-open-url` for `http://*`, `https://*`, `mailto:*` (no preset set, no `app`, no `with`). A Rust test calls `plugin:opener|open_url` through the real capability and gets "Not allowed to open url" for `javascript:`, `file:`, `data:`, `tel:`, `ftp:`, `vscode:`, a bare host and a relative path; `open_path` and `reveal_item_in_dir` are refused. A navigation guard keeps the webview on `tauri://localhost` / `http(s)://tauri.localhost` on the default port only; no new-window handler, so WKWebView opens no window.
- Streaming: answers over 100,000 characters, or a lexer error, show as plain paragraphs. Tables over 30 columns, or over 2,000 cells across all tables of one answer (nested ones included), are refused before marked's table tokenizer pads the rows (they show as typed): a 70,000-character table took marked past 4 GB and out of memory in Node; with the cap it lexes in 15 ms, 6 MB. An unclosed fence is a code block from its first line (no flash of raw ```` ``` ````), with the stream mark at its end and no Copy until the fence closes.

## Numbers
Mac (Apple silicon), release build `tauri build --no-bundle`. Before = `main` 4905b06 (S5 + gray theme), after = this branch rebased on it.

| Measure | Before | After | Source |
|---|---|---|---|
| JS bundle | 234.56 kB (73.56 kB gzip) | 294.60 kB (92.10 kB gzip), +60.04 kB (+18.54 kB gzip; +0.12 kB gzip of it is the review fixes) | `vite build` |
| CSS | 8.56 kB (2.50 kB gzip) | 11.09 kB (3.06 kB gzip), +2.53 kB (+0.56 kB gzip) | `vite build` |
| App binary | 3,452,672 B (S5 build; the gray theme changed only CSS/JS) | 3,552,176 B, +99,504 B (+2.9%, the opener plugin and the new JS) | `ls -l target/release/agent-workspace` |
| First piece on screen | 11.61 s (S4, turn 2) | 2.80–2.98 s (turn 2; first frame with answer text 3,416 ms after the start of capture, Send between frames at 435 and 618 ms) | window frames at ~11.8 fps, one run |
| Release build time | 26.3 s (S5, incremental) | 37.1 s (first S6 build, new crate); 29.0 s after the rebase (incremental) | `time tauri build --no-bundle` |
| Web tests | 79 | 110, all pass | `npm test` |
| Rust tests | 42 | 44, all pass | `cargo test` |
| CI times | — | in the PR body | GitHub Actions |

The first-piece time is mostly Codex: one sample each, with different prompts, so it does not show a speed-up from S6; it shows that Markdown does not delay the first piece.

Screenshots (real app, real Codex, example prompt): `docs/screenshots/s6/s6-done-800.jpg` (heading, bold, inline code, link, code block with Copy), `s6-code-420.jpg` (a long code line scrolls inside its box), `s6-table-420.jpg` (list, table, quote, `<script>` shown as text), `s6-stream-420.jpg` (mid-stream, unclosed fence: a growing code block with the mark at its end, no Copy yet). All in the gray theme, taken after the rebase.

## Notes for review
- Found in the real run at 420 px: a hidden screen-reader span (`.sr`, `position: absolute`) deep in a long answer had no positioned ancestor inside `main`, so it stretched the page; a wheel scroll then moved the header off and lifted the text box. `main` is now `position: relative` (test in `markdown.test.tsx`); checked again in the rebuilt app.
- Headings: `#` and `##` become `h3`, deeper ones `h4`, so answer headings stay under the app's own titles (spec: 18 px at most).
- Images are never loaded: an image shows its alt text as a link (same link rules).
- Task list items show `[ ]` / `[x]` as text (no inputs in answers).
- Not checked: a link click opening the real browser (it would take the user's screen); the opener path is covered by the app test (invoke with the checked URL) and the Rust capability test.
- Styles use tokens only (no colour values, no `--blue` / `--you`). Rebased on the gray theme (PR #33); the only conflicts were the `chat.ts` import line in `App.tsx` and neighbouring lines in `tokens.css`.

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Tester | pass in round 4 (fence in quote/list fixed) | 51831d9 | PR #34 comments |
| Security | pass in round 4 (table cell budget per answer, port guard) | 51831d9 | PR #34 comment by Engineering Lead for Security |
| UX/UI | pass every round | 51831d9 | PR #34 comments |

## Log
- 2026-12-02: created (draft) from audit item 3; the owner chose to do it before S7 (queue / steer). Moves to ready when S5 is done.
- 2026-12-02: UX/UI style spec merged (PR #24, `design/S6-markdown/spec.md`); owner chose to support tables. Still draft until S5 is done.
- 2026-12-02: owner saw S5 and said "s6 ต่อเลย" (S6 → ready).
- 2026-12-02: Dev 2 started on `feat/s6-markdown` (→ in-progress); library: marked 18.4.0, Lexer only (+16.1 kB gzip), comparison sent to Security
- 2026-12-02: owner approved `tauri-plugin-opener` (via Engineering Lead): the Rust crate and the permission `opener:allow-open-url` for http, https and mailto only; Security must pass it before merge
- 2026-12-02: Security passed the plan with conditions (Lexer only, checked URL sent as is, no `app`/`with`, `open_js_links_on_click(false)`, no in-app navigation, tests in the DOM and at the Tauri layer); all done
- 2026-12-02: code, tests, real run and screenshots done → review (Tester, Security, UX/UI)
- 2026-12-02: gray theme (PR #33) merged first; rebased on main 4905b06 (conflicts: `App.tsx` import line, `tokens.css` neighbours), screenshots retaken in gray, reviews asked again at the new SHA
- 2026-12-02: review round 1 at 5c8204a: UX/UI pass (2 optional notes). Tester: an unclosed fence inside a quote or a list item showed Copy too early (nested blocks were told streaming=false) → fixed, test with 3 cases. Security: marked pads every table row to the header width before returning, so a big GFM table could hang the WebView → tables over 30 columns or 2,000 cells are refused before marked's table tokenizer runs (shown as typed), test; low note: the navigation guard accepted any port on tauri.localhost → default port only, test
- 2026-12-02: review round 3 at a595b77: Tester pass, UX/UI pass. Security: the cell cap restarted for every table, so many small tables could still go over it → one cell budget per answer (all tables, nested ones included; only tables marked builds count), test
- 2026-12-02: Tester, Security and UX/UI passed at 51831d9; PR #34 merged (S6 → done). Not checked by anyone: clicking a link in the real window (covered by app and Rust tests). Retro: `retro/2026-12-02-s6-markdown-gray.md`.
