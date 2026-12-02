# S5: Polish the chat screen

Status: done · Owner: Dev 2 (code), UX/UI (item 12 design) · PR: #21 (audit), #23 (item 12 options), #26 (code) · Plan step: after 4

## Goal
The chat screen from S4 feels finished: no layout bugs, a lighter text box, a clear status, and small conveniences (sticky question, copy). Same "1 thread" layout and Hermes theme.

## Acceptance criteria
Items are from `design/S5-polish/audit.md`; screenshots there show each proposal. `proposal.css` and `proposal.js` are design sketches, not code to copy as is.
- [x] 1. Turn error title wraps normally in WebKit (no "2 / นาที" break): screenshot at 800 and 420 px
- [x] 2. The "↓ ไปคำตอบล่าสุด" button floats over the footer; the text being read does not move when it shows or hides (test or measured 0 px shift)
- [x] 4. One-row text box (text + button); hint under the box; "ถึง Codex" kept as an accessible label only
- [x] 5. Empty and starting views sit just above the text box; heading uses the narrow-window size token
- [x] 6. New empty-view copy from the audit
- [x] 7. A disabled text box looks disabled (dashed edge, see-through)
- [x] 8. Header: smaller app name, stronger status with an 8 px square (working = ink, error = err, other = ink-2)
- [x] 9. Starting shows a seconds counter like waiting does
- [x] 10. The question of the turn being read sticks under the header as one short line; works in a short window
- [x] 11. A small "คัดลอก" button under each finished answer; not shown while streaming
- [x] 12. Softer user message block. UX/UI draws 2 options with existing tokens, the owner picks one, then Dev 2 applies it as tokens
- [x] 13. The window opens centered at 1200×800 (owner: "too small", wants about 1180×800); minimum stays 420×480; size is not remembered yet (that needs a plugin); screenshot `docs/screenshots/s5/s5-window-1200x800.jpg`
- [x] Web tests cover 2, 4, 9, 10, 11; contrast for any new colour pair ≥ 4.5 (text) / 3 (edges)
- [x] PR lists: JS bundle size change, app size change, CI times; before/after screenshots of every changed state at 800 and 420 px

## Out of scope
- Markdown and code in answers (S6, next)
- Queue or steer while Codex answers (S7)
- Saving chats, settings, other models

## Reviews needed
Tester, UX/UI (new UI). Security only if a change goes beyond CSS and React markup (for example the clipboard API needs a new Tauri permission).

