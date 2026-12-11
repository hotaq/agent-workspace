# S18: the new left side and the Notes page

**Decision (2026-12-11, owner):** direction **C, persistent bots**. Notes are stored **inside Thoth's own data** (`<app_data>/notes/`; an Obsidian vault folder comes later as L6, after Security). A new note is seen by **no bot until the owner chooses** (deny by default). A and B are not chosen; they stay below as history. See `docs/decisions.md`.

**Merge gate for the look:** the L3 screens (Notes page, editor, backlinks, Accept card, safe display) and the L5 screens (bots on the left side, access settings) merge only after the owner has seen screenshots from the real app and approved them. This mock is the target, not the approval.

Status: design only, no app code. Dev builds C in the steps of §5.
Mock: `mock/s18.html?v=A|B|C&s=<state>` (uses `web/src/styles/tokens.css`, sample data only).
Shots: `shots/` at 1200 and 420 px wide (2x). `A-*` and `B-*` are kept as history (not chosen).
Security input: `~/OpenBot/Shared/team/agent-workspace/S18/security-scope.md` (B1–B9). B8 and B9 are drawn here.

## 1. What the owner asked for

1. Notes like Obsidian: Markdown, `[[links]]` and backlinks (the notes that link back to this one).
2. Choose which bot knows what.
3. Don't send everything to the model. Show what a bot "sees" and how big it is.
4. The left side may need to change completely.

"Bot" isn't defined yet, so each direction below takes a different meaning:

| Direction | A bot is… | The left side lists… |
|---|---|---|
| A. Chats + spaces | a chat | chats, grouped by folder |
| B. Engines as bots | an engine (Codex or Claude) | the 2 engines, then chats |
| C. Persistent bots (chosen) | a named agent with its own notes, memory and default model | bots, each with its chats |

What all three share:
- The Notes page, the "Seen by" chips, Always / When relevant / Never, and "What X sees".
- The engine logo on each chat row. A chat that used both engines shows both logos.
- The divider when the engine changes mid-chat, with "Show what it got" (the hand-off summary).

