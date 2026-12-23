# Memory, made simple: direction A, one list (owner pick, 2026-12-23)

Status: final, round 3. Written against `main` 4d0a3208 plus #350 at d5768ecf (`memory_folders`, and `memory_unsafe` without a path). No other Rust change, no new dependency.

Round 2 (same day) puts in Security’s requirements A1 to A6 and B1 to B12 as the Lead settled them: new words about trust, a read-only Check panel, and the memories of every folder. Changed shots: `check`, `partly` and every shot with a row that waits for a check. New shots: `checkpin`, `checklong`, `folders`, `folderpick`.

Round 3 (same day): the page starts at the left instead of the middle (owner), and says how many folders are not shown (Security I86 and I87). Only `folders`, `partly` and `hidden` are drawn again, plus `folders-1600`, `settings-left-1200` and `newbot-left-1200`. **Every other shot still shows the old centred column and indented rows. Where a shot and this text differ, the text is right.**

The owner found the Memory page too hard: tabs, a ⋯ menu, a byte meter, tags and four kinds of confirm. This page replaces it with one list, grouped by who uses each memory. One click on a memory opens everything you can do with it.

**All pictures are mock**: the real app shell with a drawn page and sample data. They are in `shots/<state>-1200.png` and `shots/<state>-420.png`. A tall state is shown in a tall window so the whole page is visible. Two things are only approximate: the sidebar in `unsafe` (the app shows its own notice there) and the headings inside the `preview` text (they come from Rust). The merge still needs pictures from the real app.

Keep the words about trust together in `strings.ts`. Security agreed to them; don’t change one without asking.

## The page

Top to bottom, in one column at the left and the same header as today:

1. Title "What your bots remember", with "Add a memory" on the right (`.act.quiet`).
2. Lead: "Tell a bot “remember that…” in any chat and it shows up here. Click a memory to change or delete it."
3. The groups. Each is a heading and a list.
4. "New chats use your changes. Chats already open don’t."
5. "Show what a new chat reads", closed.

### Where it starts

- The column starts where the chat starts: `--side` (16 px) from the pane’s left edge. It is at most `--column` (680 px) wide. In a wide window the empty room is on the right (`folders-1600`).
- "Add a memory" stays at the right edge of the column, not of the window.
- Title, lead, headings, memories, notes and lines between rows all start at that same edge. A bot’s avatar or a folder icon starts there too, before its heading.
- **This is one rule for every page with `.mem .col`:** Memory, Settings, New bot and a bot’s settings. It replaces the earlier rule that they sit in the middle. The note editor (`.nv .in`) does not change.

In `app.css`:

```css
.mem .col { max-width: var(--column); } /* Memory, Settings, New bot and bot settings start at the left like the chat, --side in; spare width stays on the right (owner, 2026-12-23) */
```

- `.settings .srv` has 8 px of left padding, so server names sit to the right of the page’s title. Make it 0 (`settings-left-1200`). The rows have no hover fill, so nothing else changes.
- The test "1600 px: the New bot page (like Memory and Settings) stays a 680 px column in the middle" in `e2e/chats.e2e.ts` holds the old rule. Change it to: 680 px wide, 16 px from the pane’s left edge.

### Groups

| Order | Heading (one memory / more) | Scope sent to Rust |
|---|---|---|
| 1 | "Every bot uses this" / "Every bot uses these" | `folder: null` |
| 2 | avatar + "Only Code reviewer uses this" / "…these", bots in sidebar order | `bot: <id>` |
| 3 | folder icon + "Any bot in the demo-app folder uses this" / "…these", for every folder that has memories | `folder: <path>` |

- A group with no memories is not drawn. The one exception is "Opened from a bot’s settings" below.
- Default is not a group: its memories are the ones every bot uses.
- Bots come from `bot_list`, never from the files on disk. A bot that is being deleted has no group and is not asked for.
- Folders come from `memory_folders`, plus the folder the page was opened with (once, if it is in both). That one is first, the rest by name (`localeCompare`).
- Inside a group: pinned first, then the owner’s, then the ones a bot saved, the ones that wait for a check last. Keep the order Rust returns inside each part.
- `memory_list` and `memory_model_list` stay two stores. The page joins them in one group. A row’s key is scope + store + id, never the id alone, and every write names that one scope.

