# S34 Links between memories and notes (exploration mock)

Design exploration only. No app code. Sample data only: the bots, memories and notes in the mock are made up.

Open `index.html?v=<view>` from a checkout so `web/src/styles/tokens.css` and `app.css` load. Shots were taken at 1200 and 420 wide (all mock, none from the real app).

## The idea

Codex (or Claude, whichever engine the owner picked) reads memories and notes and suggests links between them:

| Link | What it means | What the owner can do | Line on the map |
|---|---|---|---|
| Related | belong together | open either item | thin solid |
| Duplicate | say the same thing | Keep this one (keeps one text, deletes the other) or Edit… (both texts on screen) | thick solid |
| Conflict | disagree | Keep this one | red dashed (the only red) |
| Stale | a newer item makes this one out of date | Delete memory or Edit…; a note is only opened | dotted |
| Idea | a draft built from a group of items | Edit…; Add memory only when every reader can already read what was sent | thin dashed, hollow node |

Rules the mock follows:

- **The model suggests, the owner decides.** Links show at once, labelled "Suggested by Codex". Nothing changes until a click, and every change gets an Undo line. Undo steps back one change at a time until the owner leaves the page.
- **Each suggestion is a card** with both items (type, bot avatar or scope, pinned, "from file or web"), one sentence of why, and few quiet buttons. A button for one item sits under that item. × dismisses the card.
- **A note is never deleted from the card alone.** The owner sees its full text and confirms.
- **Find links** says what it costs ("Runs Codex once on 21 memories and notes. Counts toward your Codex usage limit."), when it last ran, and how many memories were left out because their bot uses the other engine. Filters: Bot, Scope (memory, notes, both), and type tabs with counts.
- **Only items a single chat could read are linked**, on cards and on the map. The mock throws an error if a sample pair breaks this.
- **Line types differ by pattern and by word**, not only by colour.
- **Entry point:** a Links icon in the sidebar's bottom bar, next to Memory and Notes.

## Three directions

| | A. Force graph | B. Cards with a small map (pick) | C. Related panel per item |
|---|---|---|---|
| View | `?v=a` | `?v=b`, `?v=bmap` (420) | `?v=c` |
| Overview of everything | ✓ | ✓ | — |
| Every suggestion readable and actionable in place | — | ✓ | ✓ |
| Works at 200+ items | — | ✓ | ✓ |
| Works at 420 px | — | ✓ | ✓ |
| Shows ideas across items | ✓ | ✓ | — |

**A. Force graph.** The map is the page; picking a node opens its suggestions in a side panel (a panel under the map at 420). Good for seeing shape, but every action needs a pick first, labels collide, and at 200+ items or 420 px it becomes a picture you cannot act on.

**B. Cards with a small map. Owner's pick (2026-12-22); build spec in `../spec.md`.** The suggestion list is the page: conflicts first, then duplicates, stale and ideas. Each card has the text and the action. The small map beside it shows where the picked card's items sit (lit) while everything else dims. At 420 the map is a second tab. Why: the owner's job here is deciding, and deciding needs words and buttons; the map is context, not the control. It also scales: the large state groups the map into clusters and caps the list.

**C. Related panel per item.** No graph. Each memory or note gets an "N related" button that opens its links in place. Cheapest to build and fits where the owner already is, but it has no overview and cannot show ideas built from several items. Good as a second entry point after B ships: the same cards, scoped to one item.

## States

| View | What it shows |
|---|---|
| `b` | results; one undo line after a delete; the conflict card is picked and lit on the map |
| `undo` | an undo that was blocked because the memory was edited later: the reason, then the earlier change with its own Undo |
| `merge` | two duplicate memories: Keep this one under each, Edit… for a new text |
| `mergeedit` | Edit… opened: both texts, the draft in a field, who reads it, Save / Cancel |
| `idea`, `ideaedit` | an idea that may not be saved with one click, and its form |
| `note` | two duplicate notes: Keep this one… under each, Edit… |
| `noteshort` | the confirm before a note goes away, short note |
| `notelong`, `notelongend` | the same with a 1,475 character note, at the top and scrolled to where Codex stopped reading |
| `notemerge`, `notemergeask` | Edit… on two notes (no text from the model), and the confirm after Save… |
| `changed` | the note changed after the run: nothing was deleted, and why |
| `changededit` | the same while editing: the typed text stays and can be copied |
| `empty` | fewer than 4 items: Find links disabled with the reason |
| `running` | "Finding links…" with stepping dots, Cancel, the map without lines |
| `none` | the run found nothing; nothing changed |
| `error` | the run timed out; nothing changed; last run's suggestions stay, marked as such; Try again |
| `large` | 240 items: the map groups into clusters sized by count, unlinked items hidden with a count; each list section shows the first few with "Show N more" |

Checks on the shots: no horizontal overflow, no button under 32 px, the stepping dots stand still under reduced motion.

## Where the ideas come from (memorabl.es/explore/interface)

We took one idea from each item, wrote our own version with Thoth tokens, and copied no artwork, code, or layout. Each row is also logged in `docs/ideas.md`.

| Item on memorabl.es | What it is | What we take | What we change | Used in |
|---|---|---|---|---|
| Everything Connects Posters (Lorenzo Cabra) | posters of signals, nodes and edges with data labels | small rounded labels sitting on the lines | Thoth greys; red only for conflict; no poster palette | A, B map |
| AI Day Planner (Noman Ijaz) | AI suggests a plan in a sheet, with an undo | suggestion applied by one click, then an undo line | one card per suggestion; undo steps back one change at a time; no sheet on desktop | B, C |
| Stack Overflow Thinking Indicator (Koto) | quiet chip with stepping dots | stepping, not spinning, while waiting | three square dots inside the Find links button; opacity only; still under reduced motion | running |
| Spatial / Planar Exploration (Royden) | a sphere flattens into overlapping groups | groups shown as overlapping circles | no morph and no 3D; static circles sized by item count | large |
| Agentic Toasts (Phil Pitus) | agent alerts with a Retry | the failure says what happened and offers Retry | inline above the filters, not a toast; old results stay | error |
| none fit | | | | C panel |
