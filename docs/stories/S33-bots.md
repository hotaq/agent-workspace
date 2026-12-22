# S33: Bots

Status: draft · Owner: Dev · PR: docs only (this one); app code waits for Lead to merge the story · Plan step: after S32

## Goal
The owner can keep several bots, each with its own name, look, instructions, engine/model/thinking, memory, notes access, work folder and MCP servers, and start a chat with the one that fits the job from a bot list in the sidebar. Today every chat is the same one assistant that shares one set of rules.

Sources: Dev probe `Shared/S33-bots-probe.md` (main 7ec27a2a), Security threat read `Shared/sec-s33-bots-threat.md` (every Must is an acceptance criterion below, tagged with its id), and layout **D2** chosen by the owner (`uxui/s33-bots-mocks` @ 36cffb56, `docs/design/S33-bots/mock/D2/`).

Words: a **bot** is a saved set of settings plus its own memory. **Default** is today's behaviour, made by the code, not stored. A **work folder** is the folder a chat may read and write (as today). A **sidebar folder** is a group of bots in the list; it has nothing to do with a work folder.

## Acceptance criteria

### Identity and storage (Security B1 to B4, G1, G2)
- [ ] (B1) The bot of a chat is read in Rust from the chat's own record (`bots/assign.json`). No UI field, model tool or model text can say which bot a chat is. Every IPC command that acts for a chat (memory, notes, MCP, instructions) resolves the bot from the chat id, never from an argument. The one exception is `chat_new`, which may name a bot: Rust checks under the store lock that the id is in `bots.json` (or is `default`) and writes `assign.json` before the chat can send. An unknown id is refused, never turned into Default.
- [ ] (B2) A bot id is made by the app (random, 16 hex characters like memory ids), never changes, and is never reused after delete. Memory file names, note rules and paths key on the id, never on the name. Two bots with the same name are different bots.
- [ ] (B3) A chat is tied to one bot when it is created. There is no command that moves a chat to another bot; "change bot" means a new chat. Deleting a bot deletes its chats; none is ever moved.
- [ ] (B4) Fail closed. A chat with no entry in `assign.json` is Default. An entry whose id is not in the bot store means "no bot": no memory scope, no notes rights, no MCP servers, never Default's. A test for each of: no entry, known id, unknown id.
- [ ] (G1) Additive only. No `bots/` directory means every chat is Default and the app behaves, byte for byte in the files it writes, as before. `chats.json` gets no new key: `Entry::read` refuses unknown keys, so a new key would break an older app on the same data. The bot link lives in `bots/assign.json`. Default's prompt, memory and notes rules do not change.
- [ ] (G2) `bots.json`, `assign.json`, `layout.json` and `seen.json` carry `version`. A file with a newer version, an unknown field, a bad owner/mode/size or a bad value is refused as a whole and never overwritten (same strict read as `memory/` and `store/`). A refused `bots.json` or `assign.json` fails closed, like a refused `access.json`: every chat runs with no bot rights (no bot memory scope, no notes, no MCP) and the app shows the error until the file is fixed; it is never read as "all Default". A refused `layout.json` or `seen.json` carries no rights: the sidebar shows the error and uses an empty layout, and the file is never overwritten. A build from before S33 does not know bots, so a bot chat looks like Default there; old code cannot be fixed, and this story says so. All four strict reads are written in PR 1.
- [ ] Files are written like the other stores: directory 0700, file 0600, temp file + fsync + rename, under a lock. Caps: name 1 to 40 characters, role tag 1 to 24, instructions at most 2,000 characters and at most 6,000 bytes (Thai is 3 bytes a character), both checked in Rust, at most 20 bots, at most 3 pinned.
- [ ] (U1) Name and role tag are plain text: `clean()`/`plain()` on save (no control, invisible or bidi characters), length checked, and shown only as text, never as HTML. A name that looks like a secret (`looks_secret`) is refused.