### Folder names

Show the folder’s own name (`baseName`), never a path, not in a tooltip either.

- **Same name twice:** both add the folder above: "Any bot in the site folder in client-a uses this" and "Any bot in the site folder in client-b uses this" (`folders`).
- **Still the same:** both add one more: "the site folder in web in client-a". Stop as soon as they differ.
- Compare all folders on the page, also the one it was opened with. The Add choice uses the same names.

### A row

The whole row is one `<button>`. It shows the full text (it wraps, it is never cut) and at most:

- a small pin at the end, when the memory is read first
- the line "Saved after reading a file or web page. Not checked yet." and the word "Check", when Rust marks it `outside`

"Check" looks like a small button but is a `<span>` inside the row’s button, so there is one tab stop per memory. There is no hover-only control, no ⋯, no Trust button in a row and no "Trust all".

The text starts at the column’s edge, in line with the title. Only the hover and focus fill is wider: 8 px out on both sides (`margin-inline: calc(-1 * var(--s2))` with `padding-inline: var(--s2)`). `--side` is 16 px, so the fill stays inside the pane at 420 px. Pin and Check end at the column’s right edge, in line with Add. The lines "Nothing yet." and "Couldn’t load everything here." have no fill and no indent.

## Words and states

| State | Shot | When | What shows |
|---|---|---|---|
| Normal | `normal` | loaded | the page above |
| Loading | `loading` | until the bots, the folders and every list have answered | title and "Loading memories…". No Add, no skeleton |
| Memory is off | `unsafe` | `listing.unsafe` is set, or any call returns `bot_unsafe` | `B.unsafe` + "The file is bots.json. No memories were deleted." + Try again. No list and no Add |
| Can’t load | `failed` | every list failed | "Couldn’t load your memories." + Try again |
| One group can’t load | `partly` | one of its two lists failed | the other groups as normal. In this group: whatever did load, then "Couldn’t load everything here." + Try again |
| Some folders can’t be read | `partly` | `unreadable` is over 0, `failed` is not empty, or `memory_folders` failed | after the last group: "Some folder memories couldn’t be read." + Try again |
| Some folders are not shown | `hidden` | `hidden` is over 0 | small quiet text after the last group (after the line above, if both show). One: "Memories for 1 folder are saved but not shown. The folder may have been moved or deleted." More: "Memories for 2 folders are saved but not shown. The folders may have been moved or deleted." No button |
| Nothing yet | `empty` | every list answered, all empty, `unreadable` and `hidden` are 0 and `failed` is empty | "Nothing yet. Tell any bot what to remember, in your own words, and it shows up here." An example message, then Add a memory |
| Change | `edit` | a row was clicked | the panel, see below |
| Check | `check`, `checklong` | a row that waits for a check was clicked | the read-only panel. `checklong` is the longest text, 500 characters |
| Check, already pinned | `checkpin` | the same, and it is read first | the same panel, one more sentence, and the switch |
| Add | `add`, `picker` | Add a memory was clicked | the panel under the lead |
| Not saved | `savefail` | a write failed | the panel stays open, the text stays, one red line under the field |
| Confirm delete | `delete` | Delete on a memory a bot saved | "Delete this memory? It can’t be undone." Cancel and Delete |
| Deleted | `deleted` | the owner’s own memory was deleted | "Memory deleted." + Undo in its place |
| Almost full | `full` | see below | one line under the group |
| From a bot with nothing | `botempty` | opened from that bot’s settings | its group with "Nothing yet." |
| Several folders | `folders`, `folderpick` | more than one folder has memories | one group each; the Add choice lists them all |
| Ten bots | `bots10` | | the same page |
| What a new chat reads | `preview` | opened | the text from `memory_preview` |

