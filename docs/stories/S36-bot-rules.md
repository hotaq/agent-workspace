# S36: Rules for a bot

Status: draft · Owner: Engineering Lead · PR: — · Plan step: after S34

## Goal
The owner tells a bot once how to work ("ต่อไปตอบเป็นภาษาไทยเสมอ", "always run the tests first") and every new chat of that bot follows it. The rules are a short list in the bot's settings that the owner can read, change and delete one by one.

The owner chose direction A on 2026-12-27, with one change: a clear order becomes a rule at once, with Undo, instead of a question each time. Default may have rules too.

## Today (main e915e3b8)
- A bot has one Instructions text (at most 2,000 characters). Only the owner's settings page writes it. Default has none.
- The model has three tools (`memory_read`, `memory_search`, `memory_save`). An order such as "always answer in Thai" can only end up as a memory, which the chat is told is context and not an instruction.
- S33 left out "The model creating, editing or suggesting bots or instructions", and its X1 and X2 say that no model tool changes a bot setting and that text the model suggests never goes into instructions on its own.

## What this story changes in S33
- **X2 stays for text the model wrote.** Such text becomes a rule only when the owner accepts it.
- **X1 gets one exception:** one new tool, `rule_add`. It can add a rule to the bot of the chat without a question only when the rule is the owner's own words, checked in Rust (decision 2). It changes nothing else of a bot: not the instructions, name, model, folder, MCP servers or notes access.

## Memory, rule or nothing

| The owner says | It becomes |
|---|---|
| "จำไว้ว่าผมใช้ pnpm", "ผมเรียนอยู่ CEDT" | memory, as today |
| "ต่อไปตอบเป็นภาษาไทยเสมอ", "จำไว้ว่าต่อไปตอบไทยเสมอ" | rule |
| "รอบนี้ขอสั้นๆ" | nothing |
| a password or a key | nothing, refused |

Memory is what a bot knows. A rule is what it must do every time.

## Decisions (Engineering Lead; reviewers may object)
1. **A list of its own.** Rules live in `bots/rules.json`, by bot id (and `default`), under the same lock as the other bot stores. A new key in `bots.json` would make an older app refuse the whole file.
2. **Added at once only when it is the owner's own words.** `rule_add` takes a text. Rust adds it without a question only when that text, trimmed, is one whole line or whole sentence of a message the owner typed in this turn (the message that started it, or one sent while it ran). A part of a sentence is not enough: "never delete files" must not become "delete files". Notes, attachments, file text and anything else the app adds to the message do not count as typed.
3. **Everything else is a question.** Text the model worded, or a part of a sentence, opens one card. Nothing is saved until the owner accepts. "Just this time" and Esc save nothing.
4. **No question from a chat that received outside content** (the same flag memory uses: file, web, command or MCP output). There, text that is not the owner's own words is refused. The bot tells the owner that they can add the rule in settings.
5. **A rule against an older one always asks.** The model may name one existing rule that the new one replaces. The card shows both. Without the owner's yes, both stay as they were.
6. **The line shows the whole rule**, never a shortened one, because it is the owner's check. Undo is in the line.
7. **Rust decides which bot.** The tool has no bot, chat or scope argument; the bot comes from the chat's own record, as in S33 (B1).
8. **When it starts to count.** New chats are told the bot's rules. A reopened Claude chat gets the current rules. A Codex chat keeps what its thread started with, and one from before this story has no `rule_add`. The settings page says so.
9. **Default** gets rules only. Its other settings stay read-only.
10. **Limits:** 20 rules a bot, 200 characters a rule, one line each, one `rule_add` a turn (a refused one counts).

## Acceptance criteria
### Store
- [ ] `rules.json` is written like the other bot stores (0600, temp file, fsync, rename, lock, size cap). No file yet is not an error.
- [ ] A file that can't be read, or that the app did not write, gives no rules to any chat, is never overwritten, and the settings page says that the rules can't be read.
- [ ] Each rule is cleaned and checked for secrets on save, and again when read. A refusal uses a fixed text and never repeats the rule. Rules are never logged.
- [ ] The limits of decision 10 hold in Rust for every way in: the tool, the card and the settings page.
- [ ] The same rule twice is kept once.
- [ ] Deleting a bot deletes its rules. Other bots and Default keep theirs byte for byte.
- [ ] `bots.json` from today's app still loads, and an older app opens with the new file present.

