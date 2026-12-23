# Memory, made simple: direction A, one list (owner pick, 2026-12-23)

Status: ready for Dev. Written against `main` 4d0a3208. No new Rust command, no new dependency.

The owner found the Memory page too hard: tabs, a ⋯ menu, a byte meter, tags and four kinds of confirm. This page replaces it with one list, grouped by who uses each memory. One click on a memory opens everything you can do with it.

**All pictures are mock**: the real app shell with a drawn page and sample data. They are in `shots/<state>-1200.png` and `shots/<state>-420.png`. A tall state is shown in a tall window so the whole page is visible. Two things are only approximate: the sidebar in `unsafe` (the app shows its own notice there) and the headings inside the `preview` text (they come from Rust). The merge still needs pictures from the real app.

**One open point.** Security is reviewing the words about trust ("Not trusted yet", "Check", "Trust it" and the panel text). Put them together in `strings.ts` so that they can change in one place. Everything else is final.

## The page

Top to bottom, in the same centred 680 px column (`--column`) and the same header as today:

1. Title "What your bots remember", with "Add a memory" on the right (`.act.quiet`).
2. Lead: "Tell a bot “remember that…” in any chat and it shows up here. Click a memory to change or delete it."
3. The groups. Each is a heading and a list.
4. "New chats use your changes. Chats already open don’t."
5. "Show what a new chat reads", closed.

### Groups

| Order | Heading (one memory / more) | Scope sent to Rust |
|---|---|---|
| 1 | "Every bot uses this" / "Every bot uses these" | `folder: null` |
| 2 | avatar + "Only Code reviewer uses this" / "…these", bots in sidebar order | `bot: <id>` |
| 3 | folder icon + "Any bot in the demo-app folder uses this" / "…these" | `folder: <path>`, only when the page was opened with a folder |

- A group with no memories is not drawn. The one exception is "Opened from a bot’s settings" below.
- Default is not a group: its memories are the ones every bot uses.
- Inside a group: pinned first, then the owner’s, then the ones a bot saved, untrusted last. Keep the order Rust returns inside each part.
- `memory_list` and `memory_model_list` stay two stores. The page joins them in one group and remembers which store each row came from.

### A row

The whole row is one `<button>`. It shows the full text (it wraps, it is never cut) and at most:

- a small pin at the end, when the memory is read first
- the line "Saved after reading a file or web page. Not trusted yet." and the word "Check", when Rust marks it `outside`

"Check" looks like a small button but is a `<span>` inside the row’s button, so there is one tab stop per memory. There is no hover-only control and no ⋯.

## Words and states

| State | Shot | When | What shows |
|---|---|---|---|
| Normal | `normal` | loaded | the page above |
| Loading | `loading` | until every list has answered | title and "Loading memories…". No Add, no skeleton |
| Memory is off | `unsafe` | `listing.unsafe` is set, or any call returns `bot_unsafe` | `B.unsafe` + "The file is bots.json. No memories were deleted." + Try again. No list and no Add |
| Can’t load | `failed` | every list failed | "Couldn’t load your memories." + Try again |
| One group can’t load | `partly` | one of its two lists failed | the other groups as normal. In this group: whatever did load, then "Couldn’t load everything here." + Try again |
| Nothing yet | `empty` | every list answered, all empty | "Nothing yet. Tell any bot what to remember, in your own words, and it shows up here." An example message, then Add a memory |
| Change | `edit` | a row was clicked | the panel, see below |
| Check | `check` | an untrusted row was clicked | the panel with the trust text |
| Add | `add`, `picker` | Add a memory was clicked | the panel under the lead |
| Not saved | `savefail` | a write failed | the panel stays open, the text stays, one red line under the field |
| Confirm delete | `delete` | Delete on a memory a bot saved | "Delete this memory? It can’t be undone." Cancel and Delete |
| Deleted | `deleted` | the owner’s own memory was deleted | "Memory deleted." + Undo in its place |
| Almost full | `full` | see below | one line under the group |
| From a bot with nothing | `botempty` | opened from that bot’s settings | its group with "Nothing yet." |
| Ten bots | `bots10` | | the same page |
| What a new chat reads | `preview` | opened | the text from `memory_preview` |

**File names.** The unsafe state may name the file (`refusedFile(listing)`, or the `path` of `bot_unsafe`, which is a name only). The `path` of `memory_unsafe` is a full path: never show it, not in a title or a tooltip either.