## Tasks
- [x] Dev 2: web tests first (18 new, 79 in all), then CSS, tokens and `App.tsx`; mutation check: 14 planted bugs, each caught by a test
- [x] Dev 2: item 12 as tokens (`--you-soft`, `--you-bg`, `--you-ink`) with the owner's pick B
- [x] Dev 2: before/after screenshots of every state at 800 and 420 px in WKWebView (the app's engine), shift measured there
- [x] Dev 2: one real run on the Mac: release build, one Codex turn, copy button checked with the system clipboard

## Notes for review
- Item 1: the "2 / นาที" break did not show in my WKWebView shots of `main` (the audit's `1-error-title.jpg` shows it; it may depend on when the font loads). The title is no longer a flex row, so the cause is gone either way.
- Item 2: the button covers about one line of text at the bottom while it shows (audit risk, accepted there).
- Item 5: the 44 px `--title-size` is now unused and removed; the title uses `--title-size-narrow` (34 px) at every width.
- Item 10: the stuck question is a copy for the eye only (`aria-hidden`); the question itself stays in the transcript for screen readers. It shows only once the whole question is above the view while its answer goes on below the bar, and while no button is under it (real positions), so it never covers a question or a button.
- Item 11: "คัดลอก" shows under a done answer and under a stopped answer with text; not while waiting or streaming, not for an error turn. `navigator.clipboard.writeText` works in the Tauri window with no new permission (checked in the real app), so no Security review is needed for it.
- Item 12: `--on-you` is no longer used and removed; `--you` stays (the Send icon and Stop's pressed colour use it).

## Numbers
Mac (Apple silicon), release build `tauri build --no-bundle`. Before = `main` df462c0, after = this branch.

| Measure | Before | After | Source |
|---|---|---|---|
| App binary | 3,452,672 B | 3,452,672 B (±0: the 1.7 kB of new JS/CSS fits in the same pages; the files differ) | `ls -l target/release/agent-workspace`, `cmp` |
| JS bundle | 232.61 kB (72.98 kB gzip) | 234.34 kB (73.53 kB gzip), +1.73 kB (+0.55 kB gzip) | `vite build` |
| CSS | 7.10 kB (2.15 kB gzip) | 8.18 kB (2.41 kB gzip), +1.08 kB (+0.26 kB gzip) | `vite build` |
| Jump button shows: view height / text moves | −52 px / 0 px | 0 px / 0 px | WKWebView, 800×572 and 420×560 |
| Jump button hides (scroll back to the end): view height / text moves | +52 px / 22 px | 0 px / 0 px | WKWebView, 800×572 and 420×560 |
| Window on first open | 800×600 | 1200×800, centered; the chat column stays at most 680 px (`--column`) | `tauri.conf.json`, real app |
| Web tests | 61 | 79, all pass; no real Codex | `npm test` |
| Release build time (incremental) | 28.2 s | 26.3 s | `time tauri build --no-bundle` |
| CI times | — | in the PR body | GitHub Actions |

Contrast of new colour pairs (WCAG): your text `--ink` on `--you-soft` 12.22; status `--ink` on `--bg` 15.36; app name, hint, sticky question and copy label `--ink-2` on `--bg` 7.53; copy label on hover `--ink` on `--outline-hover` 11.93; status square `--err` on `--bg` 7.77 and `--ink-2` on `--bg` 7.53; copy button edge and dashed box edge `--edge` on `--bg` 3.48. The new message block against the page is 1.26: it is not a control, and its text is 12.22.

Screenshots (before left, after right): `docs/screenshots/s5/s5-<state>-<width>.jpg` for empty, starting, waiting, stream, stopped, error, start-error, done, long (jump button + sticky question) at 800 and 420, and `s5-short-800.jpg` (window at its 480 px minimum height). Example chat text; Codex is a scripted fake in these shots.

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| UX/UI | pass (rounds at 7814cec, 12487ff, 417c19a) | 417c19a | PR #26 comments |
| Tester | pass in round 3 (rounds 1–2 found 4 bugs, all fixed with tests) | 417c19a | https://github.com/hotaq/agent-workspace/pull/26#issuecomment-7350236956 |
| Security | not needed: CSS/React only, clipboard through `navigator.clipboard`, no new Tauri permission, no Rust change | — | — |

## Log
- 2026-12-02: owner asked "improve ux and ui ก่อน"; UX/UI audit in PR #21 (12 items).
- 2026-12-02: owner chose all items; item 3 (Markdown) moved to its own story S6, to be done before S7; item 12: make the user block softer. Created as ready.
- 2026-12-02: Dev 2 started on `feat/s5-polish` (→ in-progress); owner chose option B for item 12 (`--you-soft` #24246a, PR #23)
- 2026-12-02: all items done with tests, screenshots and one real run → review (Tester, UX/UI)
- 2026-12-02: review round 1 at 7814cec: UX/UI pass. Tester found 3 bugs, each fixed with a test: no seconds counter when Codex starts again in a chat (now a line under the last turn), the stuck question covered the next question or the copy button in a short window (now it shows only while the end of its answer is below the bar), and a second copy within 2 s cut the "คัดลอกแล้ว" label short (each copy now shows it for 2 s)
- 2026-12-02: review round 2 at 12487ff: UX/UI pass; Tester: the bar still covered half of a 44 px error action ("ส่งข้อความเดิมอีกครั้ง") in a short window. The bar now checks the real position of every button in the view (answer copy, turn error and start error actions) and hides while any is under it; 2 tests
- 2026-12-02: owner (via Engineering Lead): the window opens too small → item 13: opens centered at 1200×800 (min 420×480 kept, size not remembered yet); checked in the real app with one Codex turn
- 2026-12-02: Tester and UX/UI passed at 417c19a; PR #26 merged (S5 → done). UX/UI's 3 optional notes (rename `--title-size-narrow`, sticky bar in `--you-bg`/`--you-ink`, "กำลังเปิด Codex ใหม่ · N วิ") go to a small follow-up, not blocking. Retro: `retro/2026-12-02-s5-polish.md`.
