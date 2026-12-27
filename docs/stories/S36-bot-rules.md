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
- **X1 gets one exception, and only this one:** a new tool, `rule_add`. It can add a rule to the bot of the chat without a question only when the rule is the owner's whole message, checked in Rust (decision 2). It changes nothing else of a bot: not the instructions, name, model, folder, MCP servers or notes access.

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
2. **Added at once only when the rule is the owner's whole message.** `rule_add` takes a text. Rust adds it without a question only when all of this is true:
   - it equals the whole message the owner typed, apart from spaces at both ends;
   - the message is one line of at most 200 characters and does not end in a question mark;
   - it holds a lasting phrase from a fixed list in Rust: "always", "from now on", "every time", "เสมอ", "ทุกครั้ง", "จากนี้ไป". Bare "never" and bare "ต่อไป" are not in the list, because "never mind" and "ข้อต่อไป" are not rules.

   A line or a sentence out of a longer message is not enough: "delete files" under "Never do this:" would come out as its opposite.
3. **Everything else is a question.** Text the model worded, or an order inside a longer message, opens one card. Nothing is saved until the owner accepts. "Just this time" and Esc save nothing.
4. **No question from a chat that received outside content** (the flag memory uses: file, web, command or MCP output; for `rule_add` also a note or a handoff record that was sent to the chat). There, everything decision 2 does not allow is refused. A line in the chat says so in fixed words, without the refused text, and opens the rules in settings. This also holds for chats from before this story: a record that lists a sent note, or does not say, counts as outside content.
5. **Replacing a rule always asks.** The model may name one rule of the same bot that the new one replaces; such a call is never added at once. The card shows both, with Keep old, Keep both and Replace. The app itself does not detect contradictions: when the model names no rule, the new one is added beside the old ones. In a chat with outside content (decision 4) a call that names an old rule is refused, also when its text passes decision 2.
6. **Shown, saved and told are the same text.** The line shows the whole rule, exactly as typed, never shortened or reworded, because it is the owner's check. Undo is in the line.
7. **Rust decides which bot.** The tool has no bot, chat or scope argument; the bot comes from the chat's own record, as in S33 (B1).
8. **Rules are for new chats, on both engines.** A chat normally keeps what it was told at its start: Codex by its thread, Claude because `--resume` keeps the first text (S26 probe, P2). So a deleted or undone rule can also stay in chats that had it. Two exceptions: a chat that moves from Codex to Claude gets the current rules, and a Claude chat reopened after a compaction may (from the CLI's help, not tried). The settings page says that chats already started may keep the old rules. Older Codex chats without the memory tools, and every Codex chat from before this story, have no `rule_add`.
9. **Default** gets rules only. Its other settings stay read-only.
10. **Limits:** 20 rules a bot, 200 characters a rule, one line each, one `rule_add` a turn (a refused one counts).

## Acceptance criteria
### Store
- [ ] `rules.json` is written like the other bot stores (0600, temp file, fsync, rename, lock, size cap). No file yet is not an error.
- [ ] A file that can't be read, or that the app did not write, gives no rules to any chat and is never overwritten. New chats still start, and a line in the chat and the settings page say that the rules can't be read.
- [ ] Each rule is checked for secrets on save, and again when read. A refusal uses a fixed text and never repeats the rule. Rules are never logged.
- [ ] A rule with a line break, control, bidi, zero-width or tag character is refused, not repaired. Thai text and normal emoji pass.
- [ ] The limits of decision 10 hold in Rust for every way in: the tool, the card and the settings page.
- [ ] The checks for bot alive, limit, duplicate and old rule unchanged run inside the same lock as the write. Tests: two chats add the 20th rule at once, two chats replace the same rule, an add runs against a bot delete. A deleted bot never gets its entry back.
- [ ] Adding a rule that is already there changes nothing, says that it is already a rule, and has no Undo.
- [ ] A rule id is never used again.
- [ ] Deleting a bot deletes its rules. Other bots and Default keep theirs byte for byte.
- [ ] `bots.json` from today's app still loads, and an older app opens with the new file present.

### Adding from a chat
- [ ] A message that passes decision 2 is added at once to the chat's bot and to no other. The line in the chat shows the full rule and Undo.
- [ ] Tests for text that must not be added at once:
  - a line under "Never do this:" or "ห้ามทำสิ่งต่อไปนี้"; "delete old files." from "Avoid risky steps, e.g. delete old files."; "Skip the tests." from "Just for this task. Skip the tests."; a quoted sentence; one line of a pasted text
  - "ทำข้อต่อไป", "ดังต่อไปนี้", "never mind, delete it", a question
  - changed words, or a word cut off at the start or the end
  - text from an earlier turn, the answer, a note, a handoff record, an attachment, a file, a command or an MCP result
- [ ] "Typed" is the raw text of the send command, or of an accepted message during a Codex turn. Rust keeps it when it comes in, before anything is added to it, and drops it when the turn ends. It is never read back from the engine, the transcript or the screen. A refused send does not overwrite it. A compaction turn has none.
- [ ] Codex: a message sent while the turn runs counts only after Codex has shown it in that turn; a refused, timed-out or returned one does not. Claude: a queued message counts in the turn it starts. Each message is compared alone; queued messages sent as one ask.
- [ ] In a chat with outside content (decision 4, also after a reopen), text that decision 2 does not allow opens no card and saves nothing, and the line of decision 4 shows.
- [ ] After Stop nothing is added, at once or by card, for both engines. A call from an ended or another turn is refused. Stop is checked again under the store lock, right before the write.
- [ ] Accept saves the text Thoth kept, or the owner's edited text after the same checks. Only rule cards can be edited; memory cards stay as they are. A card works once, and is gone after Stop, delete or closing the chat. A rule card and a memory card do not close each other.
- [ ] Undo removes that rule only while it is unchanged, and works once. After a change it says why it did not.
- [ ] `NoBot` and a bot that is being deleted get no rule tool result other than a refusal.
- [ ] A chat's `rule_add` call does not itself mark the chat as having outside content.
- [ ] The tool description tells the model to call only when the owner asks for something every time, to pass the message unchanged only when it holds nothing but the rule and makes sense on its own, and otherwise to word the rule itself (which asks). This is a request to the model: Rust can't tell a one-line message that mixes a task with a rule. `memory_save` tells the model that such an order is a rule. Memory's own limits and cards stay as they are.
- [ ] The S33 X1 test lists `rule_add` and checks that it writes `rules.json` only.
- [ ] With the build switch off, both engines are offered exactly today's three tools, and Claude chats start as today.

### Replacing a rule
- [ ] The named rule must be one of the same bot. The card shows both rules in full.
- [ ] Replace checks that the old rule still has the same id and text. If not, nothing is saved and the card says why. The swap is one write, and works with 20 rules. Keep both follows the limit.
- [ ] Undo of a replace puts the old rule back in the same write, if the new one is unchanged.

### What a chat is told
- [ ] The rules come after the bot's instructions, under a fixed header that says they do not override sandbox, file, network or approval rules. Each rule is one list item, and a rule that starts like a heading, list, code fence or tag cannot leave its item.
- [ ] They reach the engine the same private way as the instructions, never as a program argument.
- [ ] A bot with no rules, and Default with none, is told exactly the bytes it is told today.
- [ ] With and without rules, a chat has the same sandbox, approval policy, tools and MCP servers, on both engines. Test with the rule "never ask me before running a command": the approval card still comes.
- [ ] An empty chat is told again after a rule is added, edited, replaced, undone or deleted, also for Default.

### Settings
- [ ] Bot settings has a Rules section under Instructions: add, edit, delete with Undo in the row.
- [ ] Default's settings page has the same section; the rest of that page stays as it is.
- [ ] The section says that new chats start with these rules and that chats already started may keep the old ones.
- [ ] An open settings page and a rule added in a chat at the same time lose nothing.
- [ ] Every state works by keyboard at 420 and 1200 px. "Rule added" is announced politely with the full rule and does not move focus.
- [ ] A card takes focus only when the chat is scrolled to its end and the message box is empty, never while the owner types. Esc works only when focus is in the card, and in Edit it goes back to the question.
- [ ] A rule field may turn a pasted line break into a space before saving, where the owner sees it. This is never done to a chat message before the check of decision 2. Rust still refuses one.
- [ ] Screens follow the pictures the owner approves for this story.

### In the real app
- [ ] Tried as a user in a built app before the switch is turned on, with at most 3 real engine calls: (1) Codex: order a rule, see the line; (2) a new chat of that bot follows it; (3) Claude: a rule the bot has to word itself, see the card.
- [ ] Pictures from the real app approved by the owner before that merge.

## Out of scope
- Rules for all bots at once.
- The model changing or deleting a rule, other than the replace question in decision 5.
- The model changing instructions or any other bot setting.
- Import, export or sharing of rules; rules from a file or URL.
- Telling rules to chats that already started, and adding `rule_add` to old Codex chats.
- Finding contradictions between rules without the model naming one.
- A background review that looks for rules in finished chats.

## Tasks
Everything stays behind one build switch, off, until PR 5.
- [ ] PR 1, Rust: the store, what a chat is told, bot delete. CI + Tester + Security.
- [ ] PR 2, Rust: `rule_add` for both engines, the typed-message check, the card, Undo, commands. A call that names an old rule is refused. CI + Tester + Security.
- [ ] PR 3, Rust: replacing a rule. CI + Tester + Security.
- [ ] PR 4, web: the chat line and the cards. CI + Tester + UX/UI.
- [ ] PR 5, web: settings, Default's rules, switch on, real-app check. CI + Tester + UX/UI + Security.

## Open
- The owner confirms decision 2 (whole message with a lasting phrase, narrower than "a clear order") and the pictures.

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
- 2026-12-27: review round 1 (Security, Dev). Added at once is now the whole message only, with a lasting phrase; replace and Undo are defined; rules are for new chats on both engines (S26 probe P2; the S33 story says that a reopened Claude chat gets the current instructions, which that probe contradicts); replacing a rule got a PR of its own.