**File names.** The unsafe state may name the file (`refusedFile(listing)`, or the `path` of `bot_unsafe`, which is a name only). The `path` of `memory_unsafe` is a coded name that helps nobody (with #350 it is no longer a full path): don’t show it. The group’s heading says what is broken.

**`unreadable` is a count of files, not of folders**, so the sentence has no number.

**One store that can’t be listed** (`failed`) never hides the folders of the other. The sentence doesn’t say which store it was: the owner sees one list and can do nothing different about it.

**`hidden` is a count and nothing more.** Never show or log a name or a path for these folders. The same words cover a folder that is gone and one past the 100 that Rust names, so they say "may".

**If no memory can be shown but some folders are hidden or can’t be read**, show those lines in place of "Nothing yet". Add stays.

**Never say "Nothing yet" when a list failed.** Today a failed `memory_model_list` is swallowed; on this page it must reach the `partly` state.

**A folder that is refused** (`folder_refused`) is the `partly` state too, with "Couldn’t open the demo-app folder." in place of the sentence.

**A bot that is gone** (`memory_not_allowed` while loading): ask for the bot list again and draw from that. Never an empty group. Don’t use the chat’s words for this error; they are about something else.

**Try again** in `unsafe` reloads the bot list and then the memories. In `partly` it asks for that group’s two lists only, or for the folders again.

### Almost full

Remove the meter and the bytes. Show the line when a store of the group reaches 90% of `limit`, or when bots saved 18 of the 20 memories a group may hold:

- the owner’s store: "Almost full. Delete one you added to make room."
- the bots’ store: "Almost full. Delete one a bot saved to make room."

They are two stores with separate limits, so "delete one" alone could be wrong advice. If both are nearly full, show both lines. There is no early warning for the limit of 10 memories that wait for a check; the chat already says when a save is refused.

## The panel (Change, Check and Add)

The panel takes the row’s place in the list. Add opens under the lead (in the empty state: in place of the example) and hides the Add button while it is open. The title row keeps its height, so nothing jumps. **Only one panel is open at a time.**

| Part | Change | Check | Add |
|---|---|---|---|
| Label | `aria-label="Memory"` | none, it is not a field | "Remember that…", a real `<label>` |
| Text | a field: one line, 500 characters, grows with the text (`.field`) | plain text in a `<p>`: all of it, wrapped, never "…", no box and no fill of its own | a field, as in Change |
| Small line | "Saved by Codex in “Set up the project” · Dec 12". The owner’s own: "Saved by you · Dec 12". A chat that is gone: "Saved by Codex · Dec 12" | "Saved by Codex in “Review the upload diff” · Today. That chat had read a file or web page, so these may not be your words. Trust it only if you agree with all of it. New chats will no longer be told where it came from." When it is pinned, add: "It is pinned, so new chats read it first." | none |
| Switch | "Read this first in every new chat" | none, unless it is on: then it can only be turned off | none |
| Left | Delete (no fill) | Delete | who uses it |
| Right | Cancel, Save | Cancel, Trust it | Cancel, Save |

- **Enter saves, Esc cancels** in a panel with a field. Not while an input method is composing (`isComposing`), so Thai, Japanese and others can confirm a word.
- **Save is off** while the field is empty or only spaces. In Change, Save with nothing changed just closes the panel.
- **The counter** shows only from 450 characters: "480 / 500". Keep the current handling of pasted text that is too long.
- **While a write runs**, the pressed button gets `aria-disabled="true"` and ignores a second press, as today.
- **A held key or a double click does nothing in a panel.** Ignore Enter with `event.repeat` and clicks with `event.detail > 1`, in every panel. Otherwise an Enter still held from the row presses Cancel, which goes back to the row, which opens the panel again.
- **The switch in Change is part of the draft.** Save writes the text first (`memory_edit` or `memory_model_edit`, only if it changed), then `memory_set_pinned` (only if it changed). If the second one fails, the panel stays open with the new text already saved and "Saved, but couldn’t change what’s read first."
- **At 5 pins** the switch of an unpinned memory is `aria-disabled` with "5 memories are read first here already. Turn one off to use this." linked by `aria-describedby`.

### Check and Trust

- The words can’t be edited here. To change them: trust it, then open it again. So this panel has no draft and never holds up leaving the page.
- **Trust it** calls `memory_keep_as_mine`. It has the same quiet look as Cancel (`.act.quiet`), not the filled Save look. **Cancel has focus** when the panel opens, and Enter is no shortcut for Trust it: it only presses the button that has focus.
- One memory at a time. The panel is the question, so the old pin and "Keep as mine" confirms go.
- **No switch until it is trusted.** Trust and "read first" are two steps: trust it, open it again, turn on the switch.
- **Already pinned** (`checkpin`): the switch shows, on. Turning it off calls `memory_set_pinned` at once, because there is no Save here. The panel stays open, the switch keeps focus, is off and `aria-disabled`, and the pinned sentence is replaced by "New chats no longer read it first. To turn this on again, trust it first." (`role="status"`, linked by `aria-describedby`). If the call fails, the switch goes back on with "Couldn’t change this. Try again."
- **Who saved it stays visible after trusting**: the Change panel still says "Saved by Codex in …". Only the owner’s own memories say "Saved by you".

### Delete

Same rule as today:

- **The owner’s own memory** is deleted at once, with "Memory deleted." and Undo (`memory_restore`) in its place until the page closes or another memory is deleted.
- **A memory a bot saved** has no restore, so the panel asks first. Cancel has focus.

### Who uses it

A native `<select class="field">`, as in bot settings, with `aria-label="Who uses it"`:

1. "For every bot" (default)
2. "Only for Code reviewer", one per bot in sidebar order, **also bots with no memories yet** (Trip planner in `picker`). Leave out bots that are being deleted
3. "For any bot in the demo-app folder", one per folder: the same folders, order and names as the groups, and always the folder the page was opened with, also when it has no memories (`folderpick`)

The open list is the system’s own menu, so keyboard, scrolling and 20 bots work with no code from us. `picker` draws it by hand because the system menu can’t be captured; it will look like macOS. The choice can’t be changed later: moving a memory to another bot is not in this work.

**If the chosen bot or folder is gone** when Save runs, never fall back to "For every bot" (sending neither `bot` nor `folder` means every chat). Reload the choices, keep the words, show "Choose who uses it" as the select’s value and turn Save off until the owner picks. The line says "That bot was deleted. Choose who uses this." or "Couldn’t open the site folder. Choose who uses this."

After Save the new row appears in its group, and the group appears if it was not there.

### When a write fails

Save itself is the retry, so there is no second button. The line is `role="alert"`:

| Error | Words |
|---|---|
| `secret_detected` | "This looks like a password or key, so it wasn’t saved. Bots would read it in every new chat." |
| `memory_full` | "There’s no room for this one. Delete one you no longer need, or make this shorter." |
| `memory_store_full` | "Memory on this Mac is full. Delete one you no longer need." |
| `memory_not_found` | "This memory was already deleted." The panel offers Cancel only |
| `memory_too_long` | "This is too long. Keep it under 500 characters." |
| `memory_not_allowed` | the bot was deleted. In Add: see above. In Change: "This bot was deleted, so this can’t be saved. Copy your words if you need them." The panel stays, with Cancel only; then the bot list is asked again |
| `bot_unsafe` | the whole page goes to `unsafe`, after the draft is cancelled by the owner; until then `B.unsafe` in the line |
| anything else | "Couldn’t save this. Your words are still here." |

A failed Delete: "Couldn’t delete this. Try again." A failed Undo: "Couldn’t bring it back. Try again." with Undo still there. A failed Trust: "Couldn’t save this. Try again."

### Unsaved words are never lost

Today, closing the page drops a draft with no word. On this page:

- Clicking another row or Add with an **unchanged** draft closes the panel and opens the other.
- With a **changed** draft the panel stays, its field gets focus, and the line says "Save or cancel this one first."
- Leaving the page works the same way. A Check panel has no draft, so it just closes. Set `leaveGuard` like `BotSettings` does and return `false` while a draft is changed. `closeMemory` and opening a chat must go through `leaving`.

## Bots with no memories, and many bots

- **No memories yet:** the bot is not in the list. It is in the Add choice.
- **Opened from a bot’s settings** ("Open memory"): that bot’s group is always drawn, with "Nothing yet." if empty. The page scrolls to its heading, the heading has focus, and Add starts with "Only for" that bot. Close returns to the bot’s settings, as today.
- **About 10 bots: do nothing.** `bots10` is 10 bots with 14 memories: a little over one and a half windows at 1200 × 800. Bots without memories take no room, each heading is a stop for a screen reader, and bot settings jumps straight to one bot. A bot can save at most 20 memories, so one group stays limited. Search or folding can come if the owner asks after using it. The same goes for folders.

## What a new chat reads

A native `<details>`, closed. It asks for `memory_preview` only when opened, with the same arguments as today (`folder`, and `chat` or `bot`). First line:

> For a new chat with Code reviewer in demo-app. Long or older memories are shortened here. The chat can look up the rest.

Leave out "with …" for Default and "in …" with no folder. Below it: the text and the owner’s Codex and Claude file sections, unchanged.

## Focus, keyboard and screen readers

Tab order is reading order: Close, Add a memory, each row, Show what a new chat reads. In a panel: field, switch or who, then Delete, Cancel, Save. In Check: the switch if there is one, Delete, Cancel, Trust it.

| After | Focus goes to |
|---|---|
| Opening from the sidebar | Close, as today |
| Opening from bot settings | that bot’s heading (`tabIndex={-1}`) |
| Opening Change or Add | the field, cursor at the end |
| Opening Check | Cancel |
| Save, Trust it | that memory’s row |
| Cancel or Esc in Change / Check | that memory’s row |
| Cancel or Esc in Add | Add a memory |
| Delete pressed, confirm shows | Cancel. Cancel or Esc goes back to the panel, on Delete |
| Own memory deleted | Undo. After Undo: the row |
| Bot-saved memory deleted | the next row, else the row before, else Add a memory |
| Try again | stays on the button while it runs; then the first row of that group, or the button if it failed again |

Focus never falls to `<body>`. Esc closes one thing at a time: confirm, panel, page.

- Title `h2`, groups `h3`, each list a `<ul>` with `aria-labelledby` its heading.
- Row name: its text. Pinned adds "Read first". A row that waits for a check adds the small line and "Check". Rows carry `aria-expanded="false"`.
- Panel: `role="group"` named "Change this memory", "Check this memory", "Delete this memory" or "Add a memory". Check also gets `aria-describedby` on its text and its small line, because focus starts on Cancel and the words must be heard first.
- Pin, avatar and folder icons are `aria-hidden`; the words say it.
- "Loading memories…" and "Memory deleted." are `role="status"`. Failures are `role="alert"`. One live message at a time.
- Focus look: the app’s own (fill plus 1 px line). Nothing new.

## Sizes

- Width: the column is at most 680 px, starts at the left and shrinks with the window. No breakpoint of its own except the touch sizes. Checked at 1200, 1000, 800, 700, 600, 561, 560, 480 and 420 px.
- Mouse: rows at least 40 px, buttons, switch and select 32 px.
- 560 px and below, or `pointer: coarse`: rows, the switch line, the select and the summary are 44 px. Buttons keep their 32 px look with the app’s 44 px touch area (`.act::after`, `.mini::after`).
- In a narrow panel the buttons stay side by side on the right, and the who-choice gives up width first (`min-width: 0`, ellipsis).
- 200% zoom: a 1200 px window lays out like 600 px, an 840 px window like 420 px. Both are in the widths above. Nothing has a fixed height except the one-line field, which grows.
- Tokens only. Panel `--surface`, `--r-m`; quiet buttons in a panel are `--soft`. No outlined button.

CSS to reuse: `.mem-head`, `.mem-lead`, `.field`, `.field-err`, `.act.quiet`, `.act.danger`, `.mini`, `details.sees`. The switch is scoped to `.settings .sw`; widen it to `.mem .sw`, because settings pages are `.mem` too.

## What stays and what goes from #343 and #345

**Stays**

- `memory_scope`, the `bot` argument on every `memory_*` command, and every Rust rule and limit
- `memory_preview` with `chat` or `bot`, and the model’s memories in it
- `B.unsafe` and file names without a path
- "Open memory" in bot settings, `openMemory(folder, chat, bot, from)`, and Close returning to the bot
- `orderedMemoryApi`: writes finish before the next list
- The memory lines and save card in the chat (`MemoryLine`, `SuggestCard`): not touched

**Goes**

- The All chats / folder / bot tabs, their keyboard code and CSS (`.scopes`, `.scope`, `[role="tab"]`)
- "Only X reads these." under the tab, and "What a new chat with X sees in Y"
- The ⋯ menu, its keyboard code and its CSS
- The byte meter and "N of 5 pinned"
- The separate "May come from file or web content" section and the tag on this page
- The pin and "Keep as mine" confirms. The question before deleting a memory a bot saved stays

`MemoryPage` asks for `memory_folders` itself and gets one new prop, the bot list (`ownBots(listing)` and `listing.unsafe`), plus a way to reload it and the guard. The `key` with folder and bot can stay.

## Tests

- **Rewrite:** `MemoryPage.test.tsx` (scope race), the Memory page parts of `S28Memory.test.tsx` and `S32Pin.test.tsx`, `e2e/memory.e2e.ts`, and the ⋯ test in `e2e/s30-targets.e2e.ts`.
- **Keep:** the tests for writes finishing before a list, the preview’s file states, focus after Close, "Open memory" from bot settings, and the chat line and card.
- **Add:**
  1. Each scope is asked once, and rows land in the right group with the right store on write.
  2. `memory_model_list` fails: `partly`, never "Nothing yet".
  3. `bot_unsafe`: the file name shows, no path anywhere in the page. The same for a `memory_unsafe` with a full path.
  4. A failed save keeps the words, and Save again works.
  5. A changed draft survives another row, Close and opening a chat.
  6. Trip planner, with no memories, can be chosen in Add, and its group appears after Save.
  7. Every line of the focus table.
  8. Enter while composing does not save.
  9. Check: the full 500 characters show, nothing in it can be typed in, Cancel has focus, and Enter held from the row presses nothing.
  10. A pinned memory that waits for a check can be unpinned, not pinned. An unpinned one has no switch.
  11. Two folders with the same name show the folder above, in the headings and in the choice. No full path anywhere in the page.
  12. `unreadable` over 0, and a failed `memory_folders`: the sentence shows, the other groups stay, never "Nothing yet".
  13. The chosen bot or folder is gone at Save: nothing is written, the words stay, and the choice is not "For every bot".
  14. A bot that is being deleted has no group and no choice, and no call names it.
  15. No sideways scroll at 420, 600 and 1200 px, and rows are 44 px at 420.
  16. At 420, 1200 and 1600 px: title, headings and memory text start 16 px from the pane’s left edge, and the column is at most 680 px wide. The same edge for Settings, New bot and a bot’s settings.
  17. `failed: ["owner"]` and `failed: ["model"]`: the folders that were found stay, the sentence shows, never "Nothing yet".
  18. `hidden` 1 and 2: the right words for each. `hidden` 0: no line. `hidden` over 0 with no memories: never "Nothing yet".

## Checked on the mock

WebKit, 21 states at 9 widths each (1200 to 420 px), one of them again as a touch screen:

- No sideways scroll and nothing past the edge, at every width.
- Text contrast is at least 4.5:1 everywhere, also on the disabled Save.
- Rows, buttons and the select meet the sizes above. No button wraps its text.
- The text in Check is never cut, also with 500 characters.
- Tab goes Add, then every row in reading order, one stop each, with a visible focus line.

Not checked, because a drawing can’t show it: real focus moves, held keys, the system’s own menu, VoiceOver and a real touch screen. These belong to the real-app test before merge.

Round 3, again in WebKit: `normal`, `partly`, `hidden`, `folders`, `edit` and the three Check states at the same 9 widths, and `folders` also seen at 1600 px. Title, lead, headings and memory text start 16 px from the pane’s edge, the hover fill stays inside it, and nothing scrolls sideways. Settings and New bot are the app’s real pages with sample data and only the two CSS changes above, at 7 widths from 1600 to 420 px: same edge, no sideways scroll. A bot’s settings page was not drawn.

**For the owner, before merge:** pictures from the real app of Memory, Settings and New bot, at 1200 px and in a wide window.

## Known limits

- A folder that was moved, deleted or is refused now, and any past the first 100, is only counted. Its memories can’t be read, changed or deleted on this page until the folder can be named again.
- The page reads the memories when it opens. One that a chat saves meanwhile shows up the next time.
