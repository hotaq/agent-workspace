# S33 PR 6b: the look of the bots sidebar, the Chats panel and New bot

Status: ready for Dev to connect. The components take props only: no IPC, no rule, no stored state. The one thing they keep is which menu or panel is open. Nothing in the app imports them yet, so the shipped bundle does not change.

Sources: direction D2 (`mock/D2`), avatars C (`avatars.md`), the create page in `mock/D`, and the acceptance criteria in `docs/stories/S33-bots.md`. Avatar motion is PR 8.

See every state: `npx vite`, then `/bots.html#main` (the states are listed at the top of `web/src/gallery/bots.tsx`). Dev-only, sample data.

## Components (`web/src/features/bots/`)

| Component | Props | Goes in |
|---|---|---|
| `BotAvatar` | `role`, `colour` 1 to 8 (8 is Default's own), `size` (28), `unread`, `needs` | anywhere; `aria-hidden`, so write the name beside it |
| `BotsTop` | `query`, `onQuery`, `onNew`, `creating`, `canCreate`, `field` (ref, for the search key), `onFieldKey`, `children` (the app's own hide-list button) | first in `<nav className="chats bots">`; it is the title bar's drag area |
| `BotList` | `bots`, `current`, `tab`, `maxPins` (3), `countAt` (`"avatar"`, or `"end"`), `unsafe` (`"bots.json"` or `"assign.json"`), `hidden` (number), `found` (`{ bots, chats }` while searching), `onTab`, `onOpen`, `onPin(id, pinned)`, `onRetry` | after `BotsTop`; the app's `.chats-bottom` follows with Memory, Notes and Settings |
| `BotTabs`, `BotItem` | used by `BotList` | |
| `BotHead` | `bot`, `onBack` (narrow only), and the props of `ChatsPanel` | the chat's `<header>` |
| `ChatsPanel` | `title` (null: no message yet), `count`, `archived`, `archivedCount`, `more`, `busy`, `newEnd`, `children(close)`, `onNew`, `onMore`, `onArchived(archived)` | used by `BotHead` |
| `ChatOwner` | `bot` | `end` of a found chat's `ManagedChatRow`: whose chat it is |
| `BackButton` | `onBack` | used by `BotHead` and the New bot page |
| `BotNote` | `text` from `B.folderSkipped` or `B.modelDiffers` | first in the chat's `<footer>` |
| `NewBot` | `draft`, `errors` (kinds), `models`, `efforts`, `lastModel`, `canSubmit`, `busy`, `full`, `onChange`, `onSubmit`, `onCancel` | `.pane.mem.settings > main > .col`, as the Settings page |

`nextColour(used)` in `NewBot.tsx` gives the first of the 7 colours no bot has, for a new draft. An empty role is saved as General; an empty `role` prop hides the tag, which only the All chats row uses.

`FolderChip` has one new optional prop, `note`: what the offered folder is ("Code review’s folder"). Without it the chip says "last used", as before. Words are in `web/src/copy/bots.ts`.

## States

| State | What shows |
|---|---|
| Only Default | No tabs and no pins: the Default row and one hint |
| `bots.json` can't be read | The fixed reason, the file's name (never its path), "N bot chats are hidden until this is fixed." and Try again. The Default row holds Default's chats only. + is off |
| `assign.json` can't be read | The fixed reason, the file's name and Try again. One row, "All chats", because whose chat is whose is not known. + is off |
| Search | Bots whose name or role matches come first, then the app's own chat rows by day, each with its bot's name. Nothing found: one line |
| Chats panel | New chat on top, the chats by day, Show older chats, "Archived · N" at the bottom. The top and bottom stay put, the middle scrolls (at most 520 px) |
| Archived | The same panel with a way back on top |
| List hidden | The app's own button in the chat header, clear of the window buttons |
| Folder can't be opened | One note above the folder button, with the fixed reason; the button says "No folder" and can try again |
| Model in use is not the bot's | One line: "Using GPT-6.1-Sol: Code review’s GPT-6-Codex isn’t available." |
| "No folder" chosen | The folder menu as today, with the bot's folder still offered |
| New bot | Empty, filled, a typed role, name too long, all errors, 20 bots |

## Unread count: A or B

`countAt="avatar"` (A, the default) keeps the count on the avatar. `countAt="end"` (B) moves it to the right end of the row, under the time, so a 28 px avatar carries only its role mark. Pins are 48 px and keep the count on the avatar in both. States `main` and `count-end`.

## For Dev, when connecting

- Panel rows are the app's `ManagedChatRow`: pass `close` to the row's `open`. After a row is deleted or archived, put focus on the next row, as the list does today, so the panel stays open.
- The mark of a new chat that is not saved yet goes to `newEnd`.
- Search: Enter and Down go to the first shown row, which can be a bot (`.bot-row`). Existing shortcuts stay. The bottom bar no longer has Search or New chat.
- When `bots.json` can't be read, leave the hidden chats out of search too, or they leak past the notice.
- `hidden` counts chats, not bots. New chat still works in both unsafe states.

## Rules the look keeps

- Row menus have Pin to top or Unpin only. At 3 pins the item is off and says "3 of 3 pinned. Unpin one first." Right-click, the menu key, Shift+F10 and a long press open the same menu; pins have no ⋯ button.
- Buttons are a soft grey fill with no outline, 32 px for the mouse and 44 px for touch.
- A new bot's words name only what works in 6b: instructions, model, memory. No sidebar folder (PR 7), no pointer to bot settings (PR 8).
- "Last used model" has no Thinking row, because the level belongs to a model.

## Ideas used

| Part | From memorabl.es | Ours |
|---|---|---|
| Avatar frames | Microsoft Agent Characters: one mark, a different outline per version | Already logged in `docs/ideas.md` (avatar round 2) |
| List, tabs, menus, New bot page | None fit: a list and a form need to be plain | D2 as approved |
| Chats panel, search, unsafe notices | None fit: people come to find or delete a chat, so the app's own rows are kept | Panel around `ManagedChatRow` |
