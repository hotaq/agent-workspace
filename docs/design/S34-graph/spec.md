# S34 Links: spec (direction B, cards with a small map)

The owner picked B on 2026-12-22 (mock `mock/?v=b`, `uxui/s34-graph-mocks` at 74c2ac72). This is the
build spec for Dev. Values come from `mock/graph.css`; the views are
listed in `mock/README.md` (all mock; the PR needs real-app shots).
The engine name below is "Codex"; the page uses whichever engine runs the job.

## 1. Rules

- The model suggests, the owner decides. A run changes nothing in memory or notes.
- Every change is one click on a card and gets an Undo line. Changes can be undone, newest first,
  until the owner leaves the page.
- Each suggestion is one card: at most one primary button, other buttons quiet, × to dismiss.
- Link types differ by line pattern and by word. Red is used only for Conflict.

## 2. Entry and page

- A Links icon button in the sidebar's bottom bar, next to Memory and Notes (32 px, frameless,
  `aria-current="page"` when open, tooltip "Links").
- Page header: "Links", Close (×) at 1200, Back at 420.
- Body, top to bottom: title and one-line lead, run bar, filters, then the two columns.

## 3. Run bar

- "Find links" button (primary) with the links icon.
- Beside it, two lines: what it costs ("Runs Codex once on your memories and notes") and the last
  run ("Last run today 9:42 · 21 items").
- Running: the button turns into "Finding links..." with three 4 px square dots that step
  (900 ms, `steps(1)`), plus a quiet Cancel, and a `role="status"` line "Codex is reading 21 items.
  Usually under a minute. You can leave this page." Under reduced motion the dots stand still.
- Fewer than 4 items: the button is disabled and the line says "Needs at least 4 items".

## 4. Filters

- Two menus (32 px): Bot (All bots or one bot) and Scope (Memory and notes, Memory, Notes).
- A row of type tabs with counts: All, Conflict, Duplicate, Stale, Ideas (`role="tablist"`).
  Related is not a tab: related links need no action and live on the map.

## 5. Two columns (1200)

`grid-template-columns: minmax(0, 1fr) 340px; gap: var(--s5)`. The right column is sticky.

### Cards (left)

Order: Conflict first, then Duplicate, Stale, Ideas; inside each, by how sure the model is.
Under the cards one line: "5 related links need no action. They are on the map."

| Type | Items shown | Why line | Buttons |
|---|---|---|---|
| Conflict | the 2 items | what disagrees, then "Keep one; the other is deleted." | Keep [A] · Keep [B] (both quiet) |
| Duplicate | the 2 items | what they share | Merge... (primary) · Keep both |
| Stale | the old memory and the newer item | what is newer, "The memory may be out of date." | Delete memory (danger) · Edit... |
| Idea | the draft memory with its scope | which items it came from, who would read it | Add memory (primary) · Edit... |

- Card: `--surface`, `--r-box`, padding s3 s4 s4. The picked card has a 1 px `--ink-2` inset ring.
  An Idea card is a draft: no fill, 1 px `--rule` ring.
- Card header: the type (line sample plus word, 600 weight; Conflict in `--err`) and
  "Suggested by Codex" (Idea: "Draft from 2 notes in Study"). × at top right, 32 px,
  `aria-label="Dismiss: conflict"`.
- Each item: Memory (round dot) or Note (square dot) · scope (All chats, the bot avatar and name,
  or Notes · folder) · Pinned · a "from file or web" tag when the source was a file or the web.
  Then the full text. Two items sit side by side; one column at 420.
- Merge... opens in the card: an editable field with the merged text, one hint line
  ("Replaces both with one memory for Code review. It stays pinned. You can undo it
  until you leave this page."), Merge and
  Cancel. Nothing is saved until Merge.
- After a change the card goes and the undo line shows at the top of the list (section 5.1).
- Dismiss (×) hides the suggestion until the next run. No undo line for dismiss.

### 5.1 Undo

A change is a delete, a merge, an edit or an added memory. Dismiss and Keep both change no memory or
note, so they get no undo line.

- One undo line on screen, showing the newest change: "Deleted a stale memory: "..."" with a quiet
  Undo.
- Undo puts that change back, its card returns to the list, and the line now shows the change before
  it. The owner can step back like this through every change made since the page was opened. When none
  is left, the line goes away.
- A new change goes on top; the older ones stay under it and can still be undone. A new Find links run
  keeps the history.
- Leaving the page clears the history. The page lead says so: "You can undo changes until you leave
  this page."
- **Never overwrite.** Before it writes, Undo checks that every item in that change is still as the
  change left it. If one was edited or deleted somewhere else, Undo writes nothing at all (a merge is
  never half undone) and says why in one line: "Couldn't undo the merge: the memory was edited after
  it." That change leaves the history, and the line moves on to the change before it, so one blocked
  step never locks the rest. With nothing before it, the reason shows alone, without a button.
- The same holds when the write itself is refused (for example, the memory is full): nothing changes
  and the line gives the reason. That change stays in the history, so the owner can try again.
- Mock: `?v=undo` shows the blocked step with the earlier change under it.

### Small map (right)

- Heading "Map", or "Map: the picked suggestion is lit" when a card is picked. 340 x 360 px.
- Picking a card (click or focus) lights its items and their line; everything else dims to 35%
  and loses its label.
- Nodes are buttons, at least 32 x 32 px: a 12 px shape (memory round, note square, from file or
  web with a dashed ring, draft idea hollow), the label (max 132 px), the scope under it. Labels sit
  on the page colour so lines never cross the words.
- Lines, all `--ink-2` except Conflict:

| Type | Line |
|---|---|
| Related | 1.5 px solid, 55% |
| Duplicate | 4 px solid |
| Conflict | 2 px dashed 5 3, `--err` |
| Stale | 2 px dotted 1.5 3, round caps |
| Idea | 1 px dashed 6 4, 80% |

- A legend under the map: the four shapes, the four line types, "All links are Codex suggestions".
- Clicking a node picks the first card that has it and scrolls the list to it.

## 6. Narrow (420)

- One column. Under the filters, two tabs: Suggestions and Map.
- The Map tab shows the full map, 640 px tall; nodes keep 16% from each side and drop the scope line.

## 7. States

| State | What shows |
|---|---|
| Empty (< 4 items) | Find links disabled; "Too few items to link" and how to add items |
| Running | dots, Cancel, the map with nodes and no lines; the list says nothing changes |
| None found | "No links found", nothing changed, run again later |
| Error | a `role="alert"` box above the filters: "Codex didn't finish." with the reason, "Nothing was changed. The suggestions below are from the last run.", Try again; last run's cards stay under "From the last run, today 9:42" |
| Large (200+ items) | the map groups into clusters sized by count, unlinked items hidden with a count; each type shows its first card and "Show N more [type]" |

## 8. Bot avatars here

Use the S33 avatar (direction C, `docs/design/S33-bots/avatars.md` on `uxui/s33-bots-mocks`), still,
with no motion. At 16 px (cards) and 14 px (map) show the frame shape only, no role badge: the
badge would cover the mark, and the bot name is always written next to it.

## 9. Access

- Cards are `article`s; the map is `role="group"` with the label "Map of suggested links".
- Every control is 32 px or larger. Keyboard: Tab through cards and their buttons; the map nodes
  are in the tab order after the list.
- The type is never shown by colour alone (word plus line pattern).
- Undo, running and error lines use `status` or `alert` so a screen reader hears them.