### Adding from a chat
- [ ] A whole typed line or sentence is added at once to the chat's bot and to no other. The line in the chat shows the full rule and Undo.
- [ ] Tests for text that must not be added at once: a part of a sentence (with "never", "อย่า" and "ห้าม" cut off, and a "not" at the end cut off), changed words, text from an earlier turn, from the answer, from a note, an attachment, a file, a command or an MCP result.
- [ ] A message sent while the turn runs counts as typed, for both engines.
- [ ] In a chat with outside content, text that is not the owner's own words opens no card and saves nothing.
- [ ] Accept saves the text Thoth kept, or the owner's edited text after the same checks. A card works once, and is gone after Stop, delete or closing the chat.
- [ ] Undo removes that rule only while it is unchanged. After a change it says why it did not.
- [ ] `NoBot` and a bot that is being deleted get no rule tool result other than a refusal.
- [ ] A chat's `rule_add` call does not itself mark the chat as having outside content.
- [ ] `memory_save` tells the model that a way of working for every time is a rule. Its own limits and cards stay as they are.
- [ ] The S33 X1 test lists `rule_add` and checks that it writes `rules.json` only.

### What a chat is told
- [ ] The rules come after the bot's instructions, under a fixed header that says they do not override sandbox, file, network or approval rules.
- [ ] A bot with no rules, and Default with none, is told exactly the bytes it is told today.
- [ ] An empty chat is told again after a rule changes, as after an edit of the instructions.

### Settings
- [ ] Bot settings has a Rules section under Instructions: add, edit, delete with Undo in the row.
- [ ] Default has a place with only its rules.
- [ ] An open settings page and a rule added in a chat at the same time lose nothing.
- [ ] Every state works by keyboard at 420 and 1200 px, and a screen reader is told that a rule was added.
- [ ] Screens follow the pictures the owner approves for this story.

### In the real app
- [ ] Tried as a user in a built app before the switch is turned on, with at most 3 real engine calls: (1) Codex: order a rule, see the line; (2) a new chat of that bot follows it; (3) Claude: a rule the bot has to word itself, see the card.
- [ ] Pictures from the real app approved by the owner before that merge.

## Out of scope
- Rules for all bots at once.
- The model changing or deleting a rule, other than the replace question in decision 5.
- The model changing instructions or any other bot setting.
- Import, export or sharing of rules; rules from a file or URL.
- Adding rules to old Codex chats.
- A background review that looks for rules in finished chats.

## Tasks
Everything stays behind one build switch, off, until PR 4.
- [ ] PR 1, Rust: the store, what a chat is told, bot delete. CI + Tester + Security.
- [ ] PR 2, Rust: `rule_add` for both engines, the typed-words check, the card, Undo, commands. CI + Tester + Security.
- [ ] PR 3, web: the chat line and the card. CI + Tester + UX/UI.
- [ ] PR 4, web: settings, Default's rules, switch on, real-app check. CI + Tester + UX/UI + Security.

## Questions for the reviewers
1. Security: is decision 2 safe in a chat that already received outside content? The model can then only pick one of the owner's own whole sentences of this turn, but it still picks. The other way is to ask there.
2. Security: text the owner pastes counts as typed, since the app can't tell. Is the full line plus Undo enough, or should a long message (say more than 1,000 characters) always ask?
3. Dev: does every chat have the tools today, or can a chat still run on the old suggestion block? Such a chat would get no rules from the chat, only from settings.
4. Dev: how should a sentence end be found in Thai, which often has no full stop? My rule is: a line break or `.`, `!`, `?`; anything else asks.

## Numbers
| Measure | Value | Source |
|---|---|---|
| Tokens for 20 rules of 200 characters, English and Thai | to be measured in PR 1 | |
| Tokens for the `rule_add` description | to be measured in PR 2 | |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-27: created (draft) after the owner chose direction A with rules added at once on a clear order. No app code until Security has reviewed this story and Lead has merged it.
