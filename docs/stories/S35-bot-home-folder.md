# S35: Every bot has its own folder

Status: ready · Owner: Engineering Lead · PR: #352 (story) · Plan step: after S33

## Goal

Every bot has a folder of its own from the start, so a new chat can work with files without choosing a folder first. The owner can still point a bot, or one chat, at a real project folder.

Owner's words (2026-12-23): "ให้บอตทุกตัวมีโฟลเดอร์ของตัวเอง".

## Today (main 6ba981ae)

- `chat_new` uses the folder the owner chose, else the bot's `folder`, else none. With none the chat is text only: no files, no commands.
- A bot's `folder` is empty until the owner chooses one in Bot settings.
- One engine holds a real folder (S17): the second engine gets `folder_in_use`, and a bot chat then starts with no folder.

## Decisions (Engineering Lead; reviewers may object)

1. **Place:** `~/Thoth/Bots/<bot name>`. The owner can see it in Finder. The app's data folder cannot be used, because the folder guard refuses it. Documents and Desktop are not used, because macOS asks for permission there.
2. **Every bot:** new bots, bots that exist today with no folder, and Default. Default uses its own folder only when it would have had none and the owner did not choose "No folder"; its last used folder still comes first. Default comes with PR 2, not PR 1.
3. **Order for a new bot chat:** the owner's choice in the chat, else the project folder set for the bot, else the bot's own folder. "No folder" in the chat still means text only.
4. **Made at the first chat that needs it**, not when the bot is saved. Opening the app is not a use: the chat Default opens at start-up makes no folder of its own and starts nothing in it (no folder process, no MCP server) until the owner sends the first message. Every new Default chat that would use its own folder waits the same way. An MCP server is a program that runs outside the sandbox, and only its calls ask, not its start.
5. **Renaming a bot does not move its folder.** Its chats are tied to the path.
6. **Deleting a bot keeps the folder and its files.** The delete box says so and names the folder. This is today's rule for work folders.
7. **A bot reaches no more than a folder chat reaches today.** No wider access, no shared folder between bots, no "whole Mac" switch. Those are separate stories. **What that means today:** a Codex folder chat writes only in its folder, but it can read most files on the Mac without asking (S10, security rule 1): other projects and other bots' folders too. Not readable: the protected names in the home folder, the app's data and `.env` files in the chat's folder. macOS still guards Documents, Desktop and Downloads. A Claude chat reads only its own folder. With this story every Codex bot gets that reach without the owner choosing a folder, and the owner accepted that on 2026-12-23. The screen and the change log say it plainly.
8. **"Last used folder" never means a bot's own folder.** `last_folder()` takes the newest folder of any chat, so without this Default would walk into a bot's folder, and read what that bot wrote while it has the owner's MCP servers. It is skipped by place, not only by the list: `~/Thoth/Bots`, anything in it and any folder above it.
9. **The record is a file of its own**, `bots/homes.json` (version, bot id to full path), under the same lock as the other bot stores. A new key in `bots.json` would make an older app refuse the whole file, and every bot chat would lose its bot.
10. **One engine per folder stays (S17)** for a bot's own folder too. The second engine's chat has no folder and says why. Sharing is a separate PR, after Security's conditions for it are met.

## Acceptance criteria

### Making the folder
- [ ] A bot with no project folder: its first chat makes the folder (0700) and works in it. The path passes the same guard as any chat folder, at creation and at every send.
- [ ] The app records which folder belongs to which bot id. It is never worked out again from the name, so a rename cannot point a bot at another folder.
- [ ] `homes.json` that cannot be read or is not what the app writes: no folder is made and none is guessed; the chat starts with no folder and says why.
- [ ] Every read of `homes.json` checks that each path is exactly one level under `~/Thoth/Bots`, has no `.` or `..`, and belongs to one bot only. The file is 0600 with a size cap, read and written the way the other bot stores are. No file yet is not an error.
- [ ] "Last used folder" skips `~/Thoth/Bots`, everything in it and every folder above it, for every caller; also after the bot is deleted and when `homes.json` cannot be read. Choosing one by hand still works.
- [ ] The folders are made one level at a time from the home folder the system gives, without following a link at any level (no `create_dir_all`). `~/Thoth` and `Bots` made by the app are 0700 too. Ones that exist are accepted when they are the owner's and nobody else can write in them.
- [ ] A folder the app did not make for this bot is never taken over, even when it has the right name. The next free name is used (`Code reviewer 2`), up to a fixed number of tries. The file system decides what is taken: `mkdir` says the name exists, so it is not ours. The app has no name comparison of its own.
- [ ] The folder name keeps only letters, combining marks (Thai vowels and tone marks), digits, spaces, `-` and `_`, trimmed and cut to a length the file system takes, on a whole character. Nothing left gives `Bot`. **No dots**: that closes `.git`, `x.env`, `AGENTS.md` and `Reviewer.app`, which macOS would treat as an app. Tests cover `ผู้ช่วยโค้ด` (unchanged), invisible and direction-changing characters, and `../x`.
- [ ] `~/Thoth` or `~/Thoth/Bots` that is a link, a file or another user's: nothing is made; the chat starts with no folder and says why.
- [ ] A bot's own folder that is gone is made again, empty. One that was replaced by a link or a file is refused.
- [ ] Two first chats of one bot at the same time make one folder, also from two copies of the app: choosing the name, making the folder and writing the record happen under one hold of the bot stores' lock. A stop between the two leaves a folder that no bot takes over. A bot that is gone or being deleted makes none.
- [ ] A bot in its own folder starts none of the owner's MCP servers, whether the bot chose them or not (I84 is merged first).
- [ ] A chat made in a bot's folder that could not be tied to its bot, and could not be removed, gets no MCP server or does not open.
- [ ] Tests and test apps never touch the real `~/Thoth`: a debug build takes the root from `THOTH_DEV_BOT_ROOT`, and with no value it makes no folder at all. A release build does not have the variable.
- [ ] Test rule: try the app only as a debug build with `THOTH_DEV_BOT_ROOT` set. A release build takes the home folder from the system account, not from `HOME`, so it writes the real `~/Thoth` even under a made-up `HOME`. A release build is for the owner's own trial only.

