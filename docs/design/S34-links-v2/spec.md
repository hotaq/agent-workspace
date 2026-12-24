# Links page, the map: how it works

Direction A, chosen by the owner on 2026-12-24. What a card may change and who may read what is in `docs/stories/S34-links.md`,
and that story wins. This file says where things stand on the page, what they say and how they behave.
The mock beside it (`mock/`, made-up data) shows every state named here. The words in `mock/links.js` are the wanted words, except
where `copy/links.ts` already says the same thing: then keep the app's.

- **Part 1** is PR 3 (#375): read, run, the map, dismiss. Nothing changes a memory or a note.
- **Part 2** is PR 4: the buttons that change a memory.

"Suggestion" is a Conflict, Duplicate, Stale or Idea. "Related" is a line with nothing to do.

---

# Part 1

## 1. Where things go

The browser lays out the words, so words never meet. Three pure functions do the rest: `columns`, `apart` and `route` in `mock/map.js`.
Same input, same map; no dependency; they can move to `layout.ts` as they are.

### Columns

| | |
| --- | --- |
| Order | All chats, then bots (each its own group), then notes by category. An idea's draft is in its own group, **"Ideas, not saved"**, last in the middle column |
| 3 columns | when the page's content is 760 px or wider. Ask the pane, not the window: the sidebar changes it |
| 1 column | below that, same order, one group under the other |
| A kind with nothing in it | its column goes to the longest kind only when that one would hold more than 6 items per column; it goes on there with its heading repeated (the repeat is `aria-hidden`). Otherwise there are fewer columns |
| Inside a group | items of a suggestion first. Two that a suggestion joins stand next to each other, and each stands as near as it can to the items its suggestions go to in other groups. Then the items that only a related link joins, in the same way. Then the rest, in the order they were read. **An item never leaves its group**, and the groups keep their order |
| Map width | at most 1080 px, from the left edge of the page |

### Items

| | 3 columns | 1 column |
| --- | --- | --- |
| Gutter left of the words | 84 px | 74 px, and 74 px on the right |
| Widest line of words | 206 px | 420 px |
| Text | 14 px / 1.5, 3 lines, then "…" | same |
| Group heading | 17 px, 2 lines, then "…" | same |
| Between items | 28 px | 28 px |
| Every second item | 14 px further in | no |

- A memory shows its text. A note shows its title only. The full text is in the panel, never only in a tooltip.
- `overflow-wrap: anywhere`, so a long address or a long bot name without spaces breaks.
- Put at most about 240 characters of a memory in the map's DOM; three lines never show more.
- Up to 24 items the columns spread over the height. Above that they start at the top.

### 4, 18 and 200 items

- **Up to 24 items:** every item shows its words.
- **Above 24:** an item the run gave no link is a dot, and its group says "12 more with no links". Every such item is a dot, not some.
- **An item with a link always shows its words**, whatever the total. A run gives at most 30 links, so that is about 65 items at most.
- The page scrolls. There is no screen of groups, no zoom and no second view.
- The dots of one group are one SVG path. They take no focus and have no name; the sentence beside them says the number.
- Measure on layout and on a change of width, never on scroll. Draw one path per link, and one invisible one for the pointer where the line is drawn. No blur filter.

### Which lines are drawn

A **short** line joins two neighbours in one group. Every other line is **long**.

| Long lines of suggestions on the page | At rest |
| --- | --- |
| up to 4 | every line is drawn, with one label on it |
| more than 4 | short lines are drawn. A long one is **a label at both its ends**, under the text, that says where the other end is. Its line shows only while the pair is lit |

- Count each pair of a link once, before any filter. So filtering and dismissing never change what is drawn.
- Words of a label at an end: "**Conflict** with Study helper", "**Duplicate** with Notes · Work", "**Stale** newer in Notes · Work" on the old one and
  "**Stale** older in All chats" on the new one, "**Idea** used in a draft" and "**Idea** from 5 items" on the draft.
- **Both ends in the same place:** the place says nothing then, so the label says which item. "**Duplicate** with “Keep answers short. Skip the…”", "**Conflict** with “…”",
  "**Stale** newer: “…”" on the old one and "**Stale** older: “…”" on the new one. The same place means the same **heading**, so also two bots with one name.
  A memory gives the start of its text, a note its title: the first 28 characters, no space at the end, then "…" when there is more. Count whole characters
  with `Intl.Segmenter("th", { granularity: "grapheme" })`, so a Thai vowel or tone mark never parts from its letter. The same text always gives the same words.
  The quoted words are in the font of the item (`--font-text`), the rest of the label in `--font-ui`.
  Two texts with the same start read alike here; lighting the pair shows which.
- **Neither the type nor the place is ever cut**, only the text of an item. A long one goes on to the next line, 18 px more for each. The "·" stays with the words beside it.
- One link whose label finds no free place on its line gets labels at both ends too, also when there are 4 or fewer.
- Related lines: drawn in 3 columns with no filter on. In 1 column, or with a filter on, not at all. **One that would touch a label is not drawn at rest either**; it shows while one of its items is lit.
  The sentence under the map says "3 related links need no action." and counts all of them, drawn or not.

**Suggestions first.** A related link asks for nothing, so it never takes a place that a suggestion can use. In this order, and `route` keeps it whatever order the links come in:

1. The order inside a group comes from suggestions alone. A related link orders only the items that no suggestion touches.
2. Suggestions take their way through a column and their lane first. Their lanes are centred in the gutter as if there were no related line.
3. Their labels are placed. Only words, other labels and the lines of **other suggestions** are in the way.
4. Related lines take the lanes that are left, at least 12 px inside the gutter. One that comes within 4 px of a label is hidden at rest.

So a related link never costs a suggestion its line. It can still move one by a few px, because it changes the order of the items below.
`same=1` is the case from the first real run: 14 items, 6 suggestions, 2 related. `same=2` is three memories of one group that all disagree, so two of its links need labels at their ends.

### Lines

- A line leaves an item right after its first line of words, or left of its mark. It bends only in a gutter.
- To pass a column it goes level through the free band between two items, 7 px from words and from the next line.
  **No line passes behind words**, not even words with a background: a line that vanishes and comes back reads as two lines.
- Lines side by side are 12 px apart, up to 8 lanes. The shortest is nearest the words, so loops lie inside each other.
- In 1 column, a line inside a group goes round the left, a line between two groups round the right.

| Type | Line | Word |
| --- | --- | --- |
| Conflict | red, dashes 6 4, 2 px | Conflict |
| Duplicate | thick, 4 px | Duplicate |
| Stale | round dots, 2.5 px | Stale |
| Idea | thin, long dashes 12 5 | Idea |
| Related | thin, plain, dim | none |

### Labels

- On a line: one label, at the middle of the longest upright part or as near to it as is free. 24 px high, target 32 px, 44 px for touch.
- **It never covers words, another label or another line.** For the line of another suggestion the label moves; a related line is the one that goes. It may stand partly out of the gutter, in the free band between two items.
- Labels never touch: 32 px between middles, 46 px when the window is 640 px or less. Labels at an end have a row each: 32 px, 44 px when the window is 640 px or less, and 18 px more for each further line.
- Pressing a label, at either end, or its line opens the suggestion.

### Lighting one pair

What is lit keeps its line, its labels and its texts at full strength. The rest steps back: lines to 15%, words, marks and labels to 30%.
Group headings stay as they are. A label that steps back keeps its background, so its line does not run through its word.

| With | On a label or a line | On an item that has a link |
| --- | --- | --- |
| Mouse | pointing lights that pair, a press opens it | pointing lights all its links |
| Keyboard | focus lights that pair, Enter opens it | focus lights all its links |
| Touch | a tap opens it: the panel has both full texts and the line | a tap lights all its links and they stay lit. A second tap, or a tap on empty space, puts them out |

- Pointer first, then focus, then the pressed item.
- A line is 14 px wide for the pointer. One that is not drawn at rest can't be pointed at.
- An idea lights its draft and every item it came from. Lighting never moves anything and never scrolls.
- `n=200&focus=z11` is a label in focus, `n=18&lit=a3` a pressed item.

### What stays put

Filtering, dismissing, lighting, opening and closing **never move an item, a line or a label**. Filtered out means quiet (`--ink-2`), not gone, and it never turns
into a dot. "No links" is said only of items the run gave no link. A dismissed idea's draft leaves its place empty until the page is
opened again.

## 2. States

The line beside the button ("Runs Codex once on 18 memories and notes…") always comes from the **latest read**, never from the last run.

| State | Page | `mock` |
| --- | --- | --- |
| Never run | "No suggestions yet" and what the button does. The items are on the map, no lines, no filters | `s=never` |
| Fewer than 4 items | "Needs at least 4 items" and "You have 2 memories and 1 note." Button off. "Too few items to link" | `s=few&n=3` |
| Fell below 4 while the page is open | same line with the **new** numbers. Links whose items are still there stay | `s=fewnow` |
| … and the press was refused | "Links didn’t start." "Needs at least 4 items." The page reads the list again at once | `s=fewnow&pressed=1` |
| Running | "Finding links… Codex is reading 18 items." "Usually under a minute. You can leave this page." and **Cancel** in place of Find links. Every item is a dot | `s=running` |
| Cancelled | the map from before, as it was. Focus on Find links. Screen readers hear "Stopped. Nothing was changed." | |
| No links | "No links found" | `s=none` |
| Only related links | "Nothing to review", the related lines stay | `s=review` |
| All dismissed | "No suggestions left" | `s=dismissed` |
| **All suggestions gone because items changed** | "Your items changed" and "…Click Find links again." Never "No links found" | `s=changed` |
| Some gone because items changed | the rest of the map, and under it "2 suggestions are gone because their items changed or were deleted after the last run." | `s=dropped` |
| Run failed, older map | "Codex didn’t finish." with the reason, "Nothing was changed. The suggestions below are from the last run." and **Try again** | `s=error` |
| Run failed, no older map | the same without the last sentence | `s=errorfirst` |
| Codex missing or not signed in | "Links needs Codex." and what to do | `s=codex` |
| Left out, other engine | under the cost line: "2 memories were left out. Their bots use Claude, so Codex doesn’t get them." | `s=left` |
| More than 200 | "Read 200 of 230. The rest were left out." | `s=over&n=200` |
| Never read | "Couldn’t read your memories and notes." and Try again. No map, no Find links | `s=unread` |
| **Read again failed, older map** | "Couldn’t read your memories and notes again." "This map may be out of date. Nothing was changed." and Try again. The map stays and can be used | `s=reread` |
| Filters leave nothing | "No suggestions match these filters." and **Clear filters**. Nothing about items without links | `tab=idea&bot=rev` |

- One message at a time, above the map. The order when two fit: never read, running, run failed, read again failed, items changed, all dismissed, filters.
- After a failed run, "Try again" **takes the place of** "Find links": two buttons that do the same thing are one too many.
- After a failed re-read, "Try again" reads again and "Find links" stays: they do different things.
- "Changed" needs a number from Rust: how many suggestions (not related) were dropped because an item changed. `items.length < read`
  is not enough: a run that found nothing would say "Your items changed" as soon as one unrelated note is edited, and the "2 suggestions
  are gone" line can't be written.

## 3. Close is not dismiss

An open panel over a map makes × mean "close". Here it would throw the suggestion away. So **there is no × on this panel**.

| Does | Words | Where | Also |
| --- | --- | --- | --- |
| Closes, keeps the suggestion | **Back to map** with a back arrow | top left | Esc, and a click outside |
| Throws the suggestion away, keeps both texts | **Dismiss, keep both** (an idea: **Dismiss idea**) | bottom right, the last button | nothing else does this |

- They are at opposite corners, so a hand that goes to one is not near the other.
- After a dismiss a line at the bottom says "Dismissed. Both are kept." (an idea: "Dismissed the idea. Nothing was saved.") with **Undo**.
  It writes nothing to disk. Undo puts the label back in its place.
- Header "Close Links" still closes the page. It is outside the panel.

### The panel

- From top to bottom: Back to map; type and "Suggested by Codex"; the reason; the two full texts side by side with the line between them; the last row.
- Above each text: Memory or Note, who reads it, Pinned, "from file or web". A note has "Open note".
- An idea: the draft first ("New memory · Not saved"), then "Draft from 2 items" with each full text.
- 3 columns: over its line, inside what is on screen, up to 720 px wide. Longer than the screen: the page scrolls, the panel does not.
- Window of 640 px or less: a sheet from the bottom, at most 82% of the height, scrolls inside, Back to map stays at its top. The map behind is dimmed by one flat colour.
- Changing a filter or starting a run closes it.

## 4. Keyboard, screen readers, motion

- **Tab order:** Find links, the types, Bot, Scope, then the suggestions from left to right and top to bottom. Then the items that have a link, group by group. An item without a link takes no focus.
- **In the page's order the suggestions come before the groups**, as a list named "Suggestions", so nobody goes through 200 items to reach the first one.
- **Names:** a label is "Conflict: *first text* and *second text*". An idea is "Idea: *draft*". Lines and marks are hidden from screen readers.
- **Two labels of one suggestion are one stop.** The second is `tabindex="-1"` and `aria-hidden`. Focus comes back to the end that was used.
- **An item with a link** is a toggle button (`aria-pressed`) named by its text and described by its types, "Conflict, Related". Lighting is not announced; the names of the labels already say which two belong together.
- **Groups** are a heading and a list, so VoiceOver can jump between them and says how many items there are.
- **Opening** moves focus to the panel, a group named by its type. Everything behind it is `inert`; on a phone the bar above too.
- **Closing** moves focus back to the label it came from. **Dismiss** moves it to Undo, Undo to the label.
- **Esc** closes the panel first, then the page.
- **One status line** stays in the page for good and says: the run started, how many suggestions, stopped, undone, and the number left after a filter. Errors are alerts.
- **Focus ring:** the app's, on every control.
- **Reduced motion:** the panel appears at once, the dots stand still, nothing fades, also when a pair is lit. Otherwise the two texts travel from the map to the panel in 0.3 s and the dots pulse while a run reads.
- **Text at 200%:** the pane gets narrower in letters, falls to 1 column and nothing is cut but by the 3-line rule.

## 5. What #375 does differently now (e6e07497)

Read from the code and from five gallery pictures, not from the running app. "Now" is what the Lead's task or the story asks of PR 3.

| | e6e07497 | Wanted | |
| --- | --- | --- | --- |
| 1 | × at the panel's top right dismisses | Back to map, and Dismiss in words (section 3), with Undo | now |
| 2 | a line from All chats to Notes runs behind the middle column's words; at 200 items the lines on the right can't be told apart | `columns`, `apart` and `route` in `mock/map.js` | now |
| 3 | a failed re-read with a map on screen says nothing | the "read again failed" message | now |
| 4 | above 24 items all of them show words | dots for items without a link | now |
| 5 | "Your items changed" also after a run that had no suggestion | the number from Rust | now |
| 6 | labels come after all items for a screen reader | before them; the map behind the panel `inert` | now |
| 7 | "Find links" and "Try again" side by side after a failed run | only Try again | now |
| 8 | a filter takes items off the map | they stay and go quiet | now, or the map jumps |
| 9 | no way out of "No suggestions match these filters." | Clear filters | after |
| 10 | items in the order they were read | items with a link first, linked ones side by side | with 2 |
| 11 | 3 columns from 640 px | from 760 px; at 640 px the words are about 130 px wide | with 2 |
| 12 | a line starts at the right edge of the words' box, so there is a gap after a short first line | right after the first line of words | with 2 |
| 13 | the panel's soft edge darkens the type filters above it | the bar stays above the soft edge, or the panel starts lower | now |
| 14 | the draft's group is called "Draft" | "Ideas, not saved" | after |
| 15 | an item can't be used to find its pair | "Lighting one pair" in section 1, for mouse, keyboard and touch | now |

Fine as it is: 3 lines of text, "Your items changed" and its sentence, the current numbers beside Find links, the marks, the line patterns.

### After #375 was merged (d2ff1eda), for PR 4

Seen in the first real run: a Duplicate inside All chats had no line, two related lines stood in its place, and both its labels said "Duplicate with All chats".

| | `layout.ts`, `LinksLook.tsx`, `copy/links.ts` | Wanted |
| --- | --- | --- |
| 16 | `route` counts related lines when it looks for a label's place, so the label found none | only the lines of other suggestions (`others`, in `mock/map.js`) |
| 17 | `arrange` lets a related link order items like a suggestion does; listed first, it parts two items of a suggestion | `tier` in `arrange` |
| 18 | lanes go by length alone | suggestions first, then length |
| 19 | a related line is always drawn | `hide` from `route` when it touches a label; `Drawn.paths` has the field already |
| 20 | the label at an end always names the group | names the item when both headings are the same: `where` and `start` in `mock/links.js`, two more words in `copy/links.ts` (`newer: “…”`, `older: “…”`) |

---

# Part 2

## 6. Buttons on a card

Which button a card has comes from Rust. The page draws what it gets and adds none.

| Card | Beside a text | Last row |
| --- | --- | --- |
| Conflict, same readers | Keep this one, on both | Dismiss, keep both |
| Duplicate, same readers | Keep this one, on both | Edit…, Dismiss, keep both |
| Stale, two memories | Delete memory and Edit…, on the old one | Dismiss, keep both |
| Memory beside a note | Delete memory and Edit… on the memory, Open note on the note | Dismiss, keep both |
| Idea | Edit…; Add memory only when Rust offers it, with who will read it | Dismiss idea |

- A button that changes something stands under the text it is about. Pointing at it or focusing it shows **"Will be kept"** or
  **"Will be deleted"** beside each text's buttons, and strikes the one that goes. Words first, the strike is an extra.
- Every button's full name has its text: "Keep this one: *text*".
- Quiet soft fill, no outline, no filled primary button. Only the second press that deletes is red text.

## 7. Edit…

`open=test&step=edit` (two go), `open=node&step=edit` (one goes), `open=plan&step=edit` (nothing goes).

1. **"Will be deleted"**: the full text of every memory that goes, with who reads it, Pinned and its tag. Not cut, not folded.
2. **"Will be saved"**: the text field. It starts with the draft, or with the old text when there is no draft.
3. **"Who reads it"**: All chats, or one bot.
4. Lines that follow the typing, in one polite live region:

| When | Line |
| --- | --- |
| Codex's text, not changed, and the run sent a note or a tagged memory | "This is Codex’s text. It may hold text from a note, a file or the web, so it is saved with the tag “from file or web”." True in both cases: say nothing of what the run read |
| Codex's text, not changed, otherwise | "This is Codex’s text, saved as a suggested memory." |
| Same text as a memory that goes, tagged | "Same text as the old memory, so it keeps its “from file or web” tag." |
| Anything else | "You changed the text, so it is saved as yours, without a “from file or web” tag." |
| More people read it than before | "Every chat will read this, not only Study helper." |
| Fewer | "Only Study helper will read this. All other chats lose it." |
| A pinned one goes | "The pin moves to it." or "The pin does not move to it." |

- **Who reads it, at the start:** the card's bot when one of its memories is that bot's. Otherwise "Choose…", with "Choose who reads it to save." and Save off.
  "Not shared" is only for notes (PR 6).
- The button says what it does: "Save and delete 2 memories", "Save and delete 1 memory", or "Save" when nothing goes. No second question after it.
- Focus starts in the text field. A field's label is always on screen. Enter makes a new line; it never saves.
- Cancel or Esc with changed text asks in place: "Discard your text?" **Keep editing** (focus) and **Discard**. A click outside does nothing.
- If the save fails or the card changed, the typed text stays in the field and the reason is above it.
- Long texts, also a note's in PR 6: the two sides are columns that grow; the page scrolls (a phone: the sheet), Save is after everything that goes.

## 8. The second press

Same frame for both: a question as the heading, one or two sentences, **both full texts** under "Will be deleted" and "Will be kept",
then "You can undo this until you leave this page.", **Cancel** and **Delete memory**. Focus starts on Cancel. Esc is Cancel. A click outside does nothing.

**A. The one that stays is tagged** (`open=exam&step=ask`)
"Delete this memory and keep the one from a file or web?" "The one you keep may hold text somebody else wrote. It keeps its “from
file or web” tag." When the one that goes is pinned: "The pin does not move to it."

**B. A memory beside a note that not everybody can read** (`open=train&beside=1&step=ask`)
"Delete this memory? Not everyone who reads it can read the note."

| Rust says | Sentence | `loses=` |
| --- | --- | --- |
| Bots | "Code review and Trip planner can read this memory but not the note. They lose this text." One: "It loses this text." | `names` |
| A limit on the note | "The note is limited to some engines or chats. Others that read this memory lose this text." | `limited` |
| Both | both sentences | `both` |
| It could not be checked | "Thoth couldn’t check who can read the note. Some bots may lose this text." | `unknown` |

Name every bot, however many. Never "and 3 more".

**The list changed while waiting** (`moved=shown`): nothing is deleted, the question stays open with the **new** sentence, and above the
texts an alert says "Who can read the note changed while you were deciding. Nothing was deleted. Read the new list." Focus goes back to
Cancel, so a second quick press of the same key can't delete. This repeats each time the list changes
and somebody still loses the text. **If nobody loses it any more, it is deleted at once**: the question would no longer be true.

## 9. All chats beside one bot

`open=cross&cross=…`. The All chats memory is on the left, or the old one when the card is Stale.

| Card | Buttons | Sentence in the last row |
| --- | --- | --- |
| Conflict (`con`) | the bot's: Delete memory. All chats: Open memory | "Every chat reads the All chats memory, so this card can’t delete it. Change it on the Memory page." |
| Duplicate (`dup`) | the bot's: Delete memory | "Code review also reads the All chats memory, so it still has this." |
| Stale, the bot's is old (`old`) | the bot's: Delete memory, Edit… | "The memory may be out of date." |
| Stale, All chats is old (`new`) | All chats: Open memory | "Every chat reads the old memory, so this card can’t delete it. Change it on the Memory page." |
| Only the All chats one is tagged (`web`) | All chats: Open memory | "The All chats memory is from a file or the web, so this card deletes neither. Check it on the Memory page." |

Never "Keep this one" here. Open memory goes to that item on the Memory page.

## 10. After a press

**One line at the bottom of the page**, always in view, over the page and not pushing the map. It says what happened, and has Undo.

| After | Line |
| --- | --- |
| Keep, Delete | "Deleted a memory: “…”" or "Deleted a stale memory: “…”". When a pin was lost: "It was pinned. The pin did not move." |
| Edit… | "Merged two memories: “…”" or "Edited a memory: “…”" |
| Add | "Added a memory: “…”" |
| Undo | the line goes. If there is an earlier change its line comes back with its own Undo |

- The memory's text is cut at 3 lines here; the panel had it in full. A reason why Undo can't be done is never cut.
- Focus goes to Undo, then after Undo to the card's label. The line stays until the next press or until the page is left.
- What was deleted leaves the map; its place stays empty until the page is opened again.

**Undo can't be done** (`after=edited`, `deleted`, `back`, `full`, `bot`)

| Why | Words | Undo stays |
| --- | --- | --- |
| Edited since | "Can’t undo: that memory was edited since then. Nothing was changed, your edit stays." | no |
| Deleted since | "Can’t undo: that memory was deleted since then. Nothing was changed." | no |
| Already back | "Can’t undo: the deleted memory is back already. Nothing was changed." | no |
| No room | "Couldn’t undo: All chats has no room. Nothing was changed. Make room on the Memory page, then press Undo again." | yes |
| The deleted memory was a bot's, and that bot was deleted | "Can’t undo: the bot this memory belonged to was deleted. Nothing was changed." | no |

- **Only the new memory was the deleted bot's:** Undo works as always. Edit… replaced an All chats memory and saved the new one for a bot, then that bot was deleted.
  Every memory the press took away comes back, the suggestion comes back, and the line goes. No extra words: the new one went with its bot, as Undo would have taken it.
- Undo brings back everything or nothing. There is no "undone in part".
- **No Undo for that change**, in every row that says "no": what can't come back now never will. When there is an earlier change, the same line goes on with it:
  "Before that: deleted a memory: “…”", and Undo stands beside that sentence (`after=bot&earlier=1`).

**The card's memory changed before the press** (`step=lost`): nothing is written. The panel stays open, its change buttons go, and an alert
says "This memory was edited after the run: “…”. Nothing was changed. Find links again to compare the new text." (or "deleted").
Back to map closes it, and it leaves the map then.

---

# Where the story differs

The story's rules are not changed here. The Lead decided 1 to 4 on 2026-12-24: 1 to 3 as written here, and Dev changes the story; 4, Dev adds the number in #375.
5 follows from the Lead's decision on Undo, and is for Dev to put in the story and in Rust before PR 4 shows it.

1. The story says "× dismisses a card". Wanted: "'Dismiss, keep both' dismisses a card and keeps both items. 'Back to map' closes it and
   keeps the suggestion. There is no ×, because on an open panel it reads as close."
2. The story says "Older notes were left out." The app says "The rest were left out." The app's is right, as memories can be over the limit too. Keep the app's.
3. "The owner picks the scope, starting at the narrowest" is read as: the card's own bot is chosen at the start; with no bot on the card nothing is.
4. Rust gives no number of dropped suggestions yet (section 2).
5. **New.** Edit… of an All chats memory, saved for a bot that is deleted afterwards: Undo is to bring the old memory back (section 10). Rust on main refuses it:
   it looks for the new memory, finds none, and says "that memory was deleted since then". A new memory that went with its deleted bot has to count as taken away already.
   The story's "A step of a bot that was deleted can never be undone" then holds only when a memory that has to come back was that bot's.

# Not checked

VoiceOver itself, and anything in the built app. The mock is checked in WebKit by `mock/check.mjs`.
