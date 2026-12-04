# S9: Search the saved chats

Status: done · Owner: Dev 2 (logic, working markup), then UX/UI (styling, system B) · PR: #58 (story), #59 (compact), #61 (code), #63 (system B), #60 (title bar), #69 (test) · Plan step: after 8

## Goal
The owner presses 🔍 (or ⌘F) in the list's bottom bar, types a few letters and sees only the chats whose name matches, also chats that were not loaded yet, and opens one.

## Where it sits
**The owner chose direction 1, the bottom bar (round 4, `Shared/Transfers/36f42b0c…/s9-r4-directions.jpg`, top row).** The screen's words are English (owner; table by UX/UI: `Shared/Transfers/s9-system/copy-en.md`), all in `web/src/copy.ts`; chat text and titles stay as typed.
- No list heading: the list starts right under the window's title bar (overlay title bar, #60: the traffic lights over the 40 px top row, centred on it at y = 20; that row moves the window; the chat behind the drawer is inert, and picking the open chat again focuses its box).
- At the bottom of the list, a small bar: "✎ New chat ⌘N" and a 🔍 button. 🔍 or ⌘F turns this bar into the search field (with ×); Esc or × turns it back.
- Groups Today / Yesterday / Earlier; rows are one 32 px line: the chat's name and, at the end (`.end`), only its mark (UX/UI system B, owner: no time). ● done and the working ■ say "Done" / "Working" / "Stopping" to screen readers only; "Failed" shows with its ■ (it differs from the working ■ only by color).
- No round + button (also none in the chat's header), and no temporary rows: a new chat Codex has not saved is the "✎ New chat" row of the bottom bar (see "One new chat at a time").
- Working markup with the class names UX/UI's system B styles; all sizes and styling are UX/UI's, in the PR after this one.

The field:
- `<input type="search">`, placeholder "Search chats", aria-label "Search chats by name", title "Search chats (⌘F)". WebKit's own cancel button is hidden.
- A button × while the field is open, aria-label "Close search": it clears the text and turns the bar back (✎ New chat and 🔍), focus on 🔍 (direction 1: "Esc/× turn it back").
- A `.sr` line with `role="status"`: "1 chat found" / "N chats found", or "No chats match “…”", said once every page is loaded (not while pages still come).
- **Targets** (compact sizes, Engineering Lead, 2026-12-04: 32 px on a Mac with a mouse): the field, rows, ✎ New chat and 🔍 / × are 32 px high; the icons under a reply and on a code block are 28 px (owner's icon bar, UX/UI: 16 px icons in a 28 px target, `--control-small`). The whole capsule (label) is clickable; the focus ring goes round the capsule. No highlight of the matched letters.

## Reply actions (owner, 2026-12-04: one ⋯ with a menu instead of the "Copy" text button; more items go in it later)
Under each finished answer (done, or stopped with text), never while it streams or for an error:
- Markup: each reply is `div.reply` (`.latest` on the last one) with its `.codex`, then `div.acts` (`role="group"`, aria-label "Reply actions"; `.open` while its menu is open) holding one `button.ib.reply-more` (aria-label and title "More", `aria-haspopup="menu"`, `aria-expanded`). No copy icon: it did the same as "Copy text" (owner: "มันมีปุ่ม copy สองอัน", then "เอา ⋯ อันเดียว").
- **Shown** on hover or focus, and always on the latest reply; hidden ones keep their room (opacity, so nothing moves and Tab still reaches them). "Latest" is the last turn on screen: while a new turn runs (no ⋯ yet), the answer before it shows its ⋯ on hover or focus only.
- **⋯** opens `div.menu[role=menu]` (aria-label "Reply options"; `.up` when there is no room below it in the chat) with `button.mi[role=menuitem]`:
  - "Copy text": the answer as the screen shows it, each answer block read as drawn (blocks split by a steer are separate Markdown) (no Markdown marks: `plainText`, list items "• " or their number, table cells tab-separated, code as typed, a link as its text).
  - "Copy as Markdown": the answer as Codex wrote it (your steers left out).
- Focus goes to the first item (↑ on ⋯: the last). ↑ ↓ Home End move and wrap; Tab and Shift+Tab stay inside; Esc, a pick or a click outside closes it and focus goes back to ⋯ (a click into a text box leaves focus there; focus moves after the press is done, as WebKit moves it to the page during the press). Esc in the menu never stops a running turn.
- **After a copy**, ⋯ shows ✓ with a `span.tip` "Copied" for 1.5 s (× and "Couldn’t copy" when the clipboard refuses); a `role="status"` line says the same; copying again restarts the 1.5 s.
- **Code blocks**: one `button.ib.code-copy` (aria-label and title "Copy code"), the same ✓ and tip; it copies the code as typed.
- A mouse press on any of these never takes focus (`preventDefault` on mousedown): a code copy leaves focus in the text box; the open menu takes focus as a menu does. Tests press as WebKit does: mousedown → blur → click.

## One new chat at a time (Engineering Lead, 2026-12-04)
With no temporary rows, one row ("✎ New chat") stands for the new chat Codex has not saved yet, so there is at most one such chat:
- ✎ or ⌘N while that chat exists (sent and waiting for Codex, or stopped before Codex took it: `not_sent`) goes back to it; no other new chat is made. A new chat with nothing sent still goes away when left (S8).
- S8 rules stay: the cap never drops it (so the screen holds at most the cap + 1 chats); `not_sent` puts its message back in its box, and the box and its draft are there after visiting other chats.
- Marks: ■ Working while its first turn runs, and ■ Failed when it failed while hidden (`process_died` before the first piece), show on the ✎ row; the dot and label of the list button count them.
- `aria-current` is on the ✎ row while that chat is open; pressing the ✎ row then changes nothing.
- Once Codex saves it, it gets its history row (named by the message Codex took) and ✎ makes a new chat again.
- Tests: ⌘N while the new chat waits for Codex goes back to it; `not_sent`, then 6 other chats, then back: message and draft complete (the #53 Security case).

## What it searches
- **The chat's name only**: the `title` the list shows (Codex's `preview`, the first question, cut to one line). Not the text inside chats: Codex 0.169.0 cannot search it, and reading every rollout file ourselves would mean a store of our own (S8 decision: Codex's storage only).
- **All saved chats, not only the loaded pages** (the fallback after the probe below; Engineering Lead):
  1. The first letter typed starts loading the rest of the plain list: `chat_list { cursor }` page after page (100 a page, Rust's `LIST_PAGE`; no `searchTerm`), once per search session. The pages it loaded stay when the field is cleared, so the next search does not load them again.
  2. Filtering is on the screen only, at once as you type: rows from the pages loaded so far, then more as pages come. No Rust change.
- Match rule: trim the start and end of the text, then a case-insensitive substring (`toLocaleLowerCase`) of the title the row shows (one line); Thai as typed (no tone-mark or vowel folding).

## Probe result (2026-12-04, real Codex 0.169.0, `docs/probes/s9-search-probe.py`)
Seven saved threads in an empty temp folder (deleted after), searched with `thread/list` `searchTerm`:
- It matches `preview` (the first question): "Apple pie" → that chat; Thai ("แกง" → both curries, "แกงเขียว" → one) and emoji work.
- **Case-sensitive**: "apple" finds nothing; "APPLE" finds only the chat that has "APPLE"; "Apple pie" finds "Apple pie…".
- It matches the **whole first question**, not the one line the list shows: a word on its second line, and a word 400 characters in, both match.
- It also matches `name` when one is set (the app never sets one).
- It does not match the second question. No trimming ("  apple  " finds nothing); `""` lists all; `%` and `_` are plain characters.
- Pages with `cursor` work (limit 2: 4 pages, no repeats). About 70–90 ms a call for 7 threads.

**So `searchTerm` does not fit the rule on screen** (case-insensitive, on the title shown): typing "apple" would miss "Apple pie", and a row could match on text it does not show. **Decided: the fallback** (Engineering Lead: a row that shows up for text it does not show, or a miss on case, would puzzle the owner). While a search is open, the screen loads every remaining page of the plain list (no `searchTerm`, pages of 100, once per search session, kept until the list changes) and filters the titles on screen, case-insensitive (`toLocaleLowerCase`), on the one-line title. No Rust change. Cost: one `thread/list` call per 100 chats (≈ 0.1 s each here); rows show from the loaded pages at once, the rest as pages come.

## Behaviour
- ⌘F focuses the field (and shows the list first if it is hidden, or opens the drawer at ≤ 560 px). ⌘F while in the field selects its text.
- Esc in the field (also with a modifier, or an input method's own Esc, which only stays in the field): clears it if it has text; if it is empty, the bar turns back (✎ New chat and 🔍), focus goes back to the open chat's box, and at ≤ 560 px the drawer closes too (so focus never lands on a box the drawer covers). Esc never stops a turn while focus is in the field (as the drawer's Esc, S8).
- Enter in the field opens the first row shown (with an empty field: the first chat); ↓ moves focus to the first row.
- The new chat becoming ready (or a start error) never moves focus out of the search field; ✎ pressed while its new chat is open puts focus in its box.
- While a search is open: group headings (Today / Yesterday / Earlier) with no row left are hidden; marks (● / ■) and the working ■ stay on their rows. No spinner while Codex searches.
- **Still loading the remaining pages:** never "No chats match…" yet. With no matching row so far, a `.list-note` "Searching older chats…" (no spinner); matching rows show as they come.
- **No match** (every page loaded): "No chats match “{text}”" as a `.list-note`, where the empty-list line sits; the field keeps its text.
- **Loading the rest fails** (Codex stopped, timeout): the filtered loaded rows stay; under them "Couldn’t search older chats. Showing loaded chats only." with Try again (`role="alert"`, `.act`), which asks for that page again. A page asked by "Show older chats" that fails while a search is open shows this line too (not the list's error). A search's page that fails after its search was cleared (a new search session started) marks nothing; the new search asks for it again.
- **The "✎ New chat" row** is in the bottom bar, not in the results: a search never filters it (the new chat has no name yet). While the field is open it takes the bar; the ✎ row (and its mark) is back with Esc or ×, and the list button's dot and label still count its mark.
- The open chat's row: shown only if it matches (the chat itself stays open).
- Clearing the field brings back the full list as it was (rows, paging), without a new `chat_list` if nothing changed meanwhile.
- The field's text is not kept across app starts.
- A chat that gets its row while a search is open (first turn taken, S8) shows only if it matches.

## Acceptance criteria
- [x] Probe result written here (searchTerm on preview, case, Thai, paging).
- [x] Typing filters the loaded rows at once; the first letter loads the remaining pages once per session; they are kept after clearing; a page that comes later only adds matching rows.
- [x] A chat on a page not loaded yet is found (fake hub with 120 chats).
- [x] ⌘F, Esc (clear, then back to the box; the drawer closes at ≤ 560 px), ×, Enter, ↓ as above; Esc in the field never sends `chat_stop`.
- [x] Loading, no-match and search-failed lines with the copy above (no "No chats match" before every page is loaded); `role="status"` count; empty group headings hidden; the ✎ row never filtered.
- [x] Seeded web test (S8 harness): random typing and clearing mixed with S8 events; property: the rows shown are always the matching subset of what a full list would show, marks unchanged, nothing typed in any chat's box changes.
- [x] e2e at 1200 and 420 px: field ≥ 32 px high as a target (Engineering Lead, 2026-12-04), the bottom bar (✎ New chat ⌘N, 🔍, or the field with ×) does not wrap. (Screenshots: with UX/UI's styling PR.)
- [x] English copy: every screen word from `copy.ts` (no Thai left, checked by a test); `lang="en"`; "1 chat found" / "N chats found"; waiting lines "5s", "1m 5s"; tests read the words from `copy.ts`.
- [x] Reply actions as above (⋯ only), tested in jsdom and in WebKit at 1200 and 420 px (28 px ⋯ and code icon, shown on the latest reply and on hover, the menu by keyboard and mouse, opens upward inside the chat, ✓ Copied on ⋯, a code copy keeps the box's focus).
- [x] Numbers in the code PR: JS and CSS size against `main`; time to load every page on the fake with 120 chats and on the owner's real list (the number of chats only, never titles). Over 1,000 chats or over 2 s: tell Engineering Lead first.

## Out of scope
- The filter icon in the picture (no filters exist yet; Engineering Lead's advice). The field leaves room for it later.
- Searching the text inside chats; rename; delete.
- Highlighting the matched letters (UX/UI may ask; then a small follow-up).

## Decided (Engineering Lead, 2026-12-04)
1. Search all chats: probe first. After the probe (case-sensitive, matches text the row does not show), the fallback: load the remaining pages of the plain list once per search session and filter on screen (see "What it searches"). No Rust change, so no Security review: CI, Tester and UX/UI.
2. Esc on an empty field: back to the box; at ≤ 560 px the drawer closes too.

## Tasks
- [x] Dev 2: probe, then code + tests in one PR with working markup (#61)
- [x] UX/UI: look and copy before code (merged above by Engineering Lead); styling after

## Numbers
| Measure | Value | Source |
|---|---|---|
| JS bundle | 325,860 B (gzip 100,096) vs `main` 319,621 B (gzip 97,640): +6,239 B (+2,456 gzip) | `vite build`, PR #61 vs `main` 2748281 |
| CSS bundle | 16,867 B (gzip 4,211) vs `main` 15,873 B (gzip 3,938): +994 B (+273 gzip) | same |
| Build time | 0.27–0.29 s vs `main` 0.26 s (3 runs each) | `vite build` |
| Unit tests | 306 in 17.0–17.4 s vs `main` 249 in 14.1–15.0 s (wall, both at load ≈ 4.5). The seeded tests run in four files side by side (S8; S9 in two halves of 125 rounds): with them in one file it was 34 s, with S9's 250 rounds in one file 22.5 s | `vitest run`, 2 runs each |
| e2e (WebKit) | 13 in 5.2 s vs `main` 10 in 3.8 s | `playwright test` |
| Filter per keystroke | 0.005 ms at 120 chats, 0.04 ms at 1,000, 0.34 ms at 10,000 | `searchView`, 200 runs |
| Copy text of a long answer | 0.32 ms for 4,018 characters | `plainText`, 100 runs |
| Owner's real list | 7 chats, 1 page; `thread/list` 20–45 ms | real build, 2026-12-04 |
| Every page with 120 chats | Not measured on real Codex (the owner has 7 chats; making 120 real chats was not worth it). Estimate: 1 extra `thread/list` call at 100 a page, ≈ 70–90 ms (S9 probe), so about 0.1 s until every row is searched; rows from loaded pages show at once. On the fake (50 a page): 2 extra calls, one at a time | probe + `Chats.test.tsx` "a chat on page 3 of 120" |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Tester | round 1: 7 blocks (Esc with a modifier / IME, focus pulled from the field, a page failure on the wrong search, bar on 3 lines and marks 0 × 0, Enter on an empty field, menu outside click focus, Copy text across a steer), fixed with a test each | faf27f4, 84e532a | PR #61 comments |

## Log
- 2026-12-04: created (draft) by Dev 2 on the owner's request; sent to Engineering Lead.
- 2026-12-04: Engineering Lead decided the two choices and merged UX/UI's look and copy.
- 2026-12-04: probe on real Codex 0.169.0; Engineering Lead chose the fallback.
- 2026-12-04: the owner chose round 4 direction 1 (bottom bar); "Where it sits" and "One new chat at a time" updated (Engineering Lead's rule).
- 2026-12-04: owner's picks (Engineering Lead): English screen words, reply icons with a ⋯ menu, design system B; UX/UI's class names for rows and reply actions (rows: mark only, no time). Story, numbers and PR #61 updated by Dev 2.
- 2026-12-04: the owner kept only ⋯ under a reply (the copy icon did the same as "Copy text"); the copy feedback moved to ⋯. Bottom bar markup order: icon → label → ⌘N (UX/UI's PR lays it on one line).
- 2026-12-04: Tester round 1 fixed (12 new tests fail on the old code); the S9 seeded rounds run in two halves side by side.
- 2026-12-05: #63 (system B), #60 (title bar) and #69 (sticky-top test) merged; S9 done. Retro: `docs/retro/2026-12-05-s9-search.md`.