### Default (PR 2)
- [ ] Default is text only today when it has no folder. With its own folder it becomes a folder chat: it can edit files and run commands there. A Codex chat in it also gets the MCP servers set up in Codex (not the ones added in Thoth's Settings), which ask before a tool is used; a Claude chat in it gets the ones added in Thoth's Settings (F8). The change log and the screen say so.
- [ ] Opening the app, with nothing sent, makes no folder for Default, starts no process in it and starts no MCP server for it (decision 4). This is about Default's own folder; a start-up chat in the last used folder works as it does today.
- [ ] MCP calls keep today's rule: a card for each call, except the same tool with the same arguments after the owner chose "Allow for this chat".
- [ ] When Default's folder cannot be made at the first message, the message is not sent and stays in the text box, with the reason. The owner can choose a folder or send again as text only.
- [ ] "No folder" is still today's text-only chat.

### Two engines
- [ ] A bot's own folder is held by one engine at a time (decision 10). A chat with the other engine starts with no folder and says why in one line.

### Screen
- [ ] It follows `docs/design/S35-bot-folder/README.md` (branch `uxui/s35-bot-folder`, f5058fa3), whose mock pictures of Bot settings, New bot and the delete box the owner approved on 2026-12-23.
- [ ] Rust gives the screen the path of each bot's own folder once it is made, and for a new chat either "this is the bot's own" or one fixed reason. The five reasons are in the spec. Never a raw error. For a Default chat with no message yet: that it will use its own folder, and the path if it is made. Asking makes and starts nothing.
- [ ] Bot settings shows the bot's own folder by default, with one way to choose a project folder and one way back. Few, quiet buttons.
- [ ] The New bot page says in one line where the bot keeps its files.
- [ ] The empty Codex folder chat no longer says "It asks before it goes outside the folder", which is not true for reading. It says that Codex can read other files on this Mac and asks before it changes one outside the folder. This holds for every Codex folder chat, not only bots. Nothing says that bots cannot read each other's files.
- [ ] The path is shown with `~`, never the full home path.
- [ ] Real-app pictures are approved by the owner before the merge.

### Nothing else changes
- [ ] Chats made before this story keep the folder they have, or none.
- [ ] `bots.json` written by today's app still loads. An older app ignores `homes.json`: a bot with no project folder is text only there, and chats already made still open.
- [ ] Deleting a bot removes its `homes.json` entry.
- [ ] Deleting a bot leaves its folder and files byte for byte the same.

## Questions for review

1. **Security:** may both engines share a bot's own folder? Answered: not yet, see decision 10.
2. **Security:** editing files and running commands without asking, for bots that are text only today? Answered: yes, after I84 and the owner accepted what a Codex bot can read (decision 7). The cached web search needs nothing more. Default is fine under the conditions above.
3. **UX/UI:** answered, see the design spec. The owner approved the mock pictures of Bot settings, New bot and the delete box on 2026-12-23.
4. **Dev 2:** answered, see decisions 4, 8 and 9.
5. **Owner:** may every Codex bot read files outside its own folder without asking (decision 7)? Answered 2026-12-23: yes, the same as today's folder chats.

## Out of scope

- Wider access outside the folder, per bot or for the whole Mac
- A folder shared by all bots
- Moving files between bots, or moving a bot's folder

## Follow-ups (Security; none blocks)

- F1: keep a Codex chat from reading other bots' folders, once an offline test shows that the narrower rule wins. It becomes a blocker if any text says bots cannot read each other's files.
- F2: let both engines share a folder (I88 and its conditions first).
- F3: notice a bot's folder that was swapped for another real folder; today only the path is compared.
- F4: warn when a project folder is `~/Thoth`, `~/Thoth/Bots` or another bot's folder.
- F5: `THOTH_DEV_BOT_ROOT` must be a full path that passes the guard, with a test that a release build does not contain the name.
- F6: Claude refuses a folder on a disk that tells upper and lower case apart; the screen needs a reason for it.
- F7, known limit: in a Codex chat's folder, commands are kept from `.env` files, `*.env.*` files and folders named like that. A folder named `.env` or `real.env` is not covered, because `.env/` is often a Python virtual environment.
- F8 (done): a Claude chat of Default in its own folder has the MCP servers added in Thoth's Settings, with the same check of which bot it is (`owners_servers`).
- F9: refuse a new-chat request that asks for the own folder and also names a folder or the last one. The screen never sends this.
- F10 (UX/UI): better next steps in the lines for a folder with a refused path and for a folder that can't be found, and name the chat's engine where the screen turns an unknown reason into words.
- F11, known limit: the line saying why a chat has no folder lives in the screen. It stays until that chat's page is closed and does not come back after that. Accepted; keeping it would need a Rust change.

## Tasks

- [x] PR 1, Rust: make, record and use the folder for bots (not Default); skip it as last used folder; tests; no screen change (#354)
- [x] PR 2, screen: Bot settings, New bot, delete box; Default's own folder (#358, merged 2026-12-23 as `9ffc271c`)
- [ ] User test in the built app, at most 3 real engine calls: 2 of 3 used, both passed (Codex 1, Claude 1). The third was not used: a Codex chat takes MCP servers only from the user's own Codex config, so no test server could be added. **A real MCP tool card in a Codex chat of Default has not been tried; the owner accepted that.**
- [x] Retro (`docs/retro/2026-12-23-s35-bot-folders.md`)

## Numbers

| Measure | Value | Source |
|---|---|---|
| Lines, PR 1 (Rust) | +599 / −27 in 13 files | #354 |
| Lines, PR 2 (screens and Default) | +719 / −112 in 31 files | #358 |
| Tests after merging `main` | vitest 1085/1085 | #358 |
| Tests before that merge | `cargo test --lib` 1205 passed, 7 ignored; Playwright WebKit 250/250 | #358 |
| App JS and CSS, gzip | 194,901 to 196,615 bytes | #358 |
| Cost of a new bot chat | one lock hold, at most two `mkdir` for the levels, one read of `homes.json` | #354 |
| Follow-up PR | vitest 1086/1086, Playwright WebKit 260/260; JS and CSS gzip 198,706 to 198,737 bytes (+31) | follow-up PR |
| New dependencies | none | |

## Reviews

| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security (story) | The plan stands; conditions B1 to B12 added | f5e53ceb | report kept with the team until I88 is fixed |
| Security (PR 1) | Pass, B1 to B10 met; Low follow-ups only | 70d5b297 | #354 |
| Tester (PR 1) | Pass on macOS | 70d5b297 | #354 |
| Security (PR 2) | Pass | 4c00cf74 | #358 |
| UX/UI (PR 2) | Pass | 9dfad029 | #358 |
| Tester (PR 2) | Pass, no blockers | 9dfad029 | #358 |

## Log

- 2026-12-23: created (draft) at the owner's request. Code starts after the review and after I84.
- 2026-12-23: Dev 2 read the story against the code. Added: `homes.json`, the debug root, bot folders skipped as last used folder, Default moved to PR 2.
- 2026-12-23: UX/UI's spec and mock pictures are in. Added a fifth reason for a chat with no folder.
- 2026-12-23: Security read the story against the code. B1 to B12 are in the decisions and criteria, F1 to F6 in Follow-ups. Default no longer makes its folder at start-up.
- 2026-12-23: the owner accepted that Codex bots can read outside their folder, and approved the mock pictures.
- 2026-12-23: UX/UI's spec updated (f5058fa3): true wording for what Codex can read, and Default before its first message. Story ready.
- 2026-12-23: PR 1 (Rust). No owner MCP server in any chat in a bot's folder, by where the folder is (also one the owner picks by hand). Change log: a Codex bot can read most files on this Mac outside its own folder without asking; the screen wording comes with PR 2.
- 2026-12-23: PR 2 (screen and Default). Default gets its own folder at its first message: it can then edit files and run commands there without asking. In Codex chats only, it can use the MCP servers set up in Codex (not the ones added in Thoth's Settings) and asks before it uses a tool. Codex can read most files on this Mac. A folder chat whose folder can't be used says so, in both engines. Still open: real-app pictures and the owner's approval of them.
- 2026-12-23: follow-ups after review: the two lines about servers added in Thoth's Settings now say Claude and a project folder the owner chose (Codex reads its own config, not that list); the line in Default's Codex chat says its servers come from the Codex setup; a chat sent with no folder keeps the reason on screen. Retro written. Real engine calls: 2 of 3, see Tasks.
- 2026-12-23: the owner approved #358 and accepted that a real MCP tool card in a Codex chat of Default has not been tried. #358 merged as `9ffc271c`.
- 2026-12-23: F8. Default's Claude chat in its own folder now gets the MCP servers added in Thoth's Settings, asking before each tool call. No other chat in a bot's folder gets any.