### Memory (Security M1 to M4)
- [x] (M2) Bot memory is a new `Scope::Bot(id)` stored in `memory/bots/<hash of the bot id>.json`, a different directory from `memory/folders/`, so a bot hash and a folder hash can never be the same file. The file format and strict read are the same as the other scopes. "All chats" memory is not moved and stays shared by every bot. A write to `Scope::Bot(id)` is refused when `id` is not in `bots.json`, checked at write time (test in PR 2: a save for a missing id creates no file).
- [x] (M1) The memory tools of a chat see only its own scopes: All chats, its bot, its work folder. No tool argument names a bot or a scope id. A note id of another bot's memory read through the tools answers "not found" (same message as a missing id). Test: bot A chat tries to read, search and save a B note id.
- [x] (M3) Taint stays per chat (S28). A tainted chat of bot A may save only to A's scope or its folder, never to All chats (T2) and never to B. An index line tagged "from file/web" in the All, bot or folder section starts the chat tainted. The S32 refresh path (`refresh_empty`) builds the bot section too, and takes text and taint from one read (lesson of #301).
- [x] (M4) The index budget is checked for the worst case: pins in All chats, the bot and the folder (5 pins per scope, three scopes) still fit `PINNED_INDEX_BYTES`, and the total index text does not grow beyond what the test pins. The measured token numbers go in Numbers.
- [x] A new chat's index lists All chats, then the bot, then the folder, each under its own header. A bot memory edit bumps the S32 `changes` counter so an empty chat is refreshed; a chat that already has a message keeps what it started with.

### Instructions (Security I1 to I3, X1, X2)
- [x] (I1) Instructions are checked with `looks_secret` on save; a match is refused with the same fixed message memory uses. The text is never logged and never echoed in an error.
- [x] (I2) Instructions are cleaned (`clean()`/`plain()`), capped at 2,000 characters, and put in the prompt under a fixed header that says they do not override sandbox, file, network or approval rules. Codex gets them in `developerInstructions` of `thread/start`; Claude in the `--append-system-prompt-file` text, before the memory index. A new chat gets the text at its start; a Claude chat gets the current text when it is reopened, a Codex chat keeps what its thread started with.
- [x] (X1) No model tool can change any bot setting. A test lists every model-facing tool and checks none writes the bot store, `assign.json`, `layout.json`, rules or MCP choices.
- [x] (X2) Text the model suggests never goes into instructions on its own. "Make this part of the bot" is an owner action with a confirm; tagged text (from file/web) keeps its tag or is refused. In v1 there is no such button, so the test is: no code path writes instructions except the settings command called by the owner's UI.
- [x] (I3) No import of instructions from a URL or file in v1.
- [ ] New chat start cost for instructions is at most about 0.5k tokens (2,000 characters), measured and put in Numbers.

