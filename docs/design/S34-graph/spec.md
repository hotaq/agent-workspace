# S34 Links: spec (direction B, cards with a small map)

The owner picked B on 2026-12-22 (mock `mock/?v=b`). Updated 2026-12-23 with the owner's decisions
on merging and on notes. This is the build spec for Dev. What a click may write, who may read the
result and how Undo is kept are in `docs/stories/S34-links.md`; this file says how it looks and reads.
Values come from `mock/graph.css`; the views are listed in `mock/README.md` (all mock; the PR needs
real-app shots). The engine name below is "Codex"; the page uses whichever engine runs the job.

## 1. Rules

- The model suggests, the owner decides. A run changes nothing in memory or notes.
- One click on a memory card keeps one of the two original texts, as it is. A new combined text is
  never one click: it goes through "Edit…", with both full texts on screen.
- A note never goes away from the card alone. The owner sees its full text and confirms once more.
- Every change gets an Undo line. Changes can be undone, newest first, until the owner leaves the page.
- Buttons are few and quiet (soft grey fill, no outline). A button that acts on one item sits under
  that item. The only primary buttons are Find links, Save, and "Add memory" when it is allowed (5.2).
- × dismisses a card. There is no "Keep both" button: it would do the same as ×.
- Link types differ by line pattern and by word. Red is used only for Conflict.

## 2. Entry and page

- A Links icon button in the sidebar's bottom bar, next to Memory and Notes (32 px, frameless,
  `aria-current="page"` when open, tooltip "Links").
- Page header: "Links", Close (×) at 1200, Back at 420.
- Body, top to bottom: title and one-line lead, run bar, filters, then the two columns.

## 3. Run bar

- "Find links" button (primary) with the links icon.
- Beside it (under it at 420), one line each:
  1. What it costs, in `--ink`: "Runs Codex once on 21 memories and notes. Counts toward your Codex
     usage limit."
  2. The last run, in `--ink-2`: "Last run today 9:42". Over the limit it goes on: "Read 200 of 240.
     Older notes were left out."
  3. What was left out because of the engine, in `--ink-2`: "4 memories were left out. Their bots use
     Claude, so Codex doesn't get them." One memory: "1 memory was left out. Its bot uses Claude, so
     Codex doesn't get it." None: no line.
- Running: the button turns into "Finding links…" with three 4 px square dots that step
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

| Type | Items shown | Why line | Under each item | Under the card |
|---|---|---|---|---|
| Conflict, two memories | both | what disagrees, "Keeping one deletes the other." | Keep this one | |
| Duplicate, two memories | both | what they share, "Keeping one deletes the other, and the pin moves to the one you keep." | Keep this one | Edit… |
| Conflict, two notes | both | what disagrees, "Keeping one deletes the other. You see all of it first." | Keep this one… | |
| Duplicate, two notes | both | what they share, "Keeping one deletes the other. You see all of it first." | Keep this one… | Edit… |
| Memory and note, any type | both | what is newer or repeated | memory: Delete memory (danger), Edit…; note: Open note | |
| Stale, two memories | the old one and the newer one | what is newer, "The memory may be out of date." | old one: Delete memory (danger), Edit… | |
| Idea | the draft memory | which items it came from | | Edit…, or Add memory and Edit… (5.2) |

A memory and a note are never merged with each other in v1.

- Card: `--surface`, `--r-box`, padding s3 s4 s4. The picked card has a 1 px `--ink-2` inset ring.
  An Idea card is a draft: no fill, 1 px `--rule` ring.
- Card header: the type (line sample plus word, 600 weight; Conflict in `--err`) and
  "Suggested by Codex" (Idea: "Draft from 2 notes in Study"). × at top right, 32 px,
  `aria-label="Dismiss: conflict"`.
- Each item: Memory (round dot) or Note (square dot) · scope (All chats, the bot avatar and name,
  or Notes · folder) · Pinned · a "from file or web" tag when the source was a file or the web.
  Then the text: a memory in full, a note as its title and first 4 lines. A note longer than what the
  run read says so: "Codex read the first 1,000 of 1,475 characters." Two items sit side by side; one
  column at 420.
- "Keep this one" has the item in its accessible name ("Keep this one: Run the tests before...").
- The pin moves only to a memory without the "from file or web" tag. If the kept one has the tag, the
  why line leaves out the pin, and the Undo line ends with "The pin was not moved."
- After a change the card goes and the undo line shows at the top of the list (section 5.1).
- Dismiss (×) hides the suggestion until the next run. No undo line for dismiss.

### 5.1 Undo

