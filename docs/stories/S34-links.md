# S34: Links
Status: done (v1, Codex only) · Owner: Dev · PRs: #373 to #376, #378 to #384 · Plan step: after S33

## Goal
The owner can press one button, see which memories and notes say the same thing, disagree or are out of date,
and fix a memory or a note with changes that can be undone. The model only suggests. The owner decides.

Design: the map, option A of `docs/design/S34-links-v2/` on `uxui/s34-links-v2` @ 0f402a5a (part 1 of its `spec.md` is the screen), chosen by the owner
2026-12-24. It replaces direction B (cards with a small map, `docs/design/S34-graph/spec.md` on `uxui/s34-graph-mocks`
@ 485c6054), whose wording and states still hold where the new design says nothing. A "card" below is one suggestion,
opened from its label on the map.
Where they differ, this story wins on what is written and who can read it.
Code references below are to `src-tauri/src/` on main @ 7e38dbc5.

## What the run reads (question a)
The run is one request to one engine: the engine and model a new Default chat would use.
Today that is Codex, because Default has no engine of its own (`Chats::links_engine` is the one place that says it).
Links v1 runs on Codex only (decided 2026-12-24).

| Source | Sent | Rule kept |
|---|---|---|
| All chats memory, owner and model stores | yes | every chat already gets it |
| A bot's memory (`Scope::Bot`, `memory/mod.rs:54`) | only for a bot in `bots.json`, not being deleted, whose engine is the run's engine | bot memory stays with its bot and its provider |
| Notes | only a note that `Access::level` (`vault/access.rs:117`) gives to Default or to an included bot, for the run's engine, read with `vault.get` (`vault/mod.rs:1223`) | share levels and the per-note engine limit; an unshared note is never sent |
| Memory tagged "from file or web" and not yet checked | yes, marked as such | see decision 3 |
| Work-folder memory, chat history, bot instructions, files, MCP | Thoth adds none; see Codex's own file below | |

- `vault.get` and `clean()` already refuse secret-like text (`vault/mod.rs:1223`, `memory/mod.rs:177`, `:211`). Such an item is skipped.
- An unreadable `bots.json`: only All chats memory is sent. An unreadable `access.json`: no notes are sent.
- The prompt carries short refs (`i1`, `i2`, ...), titles, text, and an opaque bot label. No ids, paths, folder names or bot names.
- A pair is kept only when some chat could read both items. Two different bots' memories are never linked.
- Note access is asked with chat id `links` (an empty chat id gets nothing, `vault/access.rs:117`), with `bots.json` and `access.json`
  read again right before the send.
- **Codex adds a file of its own:** the owner's global `AGENTS.md` (or `AGENTS.override.md`) in the Codex home goes with the request, as
  in every chat. `project_doc_max_bytes=0` does not stop it and no flag that does was found. It goes to the engine the owner wrote it
  for, but it can change the reply's shape; the checks in question c still apply. Claude adds none (see the probe under Claude).

## The run has no tool that can act (question b)
One new process per run, ended when the run ends. Never the shared chat process.

### Codex
- `safe_args` with every user MCP server off (`codex/protocol.rs:109`, `FEATURES_OFF` `codex/mod.rs:67`), checked with
  `check_config` and `check_effective` (`codex/protocol.rs:129`, `:194`).
- `safe_args` already turns sub-agents off for every chat (`NO_SUB_AGENTS`: `agents.enabled=false` and a thread limit of 1) and
  already disables `view_image`, `multi_agent` and `multi_agent_v2`. Both are needed: on Codex 0.169.0 the features flags alone leave
  `collaboration.*` offered to most models, and `agents.enabled=false` takes it away.
- This run adds only: `--disable goals` and `-c tools.experimental_request_user_input.enabled=false`.
- `check_config` reads only the chat list, so this run also checks through `config/read` that `goals` is off.
- An ephemeral thread in an empty private folder, its own developer instructions (not the chat preamble), `outputSchema` on the turn.
- Every server request is declined (`codex/protocol.rs:163`).
- **Fail closed:** any item other than the user message, reasoning and the reply ends the run and drops the result. So does any
  message from another thread, and a second `thread/tokenUsage/updated`: a refused tool call sends no item, but it costs another
  model request.