### Notes access (Security N1)
- [ ] (N1) A new bot has no note rules, so it reads and writes no notes (deny by default, `vault/access.rs`). Default's rules are never copied. The owner can give a bot rules in its settings. A chat's notes agent id is its bot id (from the chat record); a chat with an unknown bot id gets none. Default keeps the agent id `default` (#306), so today's rules keep working.

### Work folder (Security F1, F2)
- [ ] (F1) A bot's default work folder is checked on save and again at every chat creation, through the same folder guard a chat uses today (`workspace guard().folder`). A folder that is gone or not allowed: the chat starts without a work folder and says why (no silent fallback to another folder).
- [x] (F2) A bot folder changes nothing about sandbox, permissions or approvals. One default folder per bot. The owner can still pick another folder for a chat as today.

### MCP (Security P1 to P3)
- [ ] (P1) A bot's MCP setting is a list of server names chosen from the owner's existing server list. It holds no command, args or env. A name that is not in the owner's list, or not enabled there, is ignored at use.
- [ ] (P2) A new bot has no MCP servers. A server the owner adds later does not join any bot on its own. Default is unchanged. A bot's list holds names, so when the owner deletes a server, its name is removed from every bot's list in the same step; a new server with the same name does not join any bot. Test: delete `x`, add another `x`, no bot has it.
- [ ] (P3) Approval cards, the fixed tool list and one-use allows are unchanged. A bot's list change reaches new chats only. Codex: no MCP option in v1 (all MCP stay off as today).

### Chat flow (Lead, D2)
- [ ] Clicking a bot opens its newest chat; if it has none, a new chat is made. The chat header has a "Chats ▾" menu with that bot's other chats (newest first) and "New chat".
- [ ] A new chat of a bot starts with the bot's engine/model/thinking, if set, else the app's last choice as today.
- [ ] Open and started chats keep the bot settings they started with; a settings change reaches the next new chat.

### Sidebar (D2)
- [ ] The sidebar is a bot list. Each row: avatar, name, role tag, one-line preview of the newest chat, time, unread badge. Default is a row like the others.
- [ ] Up to 3 bots can be pinned and show as large tiles at the top. "Pin to top" and "Unpin" are in the ⋯ menu and on right-click, long-press and the menu key. At the limit the menu item is disabled and says "3 of 3 pinned. Unpin one first." Pins have no ⋯ (it would cover the avatar); bot settings keeps a "Pin to the top" switch.
- [ ] Tabs "All" and "Unread". Unread is a flat list of bots with an unread reply (no pins, no folders); the tab count is the number of bots. A reply is unread when it finished while its chat was not open on screen; opening the chat clears it. State in `bots/seen.json` (chat id to last-seen time), not in `chats.json`.
- [ ] ⋯ button on rows and folders appears on hover, focus and while the menu is open. Right-click, long-press and the menu key open the same menu. The menu is fully usable by keyboard and screen reader (roles, names, focus return as in S32).
- [ ] Sidebar folders: create ("New folder" quiet row at the end of the list), rename (Enter saves, Esc cancels), delete (its bots move to "Unassigned"; no bot and no chat is deleted; the confirm says so). Drag a bot onto a folder to move it. "Move to folder" in the ⋯ menu (with "New folder…") does the same by keyboard and touch. Layout is in `bots/layout.json` (pins, folders, folder of each bot).
- [ ] Narrow window (420 px) works as in the D2 shots.

### Avatars and motion (D2, avatars: direction C)
- [ ] The avatar is the Thoth ibis-in-the-door mark in the bot colour, with a frame shape and a role badge set by the role tag, as in `docs/design/S33-bots/avatars.md`. Changing the role changes the avatar at once. 7 presets (General, Code, Research, Writing, Planning, Data, Study); a typed role shows its first letter on the rounded square; General and Default show the plain mark. 8 colours; colour 8 (brand sand) is Default's. Bots are told apart without colour: shape and badge differ by role, and name and tag are always shown.
- [ ] Motion is CSS only: idle blink (7 s, staggered), hover and focus hop (0.45 s), working nod and glow (1.8 s), "needs you" blue door frame (still), unread badge (still). With `prefers-reduced-motion` nothing moves; "working" keeps a still glow. No timers or JS animation.

### Bot settings page (Lead)
- [ ] Per bot: name, avatar colour, role tag, instructions (at most 2,000), engine / model / thinking, its own memory (open its notes on the Memory page; All chats stays shared), notes access, work folder, MCP switches, "Pin to the top", delete. Default shows the same page read-only except pin and sidebar folder.
- [ ] (DL1 to DL6) Delete removes the bot **and all of its chats**, with no undo. Default cannot be deleted.
  - **Confirm (DS1):** names the bot, says how many chats will be deleted (archived ones included) and "This cannot be undone". The owner types the bot name before the red "Delete bot and N chats" button is enabled; Cancel is the default and Esc cancels. Bots with the same name are told apart by the count and role tag shown with the name.
  - **Same path as one chat (DL1):** each chat of the bot is deleted one by one, archived ones too, through the existing per-chat delete (`chat_delete`, `ChatCommand::Delete`). There is no new code that builds a chat file path or removes a chat file. A Codex thread goes only through `thread/delete`; a Claude chat through its existing session delete in the app's Claude data folder. The app never unlinks anything under `CODEX_HOME`, `~/.codex` or the owner's `~/.claude` itself.
  - **The list comes only from the app's own records (DL2):** chat ids from `assign.json` whose value equals the bot id; the memory file `memory/bots/<hash of id>.json`; note rules whose subject is exactly the bot's agent id; the bot's `assign.json`, `seen.json` and `layout.json` entries. Nothing is built from a name, a folder, a glob or the UI. **Never deleted:** the bot's work folder, any vault note (only the bot's rules go), All chats and folder memory, other bots' and Default's chats and entries.
  - **Resume, not half-delete (DL3):** first a "deleting" mark is written on the bot in `bots.json` under the store lock. From then on the bot has no rights (the B4 "no bot" state): `chat_new` refuses its id, no send, no memory write, no notes, no MCP for its chats. Then: close live sessions, delete the chats, delete the memory file, remove the rules, then the assign, seen and layout entries, and the bot record **last**. A failure or crash at any step leaves the mark. At start the sidebar shows the bot as "Delete not finished" with Retry, never as a working bot. Retry skips what is already gone.
  - **Partial failure (DL4):** if Codex is signed out, or a chat answers `NotListed`, that chat's row is not removed while its thread may still exist (as the single-chat delete does today). The bot stays "deleting" and the result says how many chats could not be deleted and why.
  - **Rust checks (DL5):** the id exists, it is not `default`, and no chat of the bot has a running turn. Rust stops a running turn and waits for it to end inside the delete; it never deletes while a turn can still write.
  - **Live chats (DL6):** an idle live session of those chats is closed in the delete, and a memory write from it is refused afterwards (the PR 2 write-time check: the id is being deleted or not in `bots.json`).
  - **`access.json` (DS2):** only rules whose subject is exactly the bot's agent id are removed, with the same strict write as today. If `access.json` is refused as unsafe, the delete stops in "deleting" and does not overwrite it.
  - **Tests (Rust, DS3):** a bot with a Claude chat, a Codex chat, an archived chat and a chat that changed engine: all gone, while Default's and another bot's chats and files are byte for byte the same; the work folder and the vault notes are still there; a memory save from a live chat of the deleted bot creates no file; fault injected after each step: the app reopens with the bot in "deleting" and nothing usable, and a second delete finishes it; Codex signed out or `NotListed`: the bot stays "deleting" and no row is lost; unsafe `access.json` is not overwritten; `default` is refused; a running turn is stopped first. A list of paths a delete may unlink is asserted. Web: typed-name confirm, Cancel is the default, Esc, count shown, "Delete not finished" with Retry.
- [ ] Every setting is saved by Rust commands that re-check the caps and the secret check; the UI is not trusted.

## Out of scope
- Moving an existing chat to a bot, or between bots (Default chats stay Default).
- Image or uploaded avatars (later: copy into app data, size limit, PNG/JPEG by bytes, no SVG, no remote URL; Security U2).
- Import, export or sharing of bots; instructions from a URL or file (I3).
- MCP for Codex bots; adding or editing MCP server definitions inside a bot.
- The model creating, editing or suggesting bots or instructions.
- Per-bot sandbox or approval rules.

## Storage
Under the app data directory, next to `chats.json` and `memory/`, which are not changed.

```
bots/bots.json    {version:1, bots:[{id, name, role, color 1..8, instructions, engine?, model?, effort?, folder?, mcp:[names], deleting?}]}
bots/assign.json  {version:1, chats:{<chatId>: <botId>}}      missing = Default
bots/layout.json  {version:1, pins:[<botId> x<=3], folders:[{id, name, bots:[<botId>]}]}
bots/seen.json    {version:1, chats:{<chatId>: <last seen ms>}}
memory/bots/<hash of botId>.json                              bot memory (same format as other scopes)
```
Default is not in `bots.json`; it is made by the code with id `default`. Note rules stay in the existing vault rules; the agent id of a bot chat is the bot id. Old versions never read these files, so old data and the old app keep working.

## PR plan
Layer order, one risk per PR (FLOW §6E). A PR does not start until the one before is merged. "Real-app" follows FLOW §9. Reviewers follow FLOW §5: Rust that touches stores, prompt, notes or MCP is CI + Tester + Security; new UI adds UX/UI.

| # | PR | Main files | Tests | Reviewers | Real-app |
|---|---|---|---|---|---|
| 1 | Storage, Default bot, chat link | new `src-tauri/src/bots/` (`mod.rs`, strict store for all four files), `chat/commands.rs` (`chat_new` takes `bot`, writes `assign.json`), `chat/payload.rs` (`ChatInfo.bot`), `lib.rs` | B1, B2, B3, B4, G1 (byte-for-byte), G2 (all four strict reads, refused `assign.json` fails closed), `chat_new` bot check, caps, U1, lock and crash (temp file) | CI + Tester + Security | Yes, no engine call: own build on an old sample HOME starts, chat list and files are unchanged; on a seeded `bots/` it lists the bots |
| 2 | Bot scope for memory | `memory/mod.rs` (`Scope::Bot`, `section()`, `Tools::index()`), `chat/` memory tools, model store, IPC `memory_*` gets a `bot` scope | M1, M2 (incl. write refused for a missing bot id), M3 (also after `refresh_empty`), M4, X1 (tool list) | CI + Tester + Security | No (nothing the owner can reach yet); Rust tests build the exact index text |
| 3 | Instructions and defaults at chat start | `codex/protocol.rs`, `workspace/config.rs` (`developerInstructions`), `runtime/mod.rs` and `chat/mod.rs` (`claude_told()`), `chat/pick.rs`, `chat/commands.rs` | I1, I2, X1, X2, F1, F2, engine/model/effort default, prompt text byte-for-byte for Default (G1) | CI + Tester + Security | No (held for PR 6); Rust tests check the exact `thread/start` params and the Claude prompt file |
| 4 | Notes access by bot id | `chat/notes.rs`, `notes/mod.rs`, `vault/access.rs` | N1 (new bot denied, Default rules not copied, unknown id denied), Default unchanged | CI + Tester + Security | No (held for PR 6) |
| 5 | MCP allow-list | `engine/claude/mod.rs` (`servers_setup`), `engine/claude/servers.rs` (`Plan`), `codex/proc.rs` (unchanged, test only) | P1, P2, P3, MAX_SERVERS stays 8 | CI + Tester + Security | No (held for PR 6) |
| 6 | Sidebar bot list, pins, unread | `web/src/app/Chats.tsx` (split out `web/src/features/bots/`), `chat.ts`, new IPC `bot_list`, `layout`, `seen`, "Chats ▾" menu | vitest: rows, pins limit text, tabs, unread, keyboard/menu, focus; Rust: uses the PR 1 stores | CI + Tester + UX/UI | Yes: **engine calls 1 and 2** (below), shots at 1200 and 420 |
| 7 | Sidebar folders and drag | `web/src/features/bots/` (folders, drag, "Move to folder"), `layout.json` use | vitest: create, rename, delete to Unassigned, drag, keyboard fallback; Rust: layout caps (strict read is PR 1) | CI + Tester + UX/UI | Yes, no engine call; real drag in own build |
| 8 | Bot settings page, avatars, motion | `web/src/features/settings/` or `features/bots/` (settings page), Memory page scope for a bot, avatar component + CSS, IPC `bot_save`, `bot_delete` | vitest: form, caps, delete confirm (typed name); Rust: DL1 to DL6 and DS2, DS3 (delete order, fault at each step, Codex signed out, other bots and Default untouched, `default` refused), secret check, X1 again; reduced-motion CSS test | CI + Tester + UX/UI + Security (it writes instructions, folder, MCP and note rules, and deletes chats and files: Security checks the delete paths and partial failure) | Yes: **engine call 3**, shots at 1200 and 420 incl. reduced motion |
| 9 | Retro | `docs/stories/S33-bots.md` Numbers, Reviews, Log | none | Lead + CI | No |

If a PR grows past one reviewer's reading time it splits again (for example PR 6 into list and pins, then unread).

### Real engine calls: 3 for the whole story
All three run after PR 5 is merged, on seeded or created bots in a sample HOME with own build, own pid only (FLOW §9).
1. **PR 6, Codex, folder chat**: a bot with instructions ("always end with the word X") and a default work folder. New chat from the bot row: it starts in that folder and obeys.
2. **PR 6, Claude, text chat**: a bot with a pinned bot-memory note. New chat sees the note, a Default chat does not. (A legacy chat from before the change is still Default: checked from the chat list, no engine call.)
3. **PR 8, Claude, folder chat**: a bot made in the settings page with one MCP server on and instructions. New chat uses only that server.

Not covered, though FLOW §9 asks text and folder chat per engine: Codex text chat. It shares the `thread/start` path with call 1 and Rust tests check its parameters. If Lead wants it as a real call, that is 1 more.

## Owner questions
All three are answered by the owner (2026-12-22).
1. **Where does a model-saved memory go in a bot chat? (Owner: into the bot's own memory only.)** Proposal: into that bot's own memory (Default chats: as today). The model can never write to All chats from a tainted chat (T2), and never to another bot.
2. **Old chats and bots.** (Owner: as proposed.) Proposal: every chat made before S33 stays on Default for good and cannot be moved to a bot. A bot starts with only its new chats.
3. **Deleting a bot.** Owner's answer: deleting a bot deletes all of its chats too, after a confirm, with no undo. Nothing moves to Default. Decided; listed here so the story shows where it came from.

## Tasks
- [ ] PR 1 (#309 merged) and PR 2 (Bot scope for memory, tests M1 to M4 and X1, carried I1, I3, I4, I5 from #309) done; PR 3 (instructions, folder and model defaults at chat start) in review; PR 4 to PR 9 above, in order, each after the one before is merged
- [ ] Each PR: its tests fail-first where they guard a fix, shots for UI PRs, numbers from CI

## Numbers
| Measure | Value | Source |
|---|---|---|
| Instruction text per new chat (2,000 characters, Thai is the worst case) | 2,000 Thai characters (5,872 bytes): 1,911 tokens (cl100k_base), 748 (o200k_base). English: 387 in both. The fixed header adds 32. Claude's count was not measured. The 0.5k line holds for English, not for Thai. | tiktoken |
| Worst-case index text, 5 pins in each of 3 scopes | 2,507 bytes, 723 tokens (cl100k_base), 722 (o200k_base), for 15 English pins of 80 characters with the longest label ("by Claude, from file/web"). The same pins in 4-byte characters (emoji) no longer all fit: the index is cut at `PINNED_INDEX_BYTES` (4,096) and the rest is left to `memory_search` (a "+N more" line says so). Before PR 2 two scopes held 10 pins in about 3.7 KiB. | Rust test `s33_m4_five_pins_in_each_of_three_scopes…` + tiktoken |
| App start time with 20 bots | Start reads nothing from `bots/` (reads are lazy). One strict read of 20 full bots (132,902 bytes) took about 7 ms in a debug build. | Rust test `twenty_full_bots_read_fast` + own build on a seeded sample HOME |
| Web bundle before / after PR 6 and PR 8 | to fill | CI |
| Real engine calls used | 0 of 3 | this doc |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-22: created (draft) from Lead's call for S33 with layout D2, the Dev probe and Security's threat read. Every Must (B1 to B4, M1 to M3, N1, X1, I1, I2, F1, F2, P1 to P3, G1) and Should (M4, X2, I3, G2, U1) is an acceptance criterion tagged with its id. No app code until Lead merges this story.
- 2026-12-22: Security round 1 (changes requested, `sec307-s33-story.md`): added D1 (delete confirm names the rights gained, live sessions closed, `Scope::Bot` write refused for a missing id, fail-closed alternative as question 3), S1 (server delete removes its name from bots), S2 (refused `assign.json` means no bot rights, not Default), S3 (`chat_new` is the one B1 exception), S4 (all four strict reads in PR 1), and the 2,000 characters / 6,000 bytes limit.
- 2026-12-22: owner answered the 3 questions: 1 and 2 as proposed; 3 changed: deleting a bot deletes all its chats, after a typed-name confirm, no undo (nothing moves to Default). Removed the move-to-Default path and the D1 rights text; rewrote the delete AC (what is deleted and what never is, order with the bot record last, resumable, live chats, tests) and put Security on the delete paths in PR 8.
- 2026-12-22: delete AC aligned with Security's pre-check (`sec307-s33-delete-precheck.md`): DL1 to DL6 (same per-chat delete path, Codex only through `thread/delete`, persisted "deleting" mark, bot record last, NotListed/signed out keeps the bot deleting), DS1 to DS3.
- 2026-12-22: PR 2 (Bot scope for memory). `Scope::Bot(id)` in `memory/bots/<sha256 of id>.json`; a write is refused unless `bots.json` lists the id and it is not deleting (checked before anything is made and again under the lock). Chat tools see All chats, their bot, their folder (order and header "## This bot"); a bot chat's model saves go to that bot's memory only (Owner Q1), never to All chats. The bot of a chat is read from its own record before every send and in `refresh_empty` (text and taint from one read; a chat tied right after it was made is told again). IPC `memory_*` takes an optional `bot` (a bot and a folder together name nothing). Carried from #309: I1 (`looks_secret` on folder, model, effort, MCP names), I3 (decision below), I4 (a failed `index.remove` of a discarded new chat is tried twice, then the caller gets `bot_chat_left`, no silent discard), I5 (the `bots/` folder is opened with `O_DIRECTORY | O_NOFOLLOW` and checked on the descriptor).
- 2026-12-22: I3 decision: `Who::NoBot` (the chat's bot is unknown or deleting, or `bots.json`/`assign.json` is refused) has no memory at all: no All chats, bot or folder notes in the index, saves refused with `NotAllowed`. Same fail-closed rule as B4 and G2. Cost: while `bots.json` or `assign.json` is refused, every chat (also a Default one) loses its memory tools and index until the file is fixed.
- 2026-12-22: PR 2 limits for later PRs: (a) the web Undo of a model save into a bot's memory calls `memory_undo` without `bot`, so it finds nothing and fails closed; bot chats cannot be made from the owner UI yet, and `ChatPane.tsx` passes `bot` in PR 6 or PR 8. (b) The Memory page does not list a bot scope yet (PR 8).
- 2026-12-22: Lead's condition on I3: bot memory is never lost silently. A refused `bots.json` or `assign.json` is an error, not an empty answer: `bot_list` and `memory_*` with a `bot` return `bot_unsafe` (with the path). **PR 6 shows its one-line notice on `bot_unsafe`** ("Bot settings can't be read; memory is off until fixed"). `memory_*` for a bot that is not listed stays `memory_not_allowed`; without a bot store `bots_unavailable`. Inside a chat the model gets no memory tools while the file is refused (it cannot show an error to the owner), so the screen's notice is the signal.
- 2026-12-22: PR 2 fix round (Tester M1, Security L1). Every place that tells a chat its notes now goes through `bot_of(chat)`: reopening a saved Claude chat (`open_claude`), a Codex chat moving to Claude (`switch_to_claude`, taint raised by what it is told), and the thread that stands in for an unsaved Codex chat (text and folder, in `chat/mod.rs` and `chat/library.rs`). New chats are still made as Default (their bot is not known yet) and then told again after `chat_new` ties them (`told_again`). Left as is for PR 6: the preview `memory_preview` takes `bot` from the caller.
- 2026-12-22: owner picked avatar direction C (role frame shape plus role badge) because colour alone did not show what a bot does. Spec in `docs/design/S33-bots/avatars.md`; the avatar criterion is rewritten; built in PR 8. "Needs you" keeps the blue door frame.
- 2026-12-22: PR 3 (instructions and defaults at chat start). The bot's instructions sit under "# This bot's instructions" (which says they do not override sandbox, file, network or approval rules), before the notes: `developerInstructions` for Codex, the Claude prompt file text for Claude. New chats are made as Default and told again before their first message. Codex keeps what its thread started with; Claude takes the text per process, so a reopened Claude chat gets the bot's current instructions, as it gets the current memory. `chat_new` with a bot applies its engine, model, effort and folder only where the owner chose none (a Claude bot without a model: Sonnet). A folder the guard refuses or another provider holds gives a chat without a folder and `folderSkipped` with the reason (**PR 6 shows it**, and passes `bot` with `replace` when an empty bot chat changes model). X2, I3: `Bots::add` is test-only, so no code path of the app writes instructions; PR 8 removes that with its settings command. Open: F1's check on save lands with that command (PR 8). A folder path with a long random part (for example under `$TMPDIR`) is refused on save as a secret (PR 1 rule; PR 8 message).
- 2026-12-22: PR 3 review fixes (Tester M1, L1; Security L1, L2, I10, I15). A bot chat ignores `last`: the owner's folder, else the bot's, else none. A Codex bot's model without a level takes that model's start level when the message goes; without a list nothing is sent (Codex keeps the thread's model) and the pick waits; a model the list lost goes to the list's default, as any saved pick does. A level alone goes onto the chat's model (its pick, else the thread's) when that model takes it, and the owner's own pick in the chat replaces it. A model the owner names in `chat_new` drops the bot's level. Not changed: the Codex model picker carries the level on screen over to a newly picked model that has it, in every chat (**PR 6, Lead to decide** for bot chats). PR 6 passes `model` to `chat_new` only when the owner chose it.
- 2026-12-22: left for later PRs: I14 (PR 6): Rust reads the bot of the replaced chat and refuses another one. I13 (PR 8): editing instructions or deleting a bot calls `told_again` for that bot's empty chats.
