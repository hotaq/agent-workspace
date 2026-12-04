# S9: Search the saved chats

Status: draft · Owner: Dev 2 (logic, Rust, working markup), then UX/UI (styling) · PR: — · Plan step: after 8

## Goal
The owner types a few letters in the list's top row and sees only the chats whose name matches, also chats that were not loaded yet, and opens one.

## Where it sits
**Waiting for the owner to choose from mock round 2:** ◫ moves to the window's title bar, the search field is wide next to +, and the whole app may get denser. Until then the code uses working markup in the list's top row (after #56: ◫, the field, the round +); the final place and sizes follow the mock. A dark capsule with a magnifier, as in the owner's picture (`Shared/Transfers/072c917c…/image.png`). Look and Thai copy from UX/UI, merged by Engineering Lead:
- `<input type="search">`, placeholder "ค้นหาแชต", aria-label "ค้นหาแชตจากชื่อ", title "ค้นหาแชต (⌘F)". WebKit's own cancel button is hidden.
- A clear button × only while there is text, aria-label "ล้างคำค้น": it does what the first Esc does, and focus goes back into the field.
- A `.sr` line with `role="status"`: "พบ N แชต", or that none was found, said once every page is loaded (not while pages still come).
- Target ≥ 44 px; the whole capsule (label) is clickable; the focus ring goes round the capsule. No new tokens. No highlight of the matched letters. Exact sizes and spacing: from the mock (above).

## What it searches
- **The chat's name only**: the `title` the list shows (Codex's `preview`, the first question, cut to one line). Not the text inside chats: Codex 0.169.0 cannot search it, and reading every rollout file ourselves would mean a store of our own (S8 decision: Codex's storage only).
- **All saved chats, not only the loaded pages** (the fallback after the probe below; Engineering Lead):
  1. The first letter typed starts loading the rest of the plain list: `chat_list { cursor }` page after page (50 a page, no `searchTerm`), once per search session. The pages it loaded stay when the field is cleared, so the next search does not load them again.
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

**So `searchTerm` does not fit the rule on screen** (case-insensitive, on the title shown): typing "apple" would miss "Apple pie", and a row could match on text it does not show. **Decided: the fallback** (Engineering Lead: a row that shows up for text it does not show, or a miss on case, would puzzle the owner). While a search is open, the screen loads every remaining page of the plain list (no `searchTerm`, pages of 50, once per search session, kept until the list changes) and filters the titles on screen, case-insensitive (`toLocaleLowerCase`), on the one-line title. No Rust change. Cost: one `thread/list` call per 50 chats (≈ 0.1 s each here); rows show from the loaded pages at once, the rest as pages come.

## Behaviour
- ⌘F focuses the field (and shows the list first if it is hidden, or opens the drawer at ≤ 560 px). ⌘F while in the field selects its text.
- Esc in the field: clears it if it has text; if it is empty, focus goes back to the open chat's box, and at ≤ 560 px the drawer closes too (so focus never lands on a box the drawer covers). Esc never stops a turn while focus is in the field (as the drawer's Esc, S8).
- Enter in the field opens the first row; ↓ moves focus to the first row.
- While a search is open: group headings (วันนี้ / เมื่อวาน / ก่อนหน้านี้) with no row left are hidden; marks (● / ■) and ■ กำลังทำงาน stay on their rows. No spinner while Codex searches.
- **Still loading the remaining pages:** never "ไม่พบ…" yet. With no matching row so far, a `.list-note` "กำลังค้นแชตก่อนหน้านี้" (no spinner); matching rows show as they come.
- **No match** (every page loaded): "ไม่พบแชตที่ชื่อมี “{คำค้น}”" as a `.list-note`, where the empty-list line sits; temporary rows stay above it; the field keeps its text.
- **Loading the rest fails** (Codex stopped, timeout): the filtered loaded rows stay; under them "ค้นแชตก่อนหน้านี้ไม่ได้ ที่เห็นคือแชตที่โหลดไว้แล้ว" with ลองอีกครั้ง (`role="alert"`, `.act`).
- **Temporary rows** ("แชตใหม่ · ยังไม่มีข้อความ"): always shown above the results, whatever is typed (they have no name yet; hiding them would hide the chat being written).
- The open chat's row: shown only if it matches (the chat itself stays open).
- Clearing the field brings back the full list as it was (rows, paging), without a new `chat_list` if nothing changed meanwhile.
- The field's text is not kept across app starts.
- A chat that gets its row while a search is open (first turn taken, S8) shows only if it matches.

## Acceptance criteria
- [x] Probe result written here (searchTerm on preview, case, Thai, paging).
- [ ] Typing filters the loaded rows at once; the first letter loads the remaining pages once per session; they are kept after clearing; a page that comes later only adds matching rows.
- [ ] A chat on a page not loaded yet is found (fake hub with 120 chats).
- [ ] ⌘F, Esc (clear, then back to the box; the drawer closes at ≤ 560 px), ×, Enter, ↓ as above; Esc in the field never sends `chat_stop`.
- [ ] Loading, no-match and search-failed lines with the copy above (no "ไม่พบ" before every page is loaded); `role="status"` count; empty group headings hidden; temporary rows always shown.
- [ ] Seeded web test (S8 harness): random typing and clearing mixed with S8 events; property: the rows shown are always the matching subset of what a full list would show, marks unchanged, nothing typed in any chat's box changes.
- [ ] e2e at 1200 and 420 px: field ≥ 44 px high as a target, ≥ 12 px from +, the row does not wrap; screenshots of empty, typing, results, no match.
- [ ] Numbers in the code PR: JS and CSS size against `main`; time to load every page on the fake with 120 chats and on the owner's real list (the number of chats only, never titles). Over 1,000 chats or over 2 s: tell Engineering Lead first.

## Out of scope
- The filter icon in the picture (no filters exist yet; Engineering Lead's advice). The field leaves room for it later.
- Searching the text inside chats; rename; delete.
- Highlighting the matched letters (UX/UI may ask; then a small follow-up).

## Decided (Engineering Lead, 2026-12-04)
1. Search all chats: probe first. After the probe (case-sensitive, matches text the row does not show), the fallback: load the remaining pages of the plain list once per search session and filter on screen (see "What it searches"). No Rust change, so no Security review: CI, Tester and UX/UI.
2. Esc on an empty field: back to the box; at ≤ 560 px the drawer closes too.

## Tasks
- [ ] Dev 2: probe, then code + tests in one PR with working markup
- [x] UX/UI: look and copy before code (merged above by Engineering Lead); styling after

## Numbers
| Measure | Value | Source |
|---|---|---|

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-04: created (draft) by Dev 2 on the owner's request; sent to Engineering Lead.
- 2026-12-04: Engineering Lead decided the two choices and merged UX/UI's look and copy.
- 2026-12-04: probe on real Codex 0.169.0; Engineering Lead chose the fallback.
