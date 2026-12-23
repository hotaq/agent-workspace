# S35: the bot's own folder on screen

For [S35](../../stories/S35-bot-home-folder.md) PR 2 (screen), story at 521a931d. This answers its question 3.
The pictures in `shots/` are **mocks**: the real pages of main 6ba981ae with sample data, and the new words drawn over them.

No new component, no new style and no new icon. The pages start at the left as in the Memory spec (8e30b116).
A path is always shown with `~`, in tooltips too.

## 1. Bot settings, the Work folder row

The row stays where it is, last in "Notes and folder". It has three states:

| State | Under "Work folder" | Buttons |
|---|---|---|
| Own folder, not made yet | `Its own, in ~/Thoth/Bots. Made at its first chat.` | `Choose another…` |
| Own folder, made | `~/Thoth/Bots/Code reviewer` | `Choose another…` |
| Project folder | `~/Projects/demo-app` | `Change`, `Use bot’s folder` |

- Before the first chat the row names no folder, because the final name can differ (`Code reviewer 2`, or a safe name).
- `Use bot’s folder` takes the place of `Remove`. It saves `folder: ""` as today, asks nothing and deletes nothing. `BS.none`, `BS.remove` and `BS.removeFolder` go away.
- The button then disappears, so focus moves to `Choose another…`. If the save fails, the project folder comes back with its error under the row, as today.
- After a rename the row still shows the folder's old name. That is right: the folder did not move.
- Default has no Work folder row, as today. Its lead is no longer true, so it becomes: `Default is the bot Thoth starts with. You can change only its place in the list.`

Shots: `settings-own.png`, `settings-before.png`, `settings-project.png`.

## 2. New bot

One sentence at the end of the lead, no new field:

> Name it and choose how its new chats start. It keeps its own memory, which starts empty, and it can’t read your notes. Its files go in its own folder in ~/Thoth/Bots.

It does not guess the folder's name from what is being typed. Shot: `newbot.png`.

## 3. Delete box

What goes comes first, what stays comes last:

> 3 chats, archived ones included, and its memory will be deleted. This can’t be undone. Your notes stay. So does the folder ~/Thoth/Bots/Code reviewer, with all its files.

| The bot has | Last part |
|---|---|
| No folder made | `Your notes stay.` |
| One folder (own or project) | `Your notes stay. So does the folder {path}, with all its files.` |
| Both | `Your notes stay. So do the folders {own} and {project}, with all their files.` |

The first sentence, the name to type and the buttons do not change. Long paths wrap, they are never cut here. Shot: `delete.png`.

## 4. The chat

**Empty chat.** The same text as any folder chat, with the path in place of the folder's name, because the folder is named after the bot ("runs commands in Code reviewer" reads wrong):

> Codex reads and edits files and runs commands in ~/Thoth/Bots/Code reviewer without asking. Commands have no network. It asks before it goes outside the folder.

Claude's text takes the path the same way. A project folder keeps its short name.

**Folder menu.** The chip shows `Code reviewer`. The row under it says `~/Thoth/Bots/Code reviewer · this bot’s own`. `Choose folder…` and `No folder` stay. For the bot's own folder the last row says `Memory for this folder…`, since "Memory for Code reviewer" would read as the bot's memory.

**The folder could not be made or used.** One line above the text box, the same `BotNote` as `folderSkipped`. The chat starts as text only and the chip says `No folder`:

> Couldn’t use Code reviewer’s folder, so this chat has no folder. {why}

| Reason | {why} |
|---|---|
| `~/Thoth` or `~/Thoth/Bots` is a link, a file or another user's | `~/Thoth/Bots must be a normal folder you own, not a link or a file.` |
| The bot's folder was replaced by a link or a file | `{path} is now a link or a file.` |
| It could not be made | `Thoth couldn’t make it in ~/Thoth/Bots.` |
| The other engine has it (only if Security says no to sharing) | `Claude chats already use it.` or `Codex chats already use it.` |

The words in `T.folder.why` are not used here: they tell the owner to choose another folder, and nobody chose this one. A raw error is never shown.

Shots: `chat-own.png`, `chat-menu.png`, `chat-skipped.png`.

## What the screen needs from Rust

- For each bot, Default too: the path of its own folder once it is made, and nothing before that.
- With a new chat: that its folder is the bot's own, or which of the four reasons stopped it.
- Today the line in the chat shows only when `bot.folder` is set. It must also show for the bot's own folder.

`BotSettings` already turns the home folder into `~`. The folder chip, its menu and both tooltips (chip and Work folder row) need the same, so it becomes one shared function.

## Checks for PR 2

- [ ] The three row states, and focus on `Choose another…` after `Use bot’s folder`
- [ ] The delete box with no folder, one and both
- [ ] The four reasons, for a bot with and without a project folder
- [ ] No text, tooltip or label has a full home path
- [ ] No sideways scroll at 1200, 700 and 420 px, also with a 40 letter folder name
- [ ] Real-app pictures of Bot settings, New bot, the delete box and the empty chat

Checked on the mock: no sideways scroll at 1200, 700 and 420 px, also with a 40 letter name; buttons 32 px high with a mouse. At 420 px a very long name is cut with `…` in the row, and the tooltip and the delete box show it in full. Not checked: touch and Claude's empty chat.
