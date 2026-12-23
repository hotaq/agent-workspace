# S34: Links
Status: draft · Owner: Dev · PR: — · Plan step: after S33

## Goal
The owner can press one button, see which memories and notes say the same thing, disagree or are out of date,
and fix a memory with one click that can be undone. The model only suggests. The owner decides.

Design: direction B (cards with a small map), `docs/design/S34-graph/spec.md` on `uxui/s34-graph-mocks` @ b89d523f.
Code references below are to `src-tauri/src/` on main @ 23457edd.

## What the run reads (question a)
The run is one request to one engine: the engine and model a new Default chat would use.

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
  for, but it can change the reply's shape; the checks in question c still apply. Claude was not checked for this: PR 2 does, with a marker.

## The run has no tool that can act (question b)
One new process per run, ended when the run ends. Never the shared chat process.

### Codex
- `safe_args` with every user MCP server off (`codex/protocol.rs:109`, `FEATURES_OFF` `codex/mod.rs:67`), checked with
  `check_config` and `check_effective` (`codex/protocol.rs:129`, `:194`).
- This run also sets: `--disable view_image --disable multi_agent --disable goals`,
  `-c tools.experimental_request_user_input.enabled=false`,
  `-c features.multi_agent_v2.max_concurrent_threads_per_session=1`.
- `check_config` reads only the chat list, so this run also checks through `config/read` that `view_image`, `multi_agent` and `goals`
  are false and the thread limit is 1.
- An ephemeral thread in an empty private folder, its own developer instructions (not the chat preamble), `outputSchema` on the turn.
- Every server request is declined (`codex/protocol.rs:163`).
- **Fail closed:** any item other than the user message, reasoning and the reply ends the run and drops the result. So does any
  message from another thread, and a second `thread/tokenUsage/updated`: a refused tool call sends no item, but it costs another
  model request.

What a probe saw (Codex 0.169.0, fake model API on loopback, fake home, 0 real calls, 9 model names from its bundled list):
some tool names are **still offered** (`exec`, `wait`, `collaboration.*`, `clock.sleep`; `apply_patch` on gpt-5.5), but the calls tried did nothing:
`exec` answers "code-mode host is disabled", `spawn_agent` is refused, `apply_patch` is rejected by the read-only sandbox,
`view_image` is gone. A second probe (Security) tried `wait` and the other sub-agent calls: none could act. `clock.sleep` is not
confirmed for a model that offers it. With an ephemeral thread the prompt text
was in no file under the Codex home. The owner's own Codex config was not part of the probe.
So the promise is "nothing it can call can act", not "no tool is offered". PR 2 commits this probe so a Codex update is re-checked.

### Claude
- The text chat arguments (`engine/claude/protocol.rs:103`): `--safe-mode --setting-sources "" --strict-mcp-config`
  with an empty MCP config, `--tools ""`, `--permission-prompts none`, plus `--no-session-persistence --disable-slash-commands`.
- The init gate (`engine/claude/protocol.rs:687`) already needs empty `tools`, `mcp_servers`, `plugins`, `agents`. Any tool use in the reply drops the result.
- No `--json-schema` (not checked that it keeps the tool list empty); Thoth parses the reply itself.
- The two added flags were seen in the help of CLI 2.1.332 only. PR 2 checks them on the version the app expects.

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
  A card whose item changed, was deleted or is no longer shared is not shown.

## What a click may change
- **v1 changes memory only.** A note on a card has "Open note", no delete and no merge (decision 1).
- The model reads every item in one request, so **any `draft` may hold text from any item sent in that run**.
- Merge: two memories in the same scope. One click keeps one of the two texts, the one the owner picks, unchanged in its own store with
  its own tag, and deletes the other. The deleted one's pin moves over only to an untagged memory: pinning a tagged one asks first (`S32-pin-memory.md`). Conflict "Keep A" deletes the other memory. Stale: delete or edit the memory.
- One click saves a `draft` only when everyone who would read the new memory can already read **every item sent in the run**, on
  either engine (a bot can change engine later). A run that sent a note with an engine limit offers no such click.
  Readers of All chats include every chat in `chat_narrow` (`vault/access.rs:124`).
  Otherwise the card has "Edit…" only: the owner picks the scope, starting at the narrowest, and sees the full text before saving.
- A `draft` the owner did not change goes to the model store (`add_model`, chat id `links`), also when saved from "Edit…", and gets
  the "from file or web" tag if the run sent any note or tagged memory. It is the owner's only once the owner changes the text, and the
  screen says so.
- Caps stay: 20 model memories and 10 tagged per scope (`memory/tools.rs:40`), 8 KiB per scope (`memory/mod.rs:34`), 5 pins.

## Undo never overwrites (question d)
Memory has no revision number, so Thoth compares the whole record.

- Before a change: every source must still equal what the run read (id, text, `updated_at`, `pinned`, provenance; `memory/mod.rs:62`).
- Before Undo: every memory the change wrote must still equal what it wrote, and every removed id must still be absent.
- One function does check and write while holding both stores' locks (owner first, then model; `memory/mod.rs:545`).
  Today's `add`, `edit` and `delete` lock one store per call, so they cannot be chained.