What `docs/probes/s34-links-codex-probe.py` saw (Codex 0.169.0, fake model API on loopback, fake home, 0 real calls, 9 model names from
its bundled list; run it again after a Codex update): some tool names are **still offered** (`exec`, `wait`, `clock.sleep`;
`apply_patch` on gpt-5.5), but calling every one of them did nothing: `exec` and `wait` answer "code-mode host is disabled" and
`apply_patch` is rejected by the read-only sandbox. `clock.sleep` was called with wrong arguments only, so it is not confirmed; it has
nothing to act on. Calling them cost a second model request and a second usage report, which drops the result. A plain answer is one
request with one report, sent before the turn ends. With an ephemeral thread the prompt text was in no file under the Codex home (an
earlier probe). The owner's own Codex config was not part of the probe.
So the promise is "nothing it can call can act", not "no tool is offered".

### Claude
- The text chat arguments (`engine/claude/protocol.rs:103`): `--safe-mode --setting-sources "" --strict-mcp-config`
  with an empty MCP config, `--tools ""`, `--permission-prompts none`, plus `--no-session-persistence --disable-slash-commands`.
- The init gate (`engine/claude/protocol.rs:687`) already needs empty `tools`, `mcp_servers`, `plugins`, `agents`. Any tool use in the reply drops the result.
- No `--json-schema` (not checked that it keeps the tool list empty); Thoth parses the reply itself.
- A second model request (a second `message_start`) drops the result.
- Checked with `docs/probes/s34-links-claude-probe.py` on the pinned CLI (2.1.309, fake API, fake home, 0 real calls; run it again
  after a runtime update): the two added flags are accepted, the init lists are empty, one model request, no session file, and no
  `AGENTS.md` or `CLAUDE.md` file reaches the request (a control run without `--safe-mode` shows the marks would be seen). The CLI
  writes its own settings file in the account folder, as for every chat.

## The reply is untrusted data (question c)
- At most 64 KiB, one JSON object, unknown fields refused. Anything else: "Codex didn't finish."
- `type` is one of related, duplicate, conflict, stale, idea. `refs` must be known and different: 2 items, or 2 to 5 for an idea.
  A stale link's first item must be a memory.
- `why` at most 200 characters, `draft` at most 500, both through `clean()` (one line, no control characters, no secrets).
- At most 30 links, one per pair and type. A bad link is dropped alone.
- **Thoth, not the model, decides** the scope, the store, the tag and which buttons a card gets. `refs` only say what a card shows:
  they are never proof of where a `draft` came from.
- Shown as plain text only. No HTML, Markdown or clickable links. No text in logs.
- Kept in the app's memory only (no new file holding copies of private text), so it is gone when the app quits.
  A card whose item changed, was deleted or is no longer shared before the owner presses anything is not shown. If the change is
  found after a press, the card stays with the reason and nothing is written.

## What a click may change
- v1 changes memory and notes (decision 1). This section is memory; notes have more rules, in the next one.
- The model reads every item in one request, so **any `draft` may hold text from any item sent in that run**.
- Merge: two memories in the same scope. One click keeps one of the two texts, the one the owner picks, unchanged in its own store with
  its own tag, and deletes the other. The deleted one's pin moves over only to an untagged memory: pinning a tagged one asks first (`S32-pin-memory.md`). The button is "Keep this one", for a conflict too. Stale: delete or edit the memory.
- One click saves a `draft` only when everyone who would read the new memory can already read **every item sent in the run**, on
  either engine (a bot can change engine later). A run that sent a note with an engine limit offers no such click.
  Readers of All chats include every chat in `chat_narrow` (`vault/access.rs:124`).
  Otherwise the card has "Edit…" only: the card's own bot is preselected in "Who reads it", and the owner sees the full text before
  saving. A card with no bot (two All chats memories, say) has nothing preselected, and Save is off until the owner picks.
- A `draft` the owner did not change goes to the model store (`add_model`, chat id `links`), also when saved from "Edit…", and gets
  the "from file or web" tag if the run sent any note or tagged memory. It is the owner's only once the owner changes the text, and the
  screen says so.
