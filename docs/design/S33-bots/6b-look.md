# S33 PR 6b: the look of the bots sidebar, the Chats menu and New bot

Status: ready for Dev to connect. The components take props only: no IPC, no rule, no stored state. The one thing they keep is which menu is open. Nothing in the app imports them yet, so the shipped bundle does not change.

Sources: direction D2 (`mock/D2`), avatars C (`avatars.md`), the create page in `mock/D`, and the acceptance criteria in `docs/stories/S33-bots.md`. Avatar motion is PR 8.

See every state: `npx vite`, then `/bots.html#main` (the states are listed at the top of `web/src/gallery/bots.tsx`). Dev-only, sample data.

## Components (`web/src/features/bots/`)

| Component | Props | Goes in |
|---|---|---|
| `BotAvatar` | `role`, `colour` 1 to 8, `size` (28), `unread`, `needs` | anywhere; `aria-hidden`, so write the name beside it |
| `BotsTop` | `query`, `onQuery`, `onNew`, `creating`, `canCreate` | first in `<nav className="chats bots">` |
| `BotList` | `bots`, `current`, `tab`, `maxPins` (3), `unsafe`, `children` (search results), `onTab`, `onOpen`, `onPin(id, pinned)`, `onRetry` | after `BotsTop`; the app's own `.chats-bottom` follows |
| `BotTabs`, `BotItem` | used by `BotList` | |
| `BotHead` | `bot`, `chats`, `chat` (null: no message yet), `onOpen`, `onNew`, `onBack` (narrow only) | the chat's `<header>` |
| `ChatsMenu`, `BackButton` | used by `BotHead`; `BackButton` also by the New bot page | |
| `BotNote` | `text` from `B.folderSkipped` or `B.modelDiffers` | first in the chat's `<footer>` |
| `NewBot` | `draft`, `errors` (kinds), `models`, `efforts`, `lastModel`, `canSubmit`, `busy`, `full`, `onChange`, `onSubmit`, `onCancel` | `.pane.mem.settings > main > .col`, as the Settings page |

`FolderChip` has one new optional prop, `note`: what the offered folder is ("Code review’s folder"). Without it the chip says "last used", as before. Words are in `web/src/copy/bots.ts`.

## States

| State | What shows |
|---|---|
| Only Default | No tabs and no pins: the Default row and one hint |
| Bot file can't be read | "Bot settings can’t be read; memory is off until fixed", Try again, and the Default row so chats stay in reach. + is off |
| Folder can't be opened | One note above the folder button, with the fixed reason; the button says "No folder" and can try again |
| Model in use is not the bot's | One line: "Using GPT-6.1-Sol: Code review’s GPT-6-Codex isn’t available." |
| "No folder" chosen | The folder menu as today, with the bot's folder still offered |
| New bot | Empty, filled, a typed role, name too long, all errors, 20 bots |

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