**Never say "Nothing yet" when a list failed.** Today a failed `memory_model_list` is swallowed; on this page it must reach the `partly` state.

**A folder that is refused** (`folder_refused`) is the `partly` state too, with "Couldn’t open the demo-app folder." in place of the sentence.

**Try again** in `unsafe` reloads the bot list and then the memories. In `partly` it asks for that group’s two lists only.

### Almost full

Remove the meter and the bytes. Show the line when a store of the group reaches 90% of `limit`, or when bots saved 18 of the 20 memories a group may hold:

- the owner’s store: "Almost full. Delete one you added to make room."
- the bots’ store: "Almost full. Delete one a bot saved to make room."

They are two stores with separate limits, so "delete one" alone could be wrong advice. If both are nearly full, show both lines. There is no early warning for the limit of 10 untrusted memories; the chat already says when a save is refused.

## The panel (Change, Check and Add)

The panel takes the row’s place in the list. Add opens under the lead (in the empty state: in place of the example) and hides the Add button while it is open. The title row keeps its height, so nothing jumps. **Only one panel is open at a time.**

| Part | Change | Check | Add |
|---|---|---|---|
| Label | `aria-label="Memory"` | same | "Remember that…", a real `<label>` |
| Field | one-line text, 500 characters, grows with the text (`.field`) | same | same |
| Small line | "Saved by Codex in “Set up the project” · Dec 12". The owner’s own: "Saved by you · Dec 12". A chat that is gone: "Saved by Codex · Dec 12" | "Saved by Codex in “Review the upload diff” · Today. That chat had read a file or web page, so these may not be your words. Bots treat it as a note, not an instruction. If you trust it, new chats read it as your own words." | none |
| Switch | "Read this first in every new chat" | none, unless it is already on | none |
| Left | Delete (no fill) | Delete | who uses it |
| Right | Cancel, Save | Cancel, Trust it | Cancel, Save |

- **Enter saves, Esc cancels.** Not while an input method is composing (`isComposing`), so Thai, Japanese and others can confirm a word.
- **Save is off** while the field is empty or only spaces. In Change, Save with nothing changed just closes the panel.
- **The counter** shows only from 450 characters: "480 / 500". Keep the current handling of pasted text that is too long.
- **While a write runs**, the pressed button gets `aria-disabled="true"` and ignores a second press, as today.
- **The switch is part of the draft.** Save writes the text first (`memory_edit` or `memory_model_edit`, only if it changed), then `memory_set_pinned` (only if it changed). If the second one fails, the panel stays open with the new text already saved and "Saved, but couldn’t change what’s read first."
- **At 5 pins** the switch of an unpinned memory is `aria-disabled` with "5 memories are read first here already. Turn one off to use this." linked by `aria-describedby`.

### Trust

- "Trust it" calls `memory_keep_as_mine`.
- If the owner changed the words first, the button says "Save and trust it" and calls `memory_model_edit`, which already clears the mark.
- The panel itself is the question, so the separate pin and "Keep as mine" confirms go. The owner sees the full text, where it came from and what trusting it does before the button. **Security must agree to this** (S32, I3).
- Enter does not trust. In this panel Enter saves only when the words were changed; otherwise it does nothing.
- Trust and "read first" stay two steps: trust it, open it again, turn on the switch.

### Delete

Same rule as today:

- **The owner’s own memory** is deleted at once, with "Memory deleted." and Undo (`memory_restore`) in its place until the page closes or another memory is deleted.
- **A memory a bot saved** has no restore, so the panel asks first. Cancel has focus.

### Who uses it

A native `<select class="field">`, as in bot settings, with `aria-label="Who uses it"`:

1. "For every bot" (default)
2. "Only for Code reviewer", one per bot in sidebar order, **also bots with no memories yet** (Trip planner in `picker`). Leave out bots that are being deleted
3. "For any bot in the demo-app folder", when the page has a folder

The open list is the system’s own menu, so keyboard, scrolling and 20 bots work with no code from us. `picker` draws it by hand because the system menu can’t be captured; it will look like macOS. The choice can’t be changed later: moving a memory to another bot is not in this work.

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
| `bot_unsafe` | the whole page goes to `unsafe`, after the draft is cancelled by the owner; until then `B.unsafe` in the line |
| anything else | "Couldn’t save this. Your words are still here." |

A failed Delete: "Couldn’t delete this. Try again." A failed Undo: "Couldn’t bring it back. Try again." with Undo still there. A failed Trust: "Couldn’t save this. Try again."