- **One All chats memory and one bot's** are never merged and get no "Keep this one". A click deletes only what everyone who
  read it can still do without, so the All chats one is never deleted from such a card:

  | Card | Offered |
  |---|---|
  | conflict | Delete memory (the bot's), Open memory (All chats) |
  | duplicate | Delete memory (the bot's) |
  | stale, the old one is the bot's | Delete memory and Edit… (the bot's) |
  | stale, the old one is All chats | Open memory (All chats) |
  | any, only the All chats one is tagged "from file or web" | Open memory (All chats) |

  "Open memory" goes to that item on the Memory page, with one line that says why the card cannot delete it. The approved
  picture showed such a conflict with "Keep this one" on both; this rule replaces that example.
- **Ask first:** a "Keep this one" or "Delete memory" that would delete a memory not tagged "from file or web" and leave the
  tagged one of the same card shows both full texts and needs a second press.
- **A memory beside a note:** "Delete memory" asks first when someone who can read the memory cannot read the note: a bot on
  either engine the note is not shared with, an engine limit on the note, a chat narrowed without it, or access that cannot be
  read. The confirmation names those bots, or says that a limit is the reason. Worked out again at the click: if nobody loses the
  text any more, the delete goes ahead; if the list shown has changed and someone still loses it, it asks again.
- **"Edit…"** asks for no second confirmation, but before Save it shows the full text of every memory that will go, and says so
  when what will be saved is tagged "from file or web", following the owner's typing.
- Every button's rule is checked again in Rust at the click: a change the card does not offer, or one that asks first and was
  not confirmed, writes nothing.
- A card keeps its `why` line until the next run or quit, also when another item of that run has been deleted since (a v1
  limit: only the owner sees it, and it is never written to disk). Its `draft` is then no longer saved in one click: "Edit…"
  remains.
- A card whose note is moved or re-shared goes until the next run.
- "Dismiss, keep both" dismisses a card and keeps both items (an idea: "Dismiss idea"). "Back to map" closes it and keeps the
  suggestion. There is no ×.
- Caps stay: 20 model memories and 10 tagged per scope (`memory/tools.rs:40`), 8 KiB per scope (`memory/mod.rs:34`), 5 pins.

## Changing notes
The model saw at most the first 1,000 characters of a note, so no note is deleted or rewritten from a card alone.

| Pair on the card | Offered |
|---|---|
| note and note, conflict | Keep this one… on each (deletes the other note) |
| note and note, duplicate | Keep this one… on each, and Edit… |
| memory and note | Open note, delete or edit the memory. Never a note delete, never a merge across the two |
| stale | the old item is always a memory, as above |
| idea | a suggested memory, as above. No note is made from it |

- **Confirm first.** "Keep this one…" and a saved "Edit…" open a view with the **full current text** of the note that goes away (read
  from disk then), its category, who sees it, how many notes link to it (no line when none does) and what happens to the kept note.
  Only a second press there deletes. The view says the card was made from the start of each note.
  It also names the bots that can no longer read the removed text (they cannot read the kept note).
  A list of readers gives each bot's name, with "(always)" where that is so; "when relevant" is not written. Default, the one bot on
  two engines, is "Default" when both read alike, else "Default in Claude chats" or "Default in Codex chats", one entry for each
  level. The list of who would newly read a text names the engine after every name.
- **Keep this one** changes nothing in the kept note: its text and access stay as they are, so no bot or engine reads anything new.
  It is the same step for a conflict and a duplicate.
- **Edit…** (duplicate only) is the one way to a combined text: both full texts on screen and one field that starts with the kept
  note's full text. The kept note is the one fewer bots see; if equal, the one changed last. Saving asks the same confirm.
- **No suggested text for two notes**, on the card or in "Edit…". A `draft` may hold text of a third, restricted note, and the owner
  could copy it into a note more bots read.
- **Write nothing if anything changed.** Right before writing, both notes must still be what the run read: the revision of the whole
  file (`Summary.rev`, a hash, `vault/mod.rs:484`), the category and the note's access entries; the texts on screen are that revision.
  `Vault::delete` takes no revision today. The new delete, and the rewrite of a kept note, move the file aside, compare that file, and
  go on only if it matches, so a save by another program in that moment is not lost (one still writing into the open file can be).
  On a mismatch the file is moved back, never over another: if a new file has taken its name, both are kept and the owner is told.
  A file left aside by a crash is brought back at the next start, "Not shared".
- A note with an unsaved edit on the Notes page is not changed from Links: save or discard it first.
- **"Edit…" never widens.** The kept note keeps its access only if every bot and engine that can read it can also read the other one,
  at the same level or higher. Otherwise "Not shared" is preselected: Thoth then sets the note to "Not shared" (and removes rules that
  name it), and the owner shares it again with "Who sees it". The owner may instead keep its present access, with the bots that would
  newly read the other note's text listed. Engine limits combine to what both allow. A chat narrowed to some notes keeps the kept one
  only if it had both. Narrow first, then write the text, then remove the other: stopping half way never widens and never loses.
- "Not shared" rather than the lower level of each bot: the Notes screen sets access per category only. Rules on one note would let
  bots read it while the screen says "No bot sees this note yet".
- **Links** (`[[title]]`) in other notes are not rewritten. Links to a removed title point to no note until the owner edits them or
  undoes. The confirm view counts them (`owner_backlinks`, `vault/mod.rs:1140`).

PR 5 and 6 also:
- write nothing if the access file cannot be read or the narrowing cannot be saved;
- work out the readers again right before writing, and show the view again if they differ (a category or bot rule may have changed);
- keep an empty engine list (no engine may read) as it is, never drop it; reader lists say the engine as above;
- skip rules of bots that no longer exist when Undo puts access back;
- show "50 or more", or "cannot count" for two notes with one title, never a false 0 links (a real 0 has no line); Undo refuses
  over a title only if it was taken after the change;
- open the confirm view with the focus on Cancel, Esc cancels, and show note text as plain text with hidden characters visible.

## Undo never overwrites (question d)
Memory has no revision number, so Thoth compares the whole record.

- Before a change: every source must still equal what the run read (id, text, `updated_at`, provenance; `memory/mod.rs:62`).
  Pinning is not an edit, so a pin made or removed since the run does not stop a change.
- Before Undo: every memory the change wrote must still equal what it wrote, pin included, and every removed id must still be
  absent.
- One function does check and write while holding both stores' locks (owner first, then model; `memory/mod.rs:545`).
  Today's `add`, `edit` and `delete` lock one store per call, so they cannot be chained.
- Two files cannot be written as one: write the new first, remove the old after. A crash can leave a double, never a loss.
- Undo puts back the exact record. Today's `restore` (`memory/mod.rs:780`) refuses model memories and makes a new id, so PR 1 adds this.
- Changed since: write nothing, say why, drop that step. Refused (scope full, pin cap, a list of bots that can't be read): write
  nothing, say why, keep the step.
- A bot deleted or being deleted: a new memory saved for it went with it and counts as taken out, so Undo brings back every old
  memory and the card. If an old memory was that bot's, Undo writes nothing, says the bot was deleted and drops the step, so the
  step before it can be undone. Never half undone.
- History is in the app's memory and cleared when the owner leaves the page. Memory and note changes share it, newest first.

**Notes.** Today's Undo (`Vault::restore`, `vault/mod.rs:1017`) cannot be used as it is: it keeps only the last deleted note (a later
delete anywhere replaces it), gives it a new id, brings back no share, rule, label or engine limit, and cannot take back a changed text.
What carries over: the bytes are kept in memory and written back with no new text check or size cap (#337), and a folder is made
again safely (#348).

- Links keeps, per step: the removed note's bytes, id, category and access entries; for a changed kept note, its old bytes and entries.
- Undo writes nothing, and says why, if the kept note or its access is not as Links left it, a note with the removed id exists, or
  another note now has its title. The file is created only if none is there (today's `write_at` replaces, so this is new).
- Order: (1) create the removed note again, "Not shared"; (2) put back the kept note's old text; (3) last, put back the access of both.
  If a step fails, access stays narrow, the reason shows, and Undo goes on from that step; the file Undo itself made does not block it.
- It brings back the same id, category, title, text, share, rules, label, engine limit and chat narrowing. Rules of categories are
  whatever they are at that time; Undo does not change them.
- **A limit of v1:** Undo of "Edit…" puts the old engine limits back exactly. A chat that already got the combined text may then
  move to an engine that the deleted note did not allow.
- After leaving the page or quitting, a deleted note is gone, as after a delete on the Notes page. The confirm view says so.

## Limits and cost (question e)
- Fewer than 4 items: the button is off.
- At most 200 items and 48 KiB of item text (Thoth caps a Codex message at 64 KiB, `codex/mod.rs:50`). Order: All chats memory, bot memory,
  then notes newest first. A note sends its title and first 1,000 characters. The page says "Read 200 of 230. The rest were left out."
- One run at a time, only on a click, 120 s time limit, Cancel ends the process. Thoth never retries by itself, but Codex may resend a
  failed request (by default up to 4 times, and reconnect a stream 5 times), and a cancelled run may still count.
- Cost line: "Runs Codex once on 21 memories and notes. Counts toward your Codex usage limit." No money figure: Thoth does not know the plan.
- Estimate, not measured: 48 KiB of English is about 12,000 input tokens. PR 2 records the real number, for Thai text too.

## Acceptance criteria
- [x] L1 A test with seeded data shows the prompt holds no unshared note, no other-engine bot memory, no work-folder memory and no secret-like text.
- [x] L2 Two bots' memories are never on one card.
- [x] L3 A run changes no file under the app data folder (compare before and after).
- [x] L4 Codex and Claude run with the flags above; a fake engine that emits a tool item or reports a second model request (for Claude also: offers a tool) makes the run fail with nothing shown.
- [x] L5 Unknown ref, unknown type, too long text, secret-like draft, non-JSON and oversized replies are refused as above.
- [x] L6 Apply on a changed source writes nothing. Undo after an edit elsewhere writes nothing and says why. A merge is never half undone.
- [x] L7 No one-click save puts a `draft` where a bot or engine cannot read every item sent in the run. Test: a `draft` holding a
  restricted note's marker, with `refs` to two All chats memories, gets no such click.
- [x] L8 The Memory page shows a memory saved by Links correctly (chat id `links` is not a real chat).
- [x] L9 All states of the design (empty, running, none found, error, 200+ items) at 1200 and 420, keyboard and screen reader names as in the spec.
- [x] L10 Numbers: time to open the page, bundle before and after (the page is lazy loaded), input tokens of one real run.
- [x] L11 An unchanged `draft` is never saved as the owner's and never loses the outside tag. Undo gives back the old tag and pin.
- [x] L12 No card button deletes or rewrites a note by itself: the confirm view shows the full text of the note that goes away. It names the bots that lose that text.
- [x] L13 A note changed after the run (also past its first 1,000 characters), moved or re-shared: nothing is written.
- [x] L14 "Keep this one" leaves the kept note's text and access as they were. "Edit…" lets no bot or engine read text it could not
      read before, unless the owner chose it there with those bots
      listed. The Notes page shows the kept note's real access. A `draft` holding a restricted third note's marker never shows for notes.
- [x] L15 Undo of a note change gives back the same bytes, id, category and access, and writes nothing over an edit made elsewhere.
      Failing it at each step leaves no bot reading more than before the change and no text lost.
- [x] L16 A note with an unsaved edit on the Notes page cannot be deleted or rewritten from Links.
- [x] L17 Stopped while a file is aside, a mismatch, and a new file under the old name: no note disappears and none is overwritten.
- [x] L18 No card deletes an All chats memory while it also shows a bot's, and the two are never merged; the command refuses it too.
- [x] L19 A change that asks first writes nothing without the confirmation, and checks both memories again after it.
- [x] L20 "Delete memory" beside a note writes nothing without the confirmation when a reader of the memory cannot read the note
  at the click, and a confirmation of another list of readers does not count. When nobody loses the text any more, it deletes.

What the ticks stand on: automated tests for all 20, and the built macOS app with sample data for the parts an owner can press.
Four of them need a word more:
- L4: both engines pass with a fake engine. A real run was made with Codex only; Links v1 does not offer Claude.
- L8: a memory saved by Links has no chat to name, so the Memory page says "Saved by Codex" and the date. Covered by the test for a chat that is not there.
- L9: names and keyboard are checked by tests at 1200 and 420. Nobody has listened to the page with VoiceOver or used it on a touch screen.
- L10: the time is for 200 items on a CI runner, not for opening the page in the built app.

## Out of scope
- Merging a memory with a note. Rewriting links in other notes. Work-folder memory. Automatic or scheduled runs. Keeping results after quit. Search by meaning.

## Tasks
| PR | Layer | Content | Review |
|---|---|---|---|
| 1 | Rust, data | collect items, parse the reply, memory check-and-write with exact restore (tests: tag and pin come back; no code takes the two locks in the other order); no engine, no screen | Security |
| 2 | engine run | one-shot Codex and Claude, gates, time limit, Cancel, fake engine tests, probe file | Security |
| 3 | screen | sidebar button, page, run bar, filters, cards, map, states, 420; Dismiss | Tester, UX/UI |
| 4 | memory changes and Undo | Keep this one, Delete, Add, Edit…, undo line | Tester, UX/UI, Security |
| 5 | Rust, notes | delete and rewrite with revision check, narrowing, note history and restore | Security |
| 6 | note screens and Undo | confirm view, "Edit…" with both texts, unsaved edit guard | Tester, UX/UI, Security |

PR 3 ships only with PR 4 close behind: until then a card offers no change. Until PR 6 a note on a card has only "Open note",
and v1 is done when PR 6 is in.

## How to test, as the owner would
Built app, sample home, fake `codex` and `claude` that record what they receive. Never the owner's data.

1. With 3 memories: Find links is off and says why. Add a fourth.
2. Seed a duplicate pair, a conflict pair, an old memory with a newer note, two notes that suggest a fact,
   one unshared note with the word `UNSHARED-MARKER`, and a bot on the other engine with `OTHER-MARKER`.
3. Find links. Leave the page, come back, try Cancel on a second run.
4. Read what the fake engine got: neither marker is there.
5. Merge, delete and add. Undo all three, step by step.
6. Merge again, edit that memory on the Memory page, Undo: nothing changes and the reason shows.
7. Make the fake engine fail and reply with nonsense: the last cards stay, nothing changes.
8. Two long notes that differ only near the end, in two categories: Default and bot B read one; Default and bot C read the other,
   changed last. "Edit…": the field starts with that note's text and "Not shared" is preselected. Save and confirm: it is "Not
   shared". Undo: both are back with their text and access. "Keep this one…" instead: the kept note's text and access do not change.
   Repeat "Edit…" with a pair whose engine limits differ (set in the sample home's access file): only what both allow remains.
9. Open the confirm view, edit that note in another editor, press Delete: nothing changes.
10. Repeat at 420 wide with the keyboard only.

## Real calls (at most 3, none before PR 2)
Each uses the owner's usage limit; the team lead says go before each. Sample data only.

1. Codex, PR 2: reply fits the schema, no tool item, input tokens recorded, one usage report for the one reply.
2. Claude, PR 2: init lists empty, reply parses, no session file left.
3. PR 4 or PR 6, built app, one full run with a change and an Undo. Also the spare for a fix.

## Decided by the owner, 2026-12-23
| # | Question | Decision |
|---|---|---|
| 1 | May Links change memory only, or notes too? | Both memory and notes: Links v1 may delete and merge notes (the advice was memory only). Rules in "Changing notes" |
| 2 | Send the memory of a bot that uses the other engine? | No: its text stays with its provider; the page says how many were left out |
| 3 | Send "from file or web" memories not yet checked? | Yes: results keep the tag |
| 4 | Tag every unedited suggested text "from file or web" when the run sent any note? | Yes |
| 5 | Include work-folder memory? | Not in v1 |

## Numbers
| Measure | Value | Source |
|---|---|---|
| Real model calls | 2 of 3, both Codex, sample data; the third was not needed | Tester, 2026-12-24 and 2026-12-25 |
| Input tokens, 14 items (English and Thai) | 10,608 and 10,581 | the usage report of each run |
| Output tokens | 328 and 280 | the same |
| Time of the model's turn | 7.4 s and 6.7 s | the same |
| Planted pairs found | 6 of 6, both runs | the same |
| 200 items on screen | 509 ms at 1200 px, 708 ms at 420 px | CI, #383 |
| Links page, loaded when it opens (gzip) | JS 67.22 kB (22.58), CSS 12.94 kB (3.41) | #383 |
| Main JS, before Links and now (gzip) | 527.28 kB (165.18) to 529.08 kB (165.65) | #375 and #383 |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | changes asked: draft scope, draft store, Codex's own `AGENTS.md` | 3f6e3b8 | internal report |
| Security | pass | 70f61d9 | internal report |
| Tester, UX/UI, Security | pass on each PR that needed them, at the commit that was merged | see each PR | #373 to #376, #378 to #384 |

## Log
- 2026-12-23: created (draft). Tool list checked with a fake model, see question b.
- 2026-12-23: after Security's review, a suggested text is treated as coming from everything sent in the run.
- 2026-12-23: owner decided the five questions; notes can be deleted and merged, with the rules in "Changing notes".
- 2026-12-23: four points settled with the design: "Dismiss, keep both" and "Back to map" (no ×), keeping one note leaves its access, changed cards, what "Edit…" keeps.
- 2026-12-24: the owner chose the map look: every item is on the map in words, a suggestion opens from the label on its thread.
- 2026-12-24: v1 runs with Codex only, and the page says so. The Claude run is in the code and tested with a fake engine.
- 2026-12-25: the owner approved the note screens (#383). The second real run went through finding, deleting a note, merging two memories and both Undos.
- 2026-12-27: the owner approved the clearer words (#384) and waived the app check for that PR only, so those words were not tried in the real app. Story closed; see `docs/retro/2026-12-27-s34-links.md`.