How this differs from the reference the Lead shared (another app's sidebar):
- We don't copy its look or code. Rows reuse Thoth's 32 px `.row`, its group labels and its bottom bar.
- Bots get 2-letter monograms, not pictures. Thoth's brand mark stays only in the header.

## 2. The directions

### A. Chats + spaces (bot = chat) — not chosen
Shots: `A-side-1200`, `A-side-420`, `A-knows-1200`.
- **Main unit:** the chat. Groups are folders (demo-app, Writing) plus Today and Archived. A group label shows "3 notes".
- **Knowledge scope:** set per folder. The header chip "Knows demo-app, Team rules · 2.4 KB" opens the list, and a chat can override it.
- **Engine and model:** chosen per chat in the S16 picker and switchable mid-chat. The notes stay the same after a switch.
- **Good:** the smallest change from today's app (S11 already scopes memory per folder).
- **Weak:** "which bot knows what" turns into "which folder knows what". There is no bot the owner can name.

### B. Engines as bots (bot = engine) — not chosen
Shots: `B-side-1200`, `B-side-420`.
- **Main unit:** the engine. Two cards (Codex, Claude) show the model and "Knows 5 notes · 2.4 KB", with that engine's chats below.
- **Knowledge scope:** set per engine. Only 2 sets of knowledge are possible.
- **Mid-chat switch:** the chat moves to the other engine's knowledge, and the divider says what was gained or lost.
  - Security notes that this conflicts with the hand-off: permissions change mid-chat (security-scope §6.1).
- **Good:** easy to explain.
- **Weak:** it doesn't fit need 2 once there are more than 2 roles. A chat that used both engines has no clear home.

### C. Persistent bots (bot = agent) — chosen 2026-12-11
Shots: `C-side-1200`, `C-side-420`, `C-bot-1200`, `C-bot-420`, `C-suggest-1200`, `C-suggest-420`.
- **Main unit:** the bot, for example Builder, Reviewer, Writer or Home helper (sample names). The owner sorts bots into sections (Work, Personal).
  - Each row shows a monogram with the engine badge, name and role, time, and the last line.
  - The open bot lists its chats plus "All 6 chats".
- **Knowledge scope:** set per bot, by category, with Always / When relevant / Never. A size meter shows "2.4 KB of 8 KB".
- **Engine and model:** each bot has a default and each chat can switch. The bot keeps the same notes and memory on both engines, which matches Security's recommendation.
- **Multi-engine chat:** the row shows both logos. Each answer is labelled with its engine, and a divider marks the switch.
- **Good:** answers need 2 directly. The knowledge stays the same when the engine changes.
- **Weak:** the biggest change. It needs a "bot" record (name, default engine, folder, which notes it sees, its memory).

## 3. The Notes page (same for all directions)

Shots: `notes-*-1200` and `notes-*-420`.

| State | Shot | What it shows |
|---|---|---|
| List | `notes-list-420` (at 1200 the list sits beside the note) | Categories, size of each note, search, New note |
| Note | `notes-note` | Seen by chips; `[[links]]` underlined in the accent colour; a missing link is dashed with Create; Linked from (backlinks) plus unlinked mentions |
| New note | `notes-new` | **No bot sees it until the owner chooses**, even in a category bots can see (owner's decision, deny by default). "Choose who sees it" opens the access screen |
| Edit | `notes-edit` | Plain Markdown, size counter, Cancel/Save |
| Link picker | `notes-link` | Typing `[[` opens the note picker; ↑↓ Enter Esc; or create a new note |
| Who sees a category | `notes-access` | Per bot: Always / When relevant / Never, for notes already shared. A new note stays hidden until shared. "Changes apply to new chats only." |
| What Builder sees | `notes-sees` | Meter (KB, about tokens, of 8 KB) and the three levels, then the first lines of the exact text sent |
| Empty | `notes-empty` | What notes are for, plus New note |
| Secret refused | `notes-refused` | A key in the text: not saved, field marked, says how to fix it |
| Save error | `notes-error` | "Couldn't save…" banner; the text is kept; Try again |

Meaning of the levels (this is how we save context):
- **Always:** the full text goes into every new chat, counted against the cap.
- **When relevant:** only the titles go in. The bot opens a note when it needs it, through the app's own check.
- **Never:** the bot can't open the note, see its title or count it (B1).

### Security items drawn here
- **B8. Notes from the model need Accept** (`C-suggest-*`).
  - The model can only suggest. The card shows where the note will go, its size, "not saved yet" and that no bot sees it after Accept until the owner chooses (deny by default), with Dismiss / Edit first / Accept.
  - "Bots can't save notes on their own."
- **B9. Safe display** (`notes-note-*`).
  - A link that runs code is shown struck through, can't be clicked, and is labelled "Link can't open: it runs code".
  - A web image isn't loaded; a dashed box says so.
  - Web links open in the browser only after a confirm. No raw HTML is shown.
- **Revoking access applies to new chats only.** This is written on the access screen from the start, as Security asked.

The other Security items (B1–B7: one Rust check, access list kept apart from the note, size caps, hand-off strips note blocks, links resolved by the app) are Dev's. They don't change these screens, except that "Never" hides titles and counts too.

## 4. Comparison

| | A. Chats + spaces | B. Engines as bots | C. Persistent bots |
|---|---|---|---|
| A bot is | a chat | Codex or Claude | a named agent |
| "Which bot knows what" (need 2) | per folder | 2 sets only | per bot |
| Knowledge stays the same when switching engine | ✓ | — | ✓ |
| Fits Security's recommendation (§6.1) | partly | — | ✓ |
| Change from today's app | small | medium | large |
| New data needed | scope per folder (S11 has it) | scope per engine | bot record + scope per bot |
| Multi-engine chats | both logos on the row | unclear home | both logos on the row |
| Works at 420 px | ✓ | ✓ | ✓ |

## 5. Recommendation (chosen: C)

**C, built in steps:**
1. The Notes page with links and backlinks, plus bots with "Who sees it" and "What X sees", on the current engine.
2. The left side lists bots and their chats.
3. Switching Claude/Codex mid-chat. This waits for the app-owned chat history and the hand-off rules (B6).

A as a smaller first step is no longer needed: the owner chose C.

## 6. Questions for the owner

Answered 2026-12-11: 1 (C, named agent), 2 (inside Thoth's data; vault later as L6), 4 (no bot). Still open: 3, 5, 6, 7, 8.

1. **What is a "bot"?** A chat (A), an engine (B), or a named agent (C, recommended)? **Answered: C.**
2. **Where are notes stored?** **Answered: inside Thoth's data; vault later (L6).**
   - Inside Thoth's own data (safer, recommended by Security).
   - Or a folder Obsidian can also open (needs extra protection, B3).
   - The mock says only "Markdown" so it fits both.
3. **Can notes be edited outside Thoth?** If yes, those edits skip the secret check at save time and are checked again on read.
4. **Who sees a new note by default?** No bot (drawn, recommended) or every bot? **Answered: no bot.**
5. **Notes from the model:** keep Accept on every card (drawn, recommended)?
6. **Size cap for "Always":** 8 KB per bot (drawn), or another number?
7. **Mid-chat switch:** is a summary of about 6 KB plus the newest messages enough? The backlog sets about 32k characters as the maximum.
8. **Removing access or deleting a note:** new chats only (drawn), or also clean up old chats?

## 7. Self-check (ui-direction-review-with-owner)

- [x] Owner's points summarised first; 3 whole-window directions; each says how it differs from the reference.
- [x] Built from Thoth's tokens as static HTML; sample names only; no real agent names; the reference image is not in the repo.
- [x] 1200 and 420 px for every direction and state; no sideways scrolling at 420 (checked in the draw run).
- [x] States: empty, typing (edit, link picker), results (note, sees), error, secret refused, new note, Accept card.
- [x] Mouse targets 32 px (rows, buttons); the 24 px level buttons sit inside a 28 px group. At 420 px, Dev should make them 44 px for touch.
- [x] No buttons without a real feature behind them. Each button maps to a feature named in §2–§3.
- [x] Accent used only for links, the unread dot and focus. The brand mark is only in the header.
- [ ] Hover and focus states are not drawn separately (the existing `.row` and `.ib` styles apply).
