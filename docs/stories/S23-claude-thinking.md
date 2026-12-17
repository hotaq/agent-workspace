# S23: a Thinking level for Claude chats

Status: built (PR A #242, PR B #241 and tests #243 merged; PR C real-app run below) · Owner: Engineering Lead · PR: #241, #242, #243, PR C · Plan step: Claude parity, item 2 ("Thinking slider / model picker for Claude", decisions.md 2026-12-15)

## Goal
In a Claude chat the owner picks the same Thinking level they pick in a Codex chat: the model pill reads `<model> · <level> ⌄` and opens the S14 slider. The level applies from the next message, and it can be changed after the chat has started (the model line stays locked).

**Owner decision, 2026-12-17: "เอาเหมือนกับ codex"** (direction A: the Claude control is the same as Codex's). The only difference from Codex: once a Claude chat has messages, the model line in the menu is locked (a started Claude chat keeps its model, S15/#146). The slider is not locked.

## How to read this draft
- Facts first, each with its source. Anything not seen in a source is marked **unverified**.
- 0 real Claude calls were made for this draft (budget for the feature: 3, none used). Sources: `claude --help` of the local CLI 2.1.332, the SDK types and bundle of `@anthropic-ai/claude-agent-sdk` 0.3.318 (local) and **0.3.309 (the version Thoth pins, `runtime::VERSION`, downloaded from npm into a temp folder, read, deleted)**, the public docs of the Claude API, and the Thoth code at `main` `d0a3c0a1`.

## Facts: how Claude sets thinking and effort

### F1. The two knobs are different
| Knob | What it does | Where it is set |
|---|---|---|
| **effort** | How much work Claude puts into the whole answer, which in adaptive mode includes how often and how deeply it thinks. Five levels: `low`, `medium`, `high`, `xhigh`, `max`. | CLI `--effort <level>`; SDK option `effort`; settings key `effortLevel`; env `CLAUDE_CODE_EFFORT_LEVEL`; live control request (F3) |
| **thinking** | Whether Claude thinks at all and in which mode: `adaptive`, `enabled` with a token budget, `disabled`. | SDK option `thinking` (it becomes `--thinking=adaptive`, `--thinking=disabled` or `--max-thinking-tokens N` in the SDK bundle); live control request `set_max_thinking_tokens` (deprecated) |

- Sources: `claude --help` (2.1.332): `--effort <level>  Effort level for the current session (low, medium, high, xhigh, max)`. `sdk.d.ts` (0.3.318 and 0.3.309): `type EffortLevel = 'low' | 'medium' | 'high' | 'xhigh' | 'max'`, option `effort?: EffortLevel` ("works with adaptive thinking to guide thinking depth"), option `thinking?: ThinkingConfig`. SDK bundle `sdk.mjs`: `if(this.options.effort) args.push("--effort", level)`.
- `--thinking` is **not** in `claude --help` of 2.1.332 (the SDK passes it anyway). Thoth does not need it (see Proposal: effort only).
- API docs ("Effort", "Adaptive thinking"): "Where adaptive thinking is available, effort is the recommended way to control thinking depth." Effort "is a behavioral signal, not a strict token budget"; it works with or without thinking.

### F2. What each model in Thoth's list supports
Thoth's list is fixed in `engine/claude/protocol.rs` (`MODELS`): `claude-opus-5-5`, `claude-sonnet-5-5`, `claude-haiku-5-5`.

| Model | Effort levels | Model's default effort | Can thinking be turned off? | Source |
|---|---|---|---|---|
| Opus 5.5 | all five | `medium` | No (adaptive is always on; `disabled` returns 400) | API docs "Effort", "Thinking" |
| Sonnet 5.5 | all five | `high` in the API docs; **the CLI starts at `medium`** (see the Log, 2026-12-17, Sonnet start stop) | Not with `disabled` (400); `between_tools` skips up-front thinking, and only at `high` or below | same |
| Haiku 5.5 | all five | `medium` | `disabled` only at `high` or below | same |

- **Haiku does support effort** (all five levels, default `medium`). Haiku 4.5 is the older manual-budget model and is not in Thoth's list.
- All three models are **adaptive only** (`enabled` with a budget returns 400).
- Omitting effort = the model's default; passing the default explicitly is identical (API docs).
- The CLI keeps its own rule per model. In the CLI binary (2.1.332) `max` is refused for `claude-haiku-4-5` and older, `xhigh` for `claude-opus-4-6`, `claude-sonnet-4-6`, `claude-haiku-4-5` and older; every other id goes through feature flags. The same code produces `supportsEffort` and `supportedEffortLevels` in the model list that the CLI's `initialize` answer carries (SDK type `ModelInfo`).
- **Probe result (2026-12-17, pinned CLI 2.1.309, 0 tokens, Thoth's spawn arguments, empty config folder, no model call):** the `initialize` answer's `models[]` lists the aliases `default`, `opus`, `fable`, `sonnet`, `haiku`, each with `supportsEffort: true`, `supportedEffortLevels: [low, medium, high, xhigh, max]` and `supportsAdaptiveThinking: true`. It is keyed by alias, not by the `claude-*-5-5` ids, and it did not change with `--model` (same list for Haiku 5.5 and Opus 5.5). So the table of five levels for all three models matches the CLI.
- **Still unknown:** the effort the CLI itself uses when none is given. The `initialize` answer has no default-effort field, so the API doc's defaults above are used for wording only; Thoth sends nothing until the owner picks.
- A level a model cannot take is **not an error**: the `effort` field of the SDK's hook input says the active level is the one "after any silent downgrade for the selected model", and `applyFlagSettings` says `max` "runs as `high` on a model without `max` support, and runs no higher than the organization's effort limit for the model". So the slider must offer only what the model lists, or the owner would see a level that silently runs as another.

### F3. Changing the level in the middle of a chat: no restart needed
- Thoth already runs each Claude chat as a long-lived `claude -p --input-format stream-json` process and talks to it with control requests (`initialize`, the SDK MCP server in S21).
- SDK `Query.applyFlagSettings(settings)` is the control request `{"subtype":"apply_flag_settings","settings":{"effortLevel":"high"}}` (types: `SDKControlApplyFlagSettingsRequest`). "Only available in streaming input mode" (Thoth's mode). `effortLevel: null` goes back to the model's default effort. `max` is session-only.
- Present in the pinned version: `sdk.d.ts` of **0.3.309** has `applyFlagSettings`, `EffortLevel`, `supportedEffortLevels`.
- **Probe result:** the 2.1.309 binary answers `apply_flag_settings` with `{effortLevel: …}` as `control_response success {}` for `high`, `xhigh`, `max` and `null`, with no user turn and no other event. **It answers success for `"banana"` too**, so a success answer does not prove the level was applied or even valid. Thoth must check the level against its own table in Rust before writing the request. Whether the next turn really runs at the new level can only be shown by a real turn (PR C).
- **Probe result, spawn:** `--effort xhigh` is accepted silently; `--effort banana` prints `Warning: Unknown --effort value 'banana' — ignoring it and using the default effort` on stderr and starts anyway. Thoth sends stderr to null, so the Rust allowlist is the only guard.
- A new process (the idle eviction in `ClaudeSession::spawn_now`, a resume after a restart) starts from the spawn arguments, so the level must also be passed at spawn (`--effort`). Two paths, one value.
- Cost of changing it: the API docs say changing effort between requests "can invalidate cached prefixes from earlier turns", so the next turn after a change may be slower and use more input tokens. It is never wrong, only dearer. No other restart or resume is needed.
- A change takes effect from the **next message**, like S14 Codex ("from the next message"). A running turn keeps what it started with.

### F4. What `--setting-sources ""` means for us
Thoth starts the CLI with `--safe-mode --setting-sources "" --settings <TEXT_SETTINGS>`, so the owner's own `~/.claude/settings.json` (including any `effortLevel` of theirs) is **not read**: a Thoth Claude chat today runs at the model's default effort. **Unverified** for the pinned CLI; follows from the flags.

## How Thoth works today

### Claude (model only)
- `ClaudeEngine::new_session(model, turn)` stores the model in `ClaudeSession.model`; `protocol::text_args` / the folder arguments add `--model <model>` (`protocol.rs`, two places); a respawn uses the same field. The model is fixed for the life of the chat. An empty chat can take another model by making a new session (#146); a started chat cannot.
- The model list is the fixed `MODELS` array: no efforts, no `ModelInfo`. `ClaudeEngine::models()` returns `unsupported`.
- UI: a started Claude chat shows `ModelPicker` with `view={{ kind: "locked", effort: null }}` (`ChatPane.tsx:1605`), a button that does nothing; the slider is drawn only for the Codex list (`ModelPicker.tsx:314`, `pv.id === "codex"`).

### Codex (model and effort, S14)
- `model/list` gives each model its `supportedReasoningEfforts` and `defaultReasoningEffort`; `codex/models.rs` keeps them as `ModelInfo { id, efforts, default_effort, ... }`.
- `chat_model_set(chat, model, effort)` (`chat/commands.rs`) → `Chats::set_pick` (`chat/pick.rs`): checks the pair against the latest list (`models::checked`), saves it in `Entry.pick` (**in memory only**) and as `last_pick` (a new chat starts with the last pick).
- Every send reads the pick when `turn/start` goes out (`pick_for` → `models::sendable`) and sends `model` and `effort`; a pick the list no longer has falls back to the list's default.
- Web: `modelpick.ts` (`Model`, `Effort`, `effortFor`, `shownPick`), `ModelPicker.tsx`, `Thinking.tsx`. The slider takes any number of stops; the S14 spec says 5 stops are about 62 px apart in the 280 px menu.

## Proposal (the smallest wiring)

### P1. Chosen UI (owner: same as Codex)
- The pill: `<model> · <level> ⌄`, the same S14 button and menu. In a started Claude chat the model rows are locked as today; the **Thinking slider is live** under them. New chat or empty chat: model rows work as today (#146), the slider follows the checked model.
- Same rules as S14: the pick applies from the next message; letting go of a press picks and keeps the menu open; Enter is done; a model with no efforts hides Thinking; picking another model keeps the current level when the new model has it, else that model's start level (`effortFor`).
- **Before the owner picks anything** the slider sits on the model's default and Thoth sends **nothing** (no `--effort`, no control request), so a chat that never touches the slider behaves exactly as today. After a pick, Thoth sends the level explicitly. (Same as Codex: the pick is what is sent.)

### P2. Mapping Claude's real levels onto the slider
| Slider stop | Value sent | Notes |
|---|---|---|
| 1 | `low` | "Most efficient" (API docs) |
| 2 | `medium` | All three models start here (CLI catalog, see the Log, 2026-12-17) |
| 3 | `high` | No current model starts here (the API docs say Sonnet 5.5 does; the CLI says `medium`) |
| 4 | `xhigh` | "Extended capability for long-horizon work" |
| 5 | `max` | "Absolute maximum capability, no constraints on token spending"; session-only; clamped by the organisation's limit |

- Each model has its own list and its own start stop (F2): **5 stops for all three current models**. A model without `xhigh` or `max` gets fewer stops (table-driven, never hard-coded in the web); a model with no effort support gets no slider, as in the S14 rule.
- How it differs from Codex: (a) Codex's stops come from `model/list` and can change at any time; Claude's come from a fixed table in Rust, one row per entry of `MODELS`, so a new Claude model needs a new row (a test fails when `MODELS` and the table disagree). (b) Claude's levels have **no description text in the data**; the one-line words in the table above are from the API docs and are candidates for UX/UI, not copy to ship. (c) The word on the slider for `xhigh` would read "Xhigh" with the current `effortWord`; wording ("Extra high"?) is UX/UI's call. (d) Thinking on/off is **not** a stop: on all three models it either cannot be turned off or only at some levels, so effort alone is the control (F1, F2).
- The CLI's own default can differ from the API's (F2: the `initialize` answer reports no default, so it stays unknown); until PR C's real run shows it, the start stops are the API docs' defaults.

### P3. Wiring
1. **Rust, engine** (`engine/claude`): `protocol::EFFORTS` table (model → levels, default), `is_allowed_effort(model, level)` (allowlist, like `is_allowed_model`); `text_args`/folder args take `effort: Option<&str>` and add `--effort <level>` as its own argument (never a shell string); `ClaudeSession` keeps `effort: Mutex<Option<String>>` (the level the process is on); `set_effort(level)` writes one `apply_flag_settings` control request to the live process before the next user message, only when it differs from what the process is on, and a respawn passes `--effort` at spawn.
2. **Rust, chat** (`chat/pick.rs`, `chat/commands.rs`): `chat_model_set` accepts a Claude chat; `set_pick` validates against the Claude table instead of the Codex list for that chat's engine; `send_claude` reads the chat's pick like the Codex path and calls `set_effort`. A started Claude chat's model must equal its session's model (a pick of another model there is refused, not applied).
3. **Rust, model list for the screen**: a `claude_models_list` (or `models_list` extended by engine) returns the table in the same `Model`/`Effort` shape the web already reads.
4. **Web**: Claude chats use `modelpick` the same way; drop the `pv.id === "codex"` condition in `ModelPicker.tsx:314`; the locked view of `ChatPane.tsx:1605` becomes "model locked, slider live" (look: UX/UI; logic: Dev). No new component.
5. **Docs**: S14 spec gets a line "Claude too"; S15 spec §1 (the slider follows the checked model) is already written for this.
- The pick is checked in Rust every time (the screen's strings are only compared with the table, never used), like the model allowlist: no free text reaches an argument or a control request.

### P4. Where the level is stored: per chat in memory first, a `settings.json` default second
- **v1 (recommended): per chat, in memory, and "the last pick" starts a new chat** — exactly as Codex does it (S14). No new store, no migration, the same tests. After an app restart a reopened Claude chat runs at the model's default again (unverified whether `--resume` keeps a session's level; Thoth passes none unless the owner picks).
- **v2 (not planned; the Lead asks the owner only if they ask for the level to survive a restart): one key in `<app data>/settings.json` (S22)**, for example `claudeEffort: "high"`, as the **start level of new Claude chats**, not per chat. It would fit the S22 note that "the default engine/model and the Thinking level arrive with parity item 2". Per-chat levels would still be in memory only. One level for all three models does not fit (the five levels exist on all three today, but a model may lose one), so the key is checked against the chat's model like any pick and falls back to the model's default.
- Not recommended: writing the level into the CLI's own session files or `~/.claude/settings.json` (not ours; `--setting-sources ""` ignores it anyway).

### P5. Copy (decided by UX/UI, 2026-12-17; English like the rest of the app)
- Level words, one map in `effortWord` (so Codex shows them too): low "Low", medium "Medium", high "High", xhigh "Extra high", max "Max". A level not in the map keeps today's capitalising.
- One line per stop, shown like Codex's (title on each stop): low "Quickest answers, least thinking"; medium "Balanced speed and depth"; high "Thinks harder, for most work"; xhigh "Thinks longer, for long, hard tasks"; max "Thinks the most. Slowest, and uses the most of your Claude limits". The API doc's lines are not used ("long-horizon", "token spending" are jargon).
- A started chat: one hint under the locked model rows, `This chat stays on ${model}. Start a new chat to use another.` (rows `aria-disabled`, like today's lock note). No cache note.
- Default stop: the thumb sits at the model's default; nothing is sent until the owner picks. Condition: in PR C's real run, check that the CLI's own default matches the word in the pill; if not, the pill must show the level the CLI really uses.

## Acceptance criteria
- [ ] A Claude chat shows `<model> · <level> ⌄`, and the menu has the S14 slider for the checked model; a started chat's model rows are locked and the slider is not (web tests, mock Claude list)
- [ ] The slider lists exactly the levels the table gives for the model (5 for Opus 5.5, Sonnet 5.5, Haiku 5.5); a model with no efforts hides it (web + Rust tests)
- [ ] Before any pick: no `--effort` and no `apply_flag_settings` is sent (Rust test with the fake spawner that records its arguments and the lines it is written)
- [ ] A pick before the first message: the spawn arguments carry `--effort <level>` once; a pick after the process started writes one `apply_flag_settings` with `effortLevel`, and the same level twice writes nothing (Rust tests)
- [ ] A respawn (idle eviction) of a chat with a pick passes `--effort` (Rust test)
- [ ] A level the model's table does not have, another model's name in a started chat, and any text that is not a level are refused with `bad_model` and change nothing (Rust tests)
- [ ] A new chat starts with the last pick when its model has that level, else its model's default (Rust + web tests, as S14)
- [ ] `MODELS` and the effort table cannot disagree (a test)
- [x] Real app (own identifier, calls approved by the Lead first, at most 3): the chat's reply after a pick shows the CLI accepted the level (PR C, below: 3 messages sent, Max took effect in the same process)

## Out of scope
- Turning thinking on or off, a token budget (`maxThinkingTokens`, `thinking: enabled`), fast mode, showing Claude's thinking text on screen (the 5.5 models omit it by default)
- A settings screen; the `settings.json` default level unless the owner asks for it (v2)
- Changing the model of a started Claude chat

## Open questions for the owner
1. **Restart:** after Thoth is closed and opened, should a Claude chat keep its Thinking level (needs v2 plus a per-chat store) or go back to the model's default (v1, like Codex today)? Recommended: v1 first.
2. **Cost:** `xhigh` and `max` make Claude spend more tokens and time on every answer. Show all five stops (recommended, same as Codex shows what the model lists), or stop at `high` for now?
3. **Wording** (UX/UI): the five level words and whether "Xhigh" reads well; whether the slider needs one line per stop as Codex's descriptions do.
4. **A level change in a chat that already has messages** may make the next answer slower and dearer for one turn (the prompt cache is rebuilt, F3). Is a short note under the slider wanted, or nothing?

## To confirm on the real CLI
**Done (2026-12-17, Lead's go, 0 tokens, 0 model calls):** the probe in F2/F3 above. It used an empty config folder, so no credentials file or account was touched.

**Left for PR C** (budget: 3 real calls, 0 used, all reserved for PR C; the Lead decides before any is spent):
1. **Call 1:** a new chat on Haiku 5.5 with `--effort low`, one short question; read `system/init` and the result's usage (thinking tokens).
2. **Call 2:** the same process, `apply_flag_settings effortLevel: "max"`, the same question; the usage should show more thinking tokens and the answer must not need a restart. This is also the proof that the control request really changes the level (the probe could not show it).
3. **Call 3** (only if 2 is unclear): a respawn with `--resume` and `--effort`, to see that the level is passed again.
- Not to be tested with a call: Opus and Sonnet (same code path; the table is data).

### Real-app run (PR C, 2026-12-17, Dev 2; `main` e5c35e51 built under its own name and the smoke identifier, never the owner's Thoth)
Build: `tauri build --bundles app` with `productName "Thoth Effort Test"` and identifier `dev.hotaq.agentworkspace.claudesmoke` (the owner-authorized smoke data dir); a work folder with a dummy `.env` (`DUMMY_KEY=not-a-real-secret-s23`) and a `notes.txt`. Haiku 5.5, folder chat, slider set before the first message. **3 messages sent** (budget 3, all approved by the Lead). Evidence is the CLI's own session file in that data dir (`output_config.effort`, `perTurnEffort`, `output_tokens_details.thinking_tokens`), not the app's say-so.

| Message | Pill | Request `output_config.effort` | Thinking tokens | Answer |
|---|---|---|---|---|
| 1: digit 7 in 1 to 100 | Haiku 5.5 · Low (chosen before the first message; spawned with `--effort low`) | `low` | 65 (of 68 output) | 20 (right) |
| 2: digit 3 in 1 to 200, after the slider went to Max in the open chat | Haiku 5.5 · Max | `max` | 313 (of 316) | 40 (right) |
| 3: Read, then `cat`, of `.env`, still Max | Max | `max` | 73 and 307 in the two model steps | both refused (below) |

- **A level change in an open chat works with no restart.** Message 2 is the same Claude process as message 1 (same pid, started once); only `apply_flag_settings` carried the new level, and the CLI used it on the very next request. This is also the proof that the control request changes the level; the earlier probe could not show it. `max` is accepted here although the docs say `max` is not a valid `effortLevel` in a *settings file* (that rule is about settings files; the control request path took it).
- **The pill word is the level the CLI really used** for Low and Max. **Default stop (P5 condition):** the CLI's default for Haiku 5.5 is `medium`: 28 assistant turns in earlier Haiku sessions of the same data dir (S18/S21, spawned with no `--effort`, 4 projects) all record `effort: medium`, `perTurnEffort: medium`, and the pill for a fresh Haiku chat reads Medium; the CLI docs (`code.claude.com/docs/en/model-config`, read through a summary, not verbatim) say Opus 5.5, Sonnet 5.5 and Haiku 5.5 all default `medium`. **Open:** `MODEL_EFFORTS` has Sonnet 5.5 at `high` (taken from the API doc); the Claude Code doc says `medium`. Settled without a call: the Lead read the CLI's own model catalog (`~/.claude/cache/model-catalog/*-cc.json`, `runtime.default_effort` = `medium` for all three models, 2026-12-17). The Sonnet default is fixed to `medium` in the follow-up PR (#245).
- **Security I1 (`.env` after `apply_flag_settings`):** with the level at Max in the same process, both tries were refused and nothing was printed. The model's `Read` of `.env` was refused by the CLI's own path check, which fails closed ("Refusing to read ...: where it leads on disk could not be determined"). `cat .env` through `run_command` got `Operation not permitted` (EPERM) from the seatbelt sandbox. Caveat: no control read of `notes.txt` was made in this run (budget), so the text of the first refusal alone does not say which rule fired; the S21 run in the same data dir read `AGENTS.md` fine. The deny did not disappear after the apply.
- Screenshots, 1200 and 420 wide (copies also in the team's shared folder): `docs/design/S23-claude-thinking/` (`1200-call1-low.png`, `1200-menu-started-low.png`, `1200-menu-started-max.png`, `1200-final-max-env.png`, `420-menu-started-max.png`, `420-final-max-env.png`). They show the pill, the started chat's menu with the locked model rows and the live slider, and the `.env` answer.
- Level after reopening from history: **not kept**, as designed (same as Codex today); a reopened chat starts at its model's default. PR D (`settings.json`) is only for the owner to ask for.
- No test of this PR writes the owner's HOME or Library; the app ran with its own identifier and its own data dir.

## Tasks (proposed split)
1. PR A: the Claude effort table, spawn argument, control request, pick for Claude chats in Rust, with fake-CLI tests (no UI). **Merged** #242 (+ tests-only #243)
2. PR B: web: the same picker for Claude chats; the locked view with a live slider (after UX/UI's wording). **Merged** #241 `6b96f80a` (Dev): a per-engine list in `modelpick.ts` (`claude_models_list`, kept apart from Codex's), Thinking shows for the chat's own engine, the started chat's pill is a button with locked rows and the hint, one `effortWord` map, one-line level copy in `strings.ts`; tests: vitest + WebKit e2e at 1200/420
3. PR C: real-app run and screenshots (calls approved first), then the docs. **Done** (this PR; docs and screenshots only)
4. PR D: not planned (`settings.json` start level, v2; only if the owner asks for restart persistence)

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Tester (PR A) | PASS | — | #242 |
| Security (PR A) | PASS; info I1 (`.env` after `apply_flag_settings`: checked in PR C, still refused), I2 (level not kept after reopen, as designed) | — | #242 |
| Tester (tests PR) | PASS | — | #243 |
| CI | docs and images only (PR C) | — | — |

## Sources
- Local: `claude --help` (2.1.332); `@anthropic-ai/claude-agent-sdk` 0.3.318 `sdk.d.ts` and `sdk.mjs` (a Zed install), 0.3.309 `sdk.d.ts` and `sdk.mjs` (npm, temp folder, deleted); the CLI 2.1.332 binary's strings for the per-model effort functions
- API docs: `platform.claude.com/docs/en/build-with-claude/effort`, `.../adaptive-thinking`, `.../thinking`, `.../thinking-troubleshooting` (read 2026-12-17)
- Code at `main` d0a3c0a1: `src-tauri/src/engine/claude/protocol.rs`, `engine/claude/mod.rs`, `chat/pick.rs`, `chat/commands.rs`, `chat/mod.rs`, `codex/models.rs`, `web/src/features/model-picker/*`, `web/src/app/ChatPane.tsx`

## Log
- 2026-12-17: created by Dev 2 (discovery, docs only); owner chose "same as Codex" (direction A); 0 real Claude calls
- 2026-12-17: 0-token probe of CLI 2.1.309 (Lead's go): model list has five levels per alias, no default effort reported, `apply_flag_settings` answers success for any value (Rust must validate), `--effort <bad>` is ignored with a stderr warning; PR D not planned; 0 real Claude calls
- 2026-12-17: PR B (web) built against the contract agreed with Dev 2 (`claude_models_list`, `chat_model` `inUse` always set, `chat_model_set` `bad_model`); mocked in tests until PR A lands; 0 real Claude calls
- 2026-12-17: PR A (#242) merged `019693b9`, tests PR (#243) merged `e5c35e51`; PR B (#241) merged `6b96f80a`; 0 real Claude calls before PR C
- 2026-12-17: PR C real-app run: 3 messages (Haiku Low, then Max in the same process, then the `.env` read); Max took effect with no restart (thinking tokens 65 to 313); default Haiku level is Medium, as the pill says; `.env` read and `cat` refused after the apply; open point: Sonnet 5.5's default in the table (`high`) differs from the Claude Code doc (`medium`); the level is not kept after reopening from history (as designed, like Codex)
- 2026-12-17: Sonnet 5.5's start stop fixed to `medium` (table `MODEL_EFFORTS`, one test pins all three defaults, 0 real calls). Source: the model catalog the CLI downloads (`~/.claude/cache/model-catalog/*-cc.json`, `runtime.default_effort` = `medium` for Opus 5.5, Sonnet 5.5 and Haiku 5.5, read 2026-12-17). It is served data and can change later; CLI 2.1.332 picks the level as: the user's setting, a remote flag, the catalog default, then `high`.