A change is a delete, a merge, an edit or an added memory. Dismiss changes no memory or note, so it
gets no undo line. Memory and note changes share one history.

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
- A note comes back as it was: text, title, category and who sees it. A merge brings back both notes.
- If putting a merge back stops half way, the line says so ("Undo stopped: ... Nobody sees more than
  before.") with Undo again, which goes on from there.
- After a change, focus goes to Undo.
- Mock: `?v=undo` shows the blocked step with the earlier change under it.

### 5.2 Text written by the model

- **Idea card.** "Add memory" (primary) shows only when everyone who would read the new memory can
  already read everything sent in that run (story: "What a click may change"). Otherwise the card has
  "Edit…" only, and its why line ends with "Read the text and choose who reads it before you save."
- **Edit… on two memories, or on an idea,** opens in the card (`?v=mergeedit`, `?v=ideaedit`):
  1. For two memories, both full texts, without buttons.
  2. A field labelled "New text, written by Codex" (idea: "New memory, written by Codex") with the draft.
  3. A menu "Who reads it": bots first, All chats last. The narrowest scope is preselected, never All
     chats. If both memories were for All chats, nothing is preselected and Save is off until the owner
     picks.
  4. One hint. Two memories: what is replaced and what happens to the pin. Idea: "Codex read items that
     not every bot can see. Check that this text is fine for whoever reads it."
  5. Save (primary) and Cancel. Nothing is saved before Save.
- **Whose words.** If the run read a note or a tagged memory, text saved without a change keeps the
  "from file or web" tag, and the hint says so: "If you save Codex's words as they are, the memory is
  marked "from file or web". Change them and it counts as yours." A tagged memory is not pinned
  automatically, so for a pinned pair the hint adds that the pin goes unless the words are changed.

### 5.3 Notes: see it all, then confirm

"Keep this one…" turns the card into a confirm (`?v=noteshort`, `?v=notelong`, `?v=notelongend`).
The text is read from disk at that moment.

- Heading: "Delete "Packing for Berlin"?" Focus starts on Cancel. The view is a `role="group"` labelled
  by the heading and described by the lines under it, so a screen reader hears them first.
- Under it: what happens to the other note (""Berlin packing list" stays as it is, and the same bots
  see it."), then how much Codex read. Short note: "This is the whole note." Long note: "Codex read
  only the first 1,000 characters of this one. Scroll to read all 1,475."
- The note: folder and who sees it on one line, then the **full** text as plain text,
  with hidden characters made visible. If an engine limit applies, the readers line names it ("Trip
  planner sees it, Codex only"). The box scrolls inside, `max-height: min(420px, 55vh)`, and takes keyboard focus. A thin line with "Codex stopped
  reading here" marks the end of the part the run read. Delete is not locked until the end is reached.
- Under the note: links to it, if any ("1 note links to this one. That link stops working."; from 50
  up "50 or more notes link to this one."; when two notes have the same title "Can't count the links to
  this one, because another note has the same title."), and
  "Undo brings it back as it was until you leave this page. After that it is gone."
- Delete note (danger) and Cancel. Only Delete note deletes. Cancel and Escape go back to the card, with
  focus on the button that opened the confirm.
- If who can read either note changed while the view was open, Delete note writes nothing and the view
  shows again with the new readers and the line "Who sees these notes changed. Check again."

"Edit…" on two notes (`?v=notemerge`):

1. Both full texts, each in its own scroll box (240 px), with folder and who sees it.
2. The field "New text for "Berlin packing list"". It starts with the kept note's full text. No text
   from the model is shown for two notes, here or on the card. The kept note is the one fewer bots
   see; if equal, the one changed last.
3. "Who sees it". The kept note keeps its access only if everyone who sees it can also see the other
   note. If not, "Not shared" is preselected and the hint names who is missing: "Default sees "Berlin
   packing list" but not "Packing for Berlin", so the new text starts as not shared." The owner can
   choose its present access instead; the hint then lists who will newly read the other note's text.
4. "Save…" (primary) opens the same confirm (`?v=notemergeask`): "Save the new text and delete "Packing
   for Berlin"?", who sees the result, the full text of the note that goes away, then "Save and delete"
   (danger) and Cancel. Cancel goes back to the form with the typed text kept.

### 5.4 Changed since the run

The check runs when a confirm or an edit form opens, and again right before anything is written. If
either note is not what the run read, nothing is written, and the card says why in a `role="alert"` line:

| What changed | Line |
|---|---|
| The text | **Nothing was deleted.** "Packing for Berlin" changed after Codex read it. Find links again to compare the new text. |
| Folder or who sees it | **Nothing was deleted.** The folder or who sees "Packing for Berlin" changed after Codex read it. Find links again. |
| Another program saved a new file under the name | **Nothing was deleted.** Another program saved "Packing for Berlin" just now. Both versions are in Notes. |
| An unsaved edit on the Notes page | **Nothing was deleted.** "Packing for Berlin" has unsaved changes in Notes. Save or discard them first. |

- The card's buttons become "Open note" under each note. The card stays until × or the next run
  (`?v=changed`). For an unsaved edit the "Keep this one…" buttons stay, so the owner can try again.
- From the edit form the line starts "Nothing was saved or deleted.", the typed text stays, and the
  buttons are "Copy text" and "Close" (`?v=changededit`).
- A card that is already out of date before the owner presses anything is not shown.
- The same line, with "memory" for the title, is used when a memory changed.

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
- Opening a confirm or a form moves focus into it; closing it moves focus back to its button.
- Undo, running, changed and error lines use `status` or `alert` so a screen reader hears them.

## 10. To settle with the story

These differ from `docs/stories/S34-links.md` at 4b063b26. Until they are settled, the story wins on
what is written and who can read it.

1. "Keep both" is left out, because × does the same.
2. Two duplicate notes, one click: this spec treats it like Keep A and Keep B. The kept note's text does
   not change, so nobody can read anything new and its access stays. The story narrows access here too.
   Security has to agree before this is built.
3. After a press on a changed note the card stays with the reason. The story says it is not shown.
4. The story does not say which note "Edit…" keeps, or what to preselect for two All chats memories.