### Unsaved words are never lost

Today, closing the page drops a draft with no word. On this page:

- Clicking another row or Add with an **unchanged** draft closes the panel and opens the other.
- With a **changed** draft the panel stays, its field gets focus, and the line says "Save or cancel this one first."
- Leaving the page works the same way. Set `leaveGuard` like `BotSettings` does and return `false` while a draft is changed. `closeMemory` and opening a chat must go through `leaving`.

## Bots with no memories, and many bots

- **No memories yet:** the bot is not in the list. It is in the Add choice.
- **Opened from a bot’s settings** ("Open memory"): that bot’s group is always drawn, with "Nothing yet." if empty. The page scrolls to its heading, the heading has focus, and Add starts with "Only for" that bot. Close returns to the bot’s settings, as today.
- **About 10 bots: do nothing.** `bots10` is 10 bots with 14 memories: a little over one and a half windows at 1200 × 800. Bots without memories take no room, each heading is a stop for a screen reader, and bot settings jumps straight to one bot. A bot can save at most 20 memories, so one group stays limited. Search or folding can come if the owner asks after using it.

## What a new chat reads

A native `<details>`, closed. It asks for `memory_preview` only when opened, with the same arguments as today (`folder`, and `chat` or `bot`). First line:

> For a new chat with Code reviewer in demo-app. Long or older memories are shortened here. The chat can look up the rest.

Leave out "with …" for Default and "in …" with no folder. Below it: the text and the owner’s Codex and Claude file sections, unchanged.

## Focus, keyboard and screen readers

Tab order is reading order: Close, Add a memory, each row, Show what a new chat reads. In a panel: field, switch or who, then Delete, Cancel, Save.

| After | Focus goes to |
|---|---|
| Opening from the sidebar | Close, as today |
| Opening from bot settings | that bot’s heading (`tabIndex={-1}`) |
| Opening a panel | the field, cursor at the end |
| Save, Trust it | that memory’s row |
| Cancel or Esc in Change / Check | that memory’s row |
| Cancel or Esc in Add | Add a memory |
| Delete pressed, confirm shows | Cancel. Cancel or Esc goes back to the panel, on Delete |
| Own memory deleted | Undo. After Undo: the row |
| Bot-saved memory deleted | the next row, else the row before, else Add a memory |
| Try again | stays on the button while it runs; then the first row of that group, or the button if it failed again |

Focus never falls to `<body>`. Esc closes one thing at a time: confirm, panel, page.

- Title `h2`, groups `h3`, each list a `<ul>` with `aria-labelledby` its heading.
- Row name: its text. Pinned adds "Read first". Untrusted adds the small line and "Check". Rows carry `aria-expanded="false"`.
- Panel: `role="group"` named "Change this memory", "Check this memory", "Delete this memory" or "Add a memory".
- Pin, avatar and folder icons are `aria-hidden`; the words say it.
- "Loading memories…" and "Memory deleted." are `role="status"`. Failures are `role="alert"`. One live message at a time.
- Focus look: the app’s own (fill plus 1 px line). Nothing new.

## Sizes

- Width: the column is 680 px and shrinks with the window. No breakpoint of its own except the touch sizes. Checked at 1200, 1000, 800, 700, 600, 561, 560, 480 and 420 px.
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
- The pin and "Keep as mine" confirms, when Security agrees

`MemoryPage` gets one new prop, the bot list (`ownBots(listing)` and `listing.unsafe`), plus a way to reload it and the guard. The `key` with folder and bot can stay.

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
  8. Enter while composing does not save. Enter in Check does not trust.
  9. No sideways scroll at 420, 600 and 1200 px, and rows are 44 px at 420.

## Checked on the mock

WebKit, 17 states at 9 widths each (1200 to 420 px), one of them again as a touch screen:

- No sideways scroll and nothing past the edge, at every width.
- Text contrast is at least 4.5:1 everywhere, also on the disabled Save.
- Rows, buttons and the select meet the sizes above. No button wraps its text.
- Tab goes Add, then every row in reading order, one stop each, with a visible focus line.

Not checked, because a drawing can’t show it: real focus moves, the system’s own menu, VoiceOver and a real touch screen. These belong to the real-app test before merge.

## Known limit

The page knows only the folder it was opened with, as today. Memories for other folders are not listed. Showing them needs a small new Rust command, so it is not in this work.
