# S35: Every bot has its own folder

Status: draft · Owner: Engineering Lead · PR: — · Plan step: after S33

## Goal

Every bot has a folder of its own from the start, so a new chat can work with files without choosing a folder first. The owner can still point a bot, or one chat, at a real project folder.

Owner's words (2026-12-23): "ให้บอตทุกตัวมีโฟลเดอร์ของตัวเอง".

## Today (main 6ba981ae)

- `chat_new` uses the folder the owner chose, else the bot's `folder`, else none. With none the chat is text only: no files, no commands.
- A bot's `folder` is empty until the owner chooses one in Bot settings.
- One engine holds a real folder (S17): the second engine gets `folder_in_use`, and a bot chat then starts with no folder.

## Decisions (Engineering Lead; reviewers may object)

1. **Place:** `~/Thoth/Bots/<bot name>`. The owner can see it in Finder. The app's data folder cannot be used, because the folder guard refuses it. Documents and Desktop are not used, because macOS asks for permission there.
2. **Every bot:** new bots, bots that exist today with no folder, and Default. Default uses its own folder only when it would have had none and the owner did not choose "No folder"; its last used folder still comes first.
3. **Order for a new bot chat:** the owner's choice in the chat, else the project folder set for the bot, else the bot's own folder. "No folder" in the chat still means text only.
4. **Made at the first chat that needs it**, not at start-up and not when the bot is saved.
5. **Renaming a bot does not move its folder.** Its chats are tied to the path.
6. **Deleting a bot keeps the folder and its files.** The delete box says so and names the folder. This is today's rule for work folders.
7. **A bot reaches no more than a folder chat reaches today.** No wider access, no shared folder between bots, no "whole Mac" switch. Those are separate stories.

## Acceptance criteria

### Making the folder
- [ ] A bot with no project folder: its first chat makes the folder (0700) and works in it. The path passes the same guard as any chat folder, at creation and at every send.
- [ ] The app records which folder belongs to which bot id. It is never worked out again from the name, so a rename cannot point a bot at another folder.
- [ ] A folder the app did not make for this bot is never taken over, even when it has the right name. The next free name is used (`Code reviewer 2`), compared the way macOS compares names (case and Unicode form).
- [ ] A bot name that is no safe folder name (`/`, `:`, a leading dot, control characters, a name the guard bans such as `.git` or `x.env`, or too long) gives a safe name, never a path outside `~/Thoth/Bots`.
- [ ] `~/Thoth` or `~/Thoth/Bots` that is a link, a file or another user's: nothing is made; the chat starts with no folder and says why.
- [ ] A bot's own folder that is gone is made again, empty. One that was replaced by a link or a file is refused.
- [ ] Two first chats of one bot at the same time make one folder.
- [ ] Tests and test apps never touch the real `~/Thoth`: the root can be set in a debug build only.

### Two engines
- [ ] A bot that has chats with Codex and with Claude can use its own folder with both, or the second one says in one line why it has no folder. Security decides which (question 1).

### Screen
- [ ] Bot settings shows the bot's own folder by default, with one way to choose a project folder and one way back. Few, quiet buttons.
- [ ] The New bot page says in one line where the bot keeps its files.
- [ ] The path is shown with `~`, never the full home path.
- [ ] Real-app pictures are approved by the owner before the merge.

### Nothing else changes
- [ ] Chats made before this story keep the folder they have, or none.
- [ ] `bots.json` written by today's app still loads. What an older app does with a file from the new one is written down.
- [ ] Deleting a bot leaves its folder and files byte for byte the same.

## Questions for review

1. **Security:** may both engines share a bot's own folder? S17 approach 9 allows it once each side cannot write files the other runs or obeys (`.codex/`, `.agents/`, `.claude/`, `.mcp.json`, `AGENTS.md`, `CLAUDE.md`). Is that true for both on main now? If not, what is missing?
2. **Security:** bots that are text only today will be able to edit files and run commands in their own folder without asking (no network). Is anything needed beyond today's folder-chat rules, also for the web search a Codex folder chat has?
3. **UX/UI:** the words and the row in Bot settings, the New bot line and the delete box.
4. **Dev 2:** where the record of the folder lives (a key in `bots.json`, or a file of its own), given that the reader refuses unknown keys.

## Out of scope

- Wider access outside the folder, per bot or for the whole Mac
- A folder shared by all bots
- Moving files between bots, or moving a bot's folder

## Tasks

- [ ] PR 1, Rust: make, record and use the folder; tests; no screen change
- [ ] PR 2, screen: Bot settings, New bot, delete box
- [ ] User test in the built app, at most 3 real engine calls
- [ ] Retro

## Numbers

| Measure | Value | Source |
|---|---|---|

## Reviews

| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log

- 2026-12-23: created (draft) at the owner's request. Code starts after the review and after I84.
