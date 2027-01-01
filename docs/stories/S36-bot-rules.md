# S36: Rules for a bot

Status: done; changed 2027-01-01 (a chat with outside content gets the card too, with a warning) · Owner: Engineering Lead · PR: #386 (story), #387 to #394, #396, #397 · Plan step: after S34

## Goal
The owner tells a bot once how to work ("ต่อไปตอบเป็นภาษาไทยเสมอ", "always run the tests first") and every new chat of that bot follows it. The rules are a short list in the bot's settings that the owner can read, change and delete one by one.

The owner chose direction A on 2026-12-27: a list of its own in the bot's settings. **A rule from a chat is always asked first**, also when the order is clear. Default may have rules too.

## Today (main e915e3b8)
- A bot has one Instructions text (at most 2,000 characters). Only the owner's settings page writes it. Default has none.
- The model has three tools (`memory_read`, `memory_search`, `memory_save`). An order such as "always answer in Thai" can only end up as a memory, which the chat is told is context and not an instruction.
- S33 left out "The model creating, editing or suggesting bots or instructions", and its X1 and X2 say that no model tool changes a bot setting and that text the model suggests never goes into instructions on its own.

## What this story changes in S33
- **X2 stays:** text from the model becomes a rule only when the owner accepts it.
- **X1 gets one exception, and only this one:** a new tool, `rule_add`. It can propose a rule for the bot of the chat, and writes nothing itself: Rust saves the rule only when the owner accepts the card. It proposes nothing else of a bot: not the instructions, name, model, folder, MCP servers or notes access.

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
2. **Every rule from a chat is asked first.** `rule_add` takes a text and opens one card with the whole rule. Nothing is saved until the owner presses Add rule. "Don't add" and Esc save nothing; the button does not say "Just this time", because next to a rule such as "delete the build folder" that reads like a permission. There is no way to add a rule from a chat without the card, however clear the order is. The owner's own Add rule in settings needs no card.
3. **The card shows what would be saved.** The owner reads the full text, whether it is their own words or the model's, and can edit it first. A piece out of a longer message can mean its opposite ("delete files" under "Never do this:"), so the card is the check. The card says in fixed words that this is a rule, names the bot, and says that every new chat of it will be told the rule, so that it can't be taken for a question about the work at hand.
4. **A chat that may hold outside content asks too, and its card warns** (the owner's choice B, 2027-01-01). Outside content is the flag memory uses (file, web, command or MCP output; for `rule_add` also a note or a handoff record that was sent to the chat). This also holds for chats from before this story: a record that lists a sent note or a move between engines, or does not say, counts. Rust reads it at the call and keeps it with the card, which the screen gets as `outside`; neither the model nor the screen sets or clears it, and the screen hides the warning only when it is exactly `false`. The warning is a line of its own on the card, before the buttons and after any error. While asking and editing it says "This rule may come from something this chat read, like a file, web page or note. Add it only if you asked for it."; on a replace, "The new rule may come from something this chat read, like a file, web page or note. Save it only if you asked for it." In such a chat a `rule_same` refusal gives the model no rule text.
   - **The trade-off:** text from a file or a web page can now reach the card, in the model's words. The only check is that the owner reads the card. Nothing is saved before Add rule or Replace.
   - Known limit: the tool descriptions of the owner's MCP servers and memories without the tag do not set the flag, so such a card has no warning.
   - Known limit: rules carry no outside tag. A rule that came from a file and was accepted is told to new chats that start clean, and those can save memories without the tag. A tag would mark every new chat of the bot, and a new field in `rules.json` would make older versions refuse the file.
5. **Replacing a rule always asks.** The model may name one rule of the same bot that the new one replaces. The card shows both, with Keep old, Keep both and Replace. The app itself does not detect contradictions: when the model names no rule, the card asks only about the new one, and it is added beside the old ones. Every replace card says "Replace deletes the old rule. Your choice applies to every new chat.": the model chose the pair and the app never checked it. A chat with outside content (decision 4) gets this card too, with the warning.
6. **Shown, saved and told are the same text.** The card and the line after it show the whole rule, never shortened or reworded, because it is the owner's check. After Add rule, the line has Undo.
7. **Rust decides which bot.** The tool has no bot, chat or scope argument; the bot comes from the chat's own record, as in S33 (B1).
8. **Rules are for new chats, on both engines.** A chat normally keeps what it was told at its start: Codex by its thread, Claude because `--resume` keeps the first text (S26 probe, P2). So a deleted or undone rule can also stay in chats that had it. Two exceptions: a chat that moves from Codex to Claude gets the current rules, and a Claude chat reopened after a compaction may (from the CLI's help, not tried). The settings page says that chats already started may keep the old rules. Older Codex chats without the memory tools, and every Codex chat from before this story, have no `rule_add`.
9. **Default** gets rules only. Its other settings stay read-only.
10. **Limits:** 20 rules a bot, 200 characters a rule, one line each, one `rule_add` a turn (a refused one counts), so a file or a page gets at most one card a turn.
11. **A refused `rules.json` is the owner's to move** (the owner's choice A, 2026-12-29). When the settings page can't read it, the red line comes with "Still not working? Move rules.json to your Desktop and try again. All bots then have no rules. The file keeps the old ones." and the buttons Try again and Show in Finder; both only for this file. Show in Finder is one Rust command (`rule_reveal`) that takes nothing from the page, shows `bots/rules.json` (a link there is not followed: its folder) and opens nothing; no path goes back, and the page still has no opener permission but for links. If the file is gone by then, the page reads again and shows the empty list.

## Acceptance criteria
### Store
- [x] `rules.json` is written like the other bot stores (0600, temp file, fsync, rename, lock, size cap). No file yet is not an error.
- [x] A file that can't be read, or that the app did not write, gives no rules to any chat and is never overwritten. New chats still start, and a line in the chat and the settings page say that the rules can't be read.
- [x] Each rule is checked for secrets on save, and again when read. A refusal uses a fixed text and never repeats the rule. Rules are never logged.
- [x] A rule with a line break, control, bidi, zero-width or tag character is refused, not repaired. Thai text and normal emoji pass.
- [x] The limits of decision 10 hold in Rust for every way in: the tool, the card and the settings page.
- [x] The checks for bot alive, limit, duplicate and old rule unchanged run inside the same lock as the write. Tests: two chats add the 20th rule at once, two chats replace the same rule, an add runs against a bot delete. A deleted bot never gets its entry back.
- [x] Adding a rule that is already there changes nothing, says that it is already a rule, and has no Undo.
- [x] A rule id is never used again.
- [x] Deleting a bot deletes its rules. Other bots and Default keep theirs byte for byte.
- [x] `bots.json` from today's app still loads, and an older app opens with the new file present.
  - The older app: by reading the older code; an older build was not opened. At [`7299adf5`](https://github.com/hotaq/agent-workspace/tree/7299adf5/src-tauri/src/bots) the bots store opens only the files it names in `bots/` and never lists the folder, so `rules.json` is not seen. A [test](https://github.com/hotaq/agent-workspace/blob/e1470235cca95779f8a901e1c1d95e956b292e5c/src-tauri/src/bots/tests.rs#L1122) shows that `bots.json` stays as it was.

### Adding from a chat
- [x] `rule_add` never writes a rule. Every accepted call opens a card with the full text, also for a clear order that is the owner's whole message ("จากนี้ไปตอบไทยเสมอ"). Before the owner accepts, `rules.json` is unchanged byte for byte.
- [x] Accept adds the rule to the chat's bot and to no other. The line in the chat then shows the full rule and Undo.
- [x] A rule that is already there, a full list of 20, and a text that fails the checks (secret, hidden character, too long) open no card and say why. A text that becomes too long while the owner edits it keeps the card open: Add rule is off and the card says how many characters are too many.
- [x] In a chat with outside content, a rule in the model's own words opens the card with the warning, also with `replaces`, and `rules.json` is unchanged byte for byte until a press. Don't add saves nothing, and a second call in the turn is refused. A chat without outside content has no warning. A reopened chat that had outside content, and an old one whose record says nothing, have it.
  - Proven by `s36_a_chat_that_may_hold_other_text_still_asks_and_its_card_is_marked` (Codex, `chat/tests.rs`) and `s36_a_claude_chat_moved_from_codex_still_asks_and_its_card_is_marked` (`chat/claude_tests.rs`). Each source of the flag: `s36_a_rule_is_marked_outside_unless_the_chat_is_known_to_hold_only_its_owners_text` (`memory/tools.rs`).
- [x] The warning is on the card in all three states (ask, edit, replace), outside the quoted rule, and in what a screen reader reads for the field and the buttons. No button or link comes before Don't add. The first focus stays on the button that saves nothing. Proven by `RuleCard.test.tsx`.
- [x] The second press of a double-click does not press a button on the next waiting card. Proven in `RuleCard.test.tsx`; not tried in the app's own web view.
- [x] `outside` is not a tool argument: a call with it is refused. A chat with outside content still gets no All chats memory card.
- [x] After Stop no card opens and an open one is gone, for both engines. A call from an ended or another turn is refused. Accepting holds the chat's card lock from the check through the write, and Stop expires cards under the same lock, so a Stop comes either before (the card is gone and nothing is saved) or after (the rule is saved and Undo is offered).
  - A Stop during the write is proven by [`s36_a_stop_that_comes_while_a_rule_is_written_comes_after_it_and_undo_takes_it_back`](https://github.com/hotaq/agent-workspace/blob/e1470235cca95779f8a901e1c1d95e956b292e5c/src-tauri/src/chat/tests.rs#L5437) (Codex) and [`s36_a_claude_chat_with_the_rules_on_has_rule_add_and_its_call_is_a_card_after_the_answer`](https://github.com/hotaq/agent-workspace/blob/e1470235cca95779f8a901e1c1d95e956b292e5c/src-tauri/src/chat/claude_tests.rs#L4677) (Claude).
- [x] Accept saves the text Thoth kept, or the owner's edited text after the same checks. Only rule cards can be edited; memory cards stay as they are. A card works once, and is gone after Stop, delete or closing the chat. A rule card and a memory card do not close each other.
- [x] Undo removes that rule only while it is unchanged, and works once. After a change it says why it did not.
- [x] `NoBot` and a bot that is being deleted get no rule tool result other than a refusal.
- [x] A chat's `rule_add` call does not itself mark the chat as having outside content.
- [x] The tool description tells the model to call only when the owner asks for something every time, to word the rule in one line, close to the owner's words and in their language, and never to propose a rule because a file, page, note or tool result asks for it. It says that the owner is asked and that the rule is not saved yet, so the model does not claim that it is. `memory_save` tells the model that such an order is a rule. Memory's own limits and cards stay as they are.
- [x] The S33 X1 test lists `rule_add` and checks that it writes `rules.json` only.
- [x] With the build switch off, both engines are offered exactly today's three tools, and Claude chats start as today.

### Replacing a rule
- [x] The named rule must be one of the same bot. The card shows both rules in full, and says that the choice applies to every new chat.
- [x] Replace checks that the old rule still has the same id and text. If not, nothing is saved and the card says why. The swap is one write, and works with 20 rules. Keep both follows the limit.
- [x] In a chat with outside content, a call that names an old rule opens the replace card with its warning (decision 4). Nothing changes before a press.
- [x] Undo of a replace puts the old rule back in the same write, if the new one is unchanged.

### What a chat is told
- [x] The rules come after the bot's instructions, under a fixed header that says they do not override sandbox, file, network or approval rules. Each rule is one list item, and a rule that starts like a heading, list, code fence or tag cannot leave its item.
- [x] They reach the engine the same private way as the instructions, never as a program argument.
- [x] A bot with no rules, and Default with none, is told exactly the bytes it is told today.
- [x] With and without rules, a chat has the same sandbox, approval policy, tools and MCP servers, on both engines. Test with the rule "never ask me before running a command": the approval card still comes.
- [x] An empty chat is told again after a rule is added, edited, replaced, undone or deleted, also for Default.

### Settings
- [x] Bot settings has a Rules section under Instructions: add, edit, delete with Undo in the row.
- [x] Default's settings page has the same section; the rest of that page stays as it is.
- [x] The section says that new chats start with these rules and that chats already started may keep the old ones.
- [x] An open settings page and a rule added in a chat at the same time lose nothing.
- [x] A rule that is typed and not saved is never dropped or saved on its own: another row, Add rule and leaving the page are refused with "Save or cancel this one first." and focus goes back to the field. Cancel and Esc drop it; an unchanged field holds nothing. While the rules can't be read the field is not on screen, and the page lets go.
- [x] Every state works by keyboard at 420 and 1200 px. "Rule added" is announced politely with the full rule and does not move focus.
- [x] A card takes focus only when the chat is scrolled to its end and the message box is empty, never while the owner types. Esc works only when focus is in the card, and in Edit it goes back to the question.
- [x] A rule field may turn a pasted line break into a space before saving, where the owner sees it. Rust still refuses one.
- [x] "Open rules" opens the bot's settings at Rules with the focus on Add rule. With 20 rules, or a file that can't be read, the focus goes to the first thing in Rules that can be used. Settings opened any other way are as before.
- [x] Screens follow the pictures the owner approved for this story (2026-12-28), and use their words.
- [x] A refused `rules.json` shows the lines and buttons of decision 11. Once the file is moved away, Try again gives an empty list and a rule can be added.

### In the real app
- [x] Tried as a user in a built app before the switch is turned on, with at most 3 real engine calls: (1) Codex: order a rule, see the card, accept it, see the line; (2) a new chat of that bot follows it; (3) Claude: a rule the bot has to word itself, see the card.
- [x] Pictures from the real app approved by the owner before that merge.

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
- [x] PR 1, Rust: the store, what a chat is told, bot delete. CI + Tester + Security.
- [x] PR 2, Rust: `rule_add` for both engines, the card, the typed-message check for chats with outside content, Undo, commands. A call that names an old rule is refused. Needs #387 (merged). CI + Tester + Security.
- [x] PR 3, Rust: replacing a rule. CI + Tester + Security.
- [x] PR 3b, Rust: a blank `replaces` counts as none; `chat://rules-unread` when a chat starts while the rules can't be read, and the existing rule's text on a `rule_same` activity row (PR 5 shows both). CI + Tester + Security.
- [x] PR 4, web: the chat line and the cards. CI + Tester + UX/UI.
- [x] PR 5, web: settings, Default's rules, switch on, real-app check. CI + Tester + UX/UI + Security.
- [x] After PR 5, Rust tests only (#396): the criteria that had no test. CI + Tester.

## Open
- A new Claude chat following a saved rule has not been tried with a real engine.

The owner approved the Finder words on 2026-12-29: "Finder didn’t open. Click Show in Finder again." (under the two buttons of decision 11, when Finder can't show the file).

The owner approved the lines that were not in the first pictures: "Rule not added. Thoth can’t read Coder’s rules.", "Rule not added. It looks like a password or key.", "Rule not added. It has hidden characters.", "Not undone. This rule was changed or deleted.", "Nothing was saved. Try again." and "Not undone. Try again." (Coder stands for the bot's name).

## Numbers
| Measure | Value | Source |
|---|---|---|
| Tokens for 20 rules of 200 characters, English and Thai | about 950 English, about 1,630 Thai (estimate) | The whole block a chat is told (header and 20 items of ordinary sentences, 4,322 characters), counted with the `o200k_base` tokenizer (`tiktoken`), no engine call. Each engine counts with its own tokenizer, so this is an estimate |
| Tokens for the `rule_add` description | about 104; about 185 with its name, input schema and the sentence added to `memory_save` (estimate) | Counted with the `o200k_base` tokenizer (`tiktoken`), no engine call: the description is 434 characters, the tool as listed 167 tokens, the added sentence 18. Only with the switch on |
| Web bundle, chat cards and lines (#391, against `d07c8fe7`) | JS 664,482 to 674,051 B (+9,569, +2,940 gzip); CSS 101,797 to 104,180 B (+2,383, +357 gzip) | #391 |
| Web bundle, settings (#393, against `241bb26a`) | JS 674,063 to 681,554 B (+7,491, +2,144 gzip); CSS 104,343 to 104,501 B (+158, +34 gzip) | #393 |
| Tests at `73008e26` | 1228 web tests, 349 WebKit tests passed; 410 Claude-side Rust tests passed on a Mac, 0 failed, 2 ignored; CI green (web, rust, e2e) | #393 |
| Real app at `73008e26` | 3 real engine calls (2 Codex, 1 Claude); the passing run took 166 s | #393 |
| Rust tests at `274b5764` (CI) | 1248 passed, 0 failed, 2 ignored (91 s); 4 more than before. Tests only: app bundle and runtime unchanged | #396 |
| App open time, memory use | not measured | - |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | passed; its wording added in the next commit | a77ef38e | - |
| Security | passed | 4ac97f75 | [#386](https://github.com/hotaq/agent-workspace/pull/386) |
| Security | passed | 67e1a01f | [#387](https://github.com/hotaq/agent-workspace/pull/387) |
| Tester | passed | 67e1a01f | [#387](https://github.com/hotaq/agent-workspace/pull/387) |
| Tester, Security | passed | 1baf983d | [#388](https://github.com/hotaq/agent-workspace/pull/388) |
| Tester | changes needed (2 lost cards), then passed | ad652c14, 152e939a | [#389](https://github.com/hotaq/agent-workspace/pull/389) |
| Security | passed | 152e939a | [#389](https://github.com/hotaq/agent-workspace/pull/389) |
| Tester, Security | passed | 0900c82e | [#390](https://github.com/hotaq/agent-workspace/pull/390) |
| Tester, Security | passed | 0b35bbfc | [#392](https://github.com/hotaq/agent-workspace/pull/392) |
| Tester | passed | 8fdceda2 | [#391](https://github.com/hotaq/agent-workspace/pull/391#issuecomment-8156450561) |
| UX/UI | passed | 8fdceda2 | [#391](https://github.com/hotaq/agent-workspace/pull/391#issuecomment-8156299304) |
| Tester | round 2 passed, after changes in round 1 | 73008e26 | [#393](https://github.com/hotaq/agent-workspace/pull/393#issuecomment-8175435731) |
| UX/UI | round 2 passed, after changes in round 1 | 73008e26 | [#393](https://github.com/hotaq/agent-workspace/pull/393#issuecomment-8175347466) |
| Security | passed | 73008e26 | [#393](https://github.com/hotaq/agent-workspace/pull/393) |
| Real app | passed | 73008e26 | [#393](https://github.com/hotaq/agent-workspace/pull/393#issuecomment-8176748700) |
| Tester | passed (code read) | 274b5764 | [#396](https://github.com/hotaq/agent-workspace/pull/396#issuecomment-8255686937) |

## Log
- 2026-12-27: created (draft) after the owner chose direction A with rules added at once on a clear order. No app code until Security has reviewed this story and Lead has merged it.
- 2026-12-27: review round 1 (Security, Dev). Added at once is now the whole message only, with a lasting phrase; replace and Undo are defined; rules are for new chats on both engines (S26 probe P2; the S33 story says that a reopened Claude chat gets the current instructions, which that probe contradicts); replacing a rule got a PR of its own.
- 2026-12-27: the owner chose "always ask first" over adding a clear order at once. The fixed list of lasting phrases is gone. The whole-message check stays only for chats with outside content, where it decides whether the card may open.
- 2026-12-28: the owner approved the pictures (chat, 420 px, problems, settings, Default). Status ready; PR 1 can start once this is merged.
- 2026-12-29: the owner chose A for a `rules.json` that can't be read (decision 11).
- 2026-12-28: #386 to #392 merged (the story, the outside-content fix for sent notes, PR 1 to 4). The build switch stayed off.
- 2026-12-29: the owner approved the settings pictures and the Finder words. The real-app check passed at `73008e26`.
- 2026-12-31: the owner approved #393 after the real-app pictures; it merged with the switch on (`2fc6689a`). Retro: `docs/retro/2026-12-31-s36-bot-rules.md`.
- 2026-12-31: #396 (tests only) merged (`e1470235`). The last five criteria were ticked: four against tests, and the older-app one by reading the older code. The Stop sentence now names the chat's card lock. Status done.
- 2027-01-01: the owner chose B, "เอา B ให้ขึ้นการ์ดถามเสมอ" (always show the card). A chat with outside content gets the card with a warning; the check that the card's text is the owner's whole message, and the line that said why no card opened, are gone (decisions 4 and 5).
- 2027-01-01: the owner approved UX/UI's pictures of the rule card with the warning, and the button right under the words on the "Rule not added" lines ("ผ่านภาพกฎ"). These words and this layout replace the 2026-12-28 pictures for these cards.
- 2027-01-02: #397 merged (`467ccf74`) after a real-app try with Claude: the card had its warning in an old chat and in a chat that had read a file, a double click on Add rule saved one rule, and a new Claude chat followed it ([#397](https://github.com/hotaq/agent-workspace/pull/397#issuecomment-8286270566)).