- Two files cannot be written as one: write the new first, remove the old after. A crash can leave a double, never a loss.
- Undo puts back the exact record. Today's `restore` (`memory/mod.rs:780`) refuses model memories and makes a new id, so PR 1 adds this.
- Changed since: write nothing, say why, drop that step. Refused (scope full, pin cap): write nothing, say why, keep the step.
- History is in the app's memory and cleared when the owner leaves the page.

## Limits and cost (question e)
- Fewer than 4 items: the button is off.
- At most 200 items and 48 KiB of item text (Thoth caps a Codex message at 64 KiB, `codex/mod.rs:50`). Order: All chats memory, bot memory,
  then notes newest first. A note sends its title and first 1,000 characters. The page says "Read 200 of 230. Older notes were left out."
- One run at a time, only on a click, 120 s time limit, Cancel ends the process. Thoth never retries by itself, but Codex may resend a
  failed request (by default up to 4 times, and reconnect a stream 5 times), and a cancelled run may still count.
- Cost line: "Runs Codex once on 21 memories and notes. Counts toward your Codex usage limit." No money figure: Thoth does not know the plan.
- Estimate, not measured: 48 KiB of English is about 12,000 input tokens. PR 2 records the real number, for Thai text too.

## Acceptance criteria
- [ ] L1 A test with seeded data shows the prompt holds no unshared note, no other-engine bot memory, no work-folder memory and no secret-like text.
- [ ] L2 Two bots' memories are never on one card.
- [ ] L3 A run changes no file under the app data folder (compare before and after).
- [ ] L4 Codex and Claude run with the flags above; a fake engine that emits a tool item or reports a second model request (for Claude also: offers a tool) makes the run fail with nothing shown.
- [ ] L5 Unknown ref, unknown type, too long text, secret-like draft, non-JSON and oversized replies are refused as above.
- [ ] L6 Apply on a changed source writes nothing. Undo after an edit elsewhere writes nothing and says why. A merge is never half undone.
- [ ] L7 No one-click save puts a `draft` where a bot or engine cannot read every item sent in the run. Test: a `draft` holding a
  restricted note's marker, with `refs` to two All chats memories, gets no such click.
- [ ] L8 The Memory page shows a memory saved by Links correctly (chat id `links` is not a real chat).
- [ ] L9 All states of the design (empty, running, none found, error, 200+ items) at 1200 and 420, keyboard and screen reader names as in the spec.
- [ ] L10 Numbers: time to open the page, bundle before and after (the page is lazy loaded), input tokens of one real run.
- [ ] L11 An unchanged `draft` is never saved as the owner's and never loses the outside tag. Undo gives back the old tag and pin.

## Out of scope
- Deleting, merging or editing notes. Work-folder memory. Automatic or scheduled runs. Keeping results after quit. Search by meaning.

## Tasks
| PR | Layer | Content | Review |
|---|---|---|---|
| 1 | Rust, data | collect items, parse the reply, check-and-write with exact restore (tests: tag and pin come back; no code takes the two locks in the other order); no engine, no screen | Security |
| 2 | engine run | one-shot Codex and Claude, gates, time limit, Cancel, fake engine tests, probe file | Security |
| 3 | screen | sidebar button, page, run bar, filters, cards, map, states, 420; Dismiss and Keep both | Tester, UX/UI |
| 4 | changes and Undo | Keep, Merge, Delete, Add, Edit, undo line | Tester, UX/UI, Security |

PR 3 ships only with PR 4 close behind: until then a card offers no change.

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
8. Repeat at 420 wide with the keyboard only.

## Real calls (at most 3, none before PR 2)
Each uses the owner's usage limit; the team lead says go before each. Sample data only.

1. Codex, PR 2: reply fits the schema, no tool item, input tokens recorded, one usage report for the one reply.
2. Claude, PR 2: init lists empty, reply parses, no session file left.
3. PR 4, built app, one full run with a change and an Undo. Also the spare for a fix.

## Open decisions for the owner
| # | Question | Advice |
|---|---|---|
| 1 | May Links delete or merge a note? The design's "Keep A" would delete a note. | No in v1: the model saw only the start of the note, and a memory change is small and easy to undo |
| 2 | Send the memory of a bot that uses the other engine? | No: its text stays with its provider; the page says how many were left out |
| 3 | Send "from file or web" memories not yet checked? | Yes: stale and wrong ones are what Links should catch; results keep the tag |
| 4 | Tag every unedited suggested text "from file or web" when the run sent any note? New chats of that scope then start as holding outside content. | Yes: the model read all of them, and Thoth cannot know where a note's text came from |
| 5 | Include work-folder memory? | Not in v1: the design has no place to show it |

## Numbers
| Measure | Value | Source |
|---|---|---|
| Real model calls so far | 0 | this story |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | changes asked: draft scope, draft store, Codex's own `AGENTS.md` | 3f6e3b8 | internal report |
| Security | pass | 70f61d9 | internal report |

## Log
- 2026-12-23: created (draft). Tool list checked with a fake model, see question b.
- 2026-12-23: after Security's review, a suggested text is treated as coming from everything sent in the run.
