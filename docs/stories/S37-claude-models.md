# S37: Claude's new models, and changing model in a started chat

Status: in progress (merged; the criteria are ticked against their tests in the follow-up PR) · Owner: Dev · PR: #400 (pinned CLI), #398, #399, #401 (cards) · Plan step: after S36

## Goal
The owner picks Fable 5.2, Opus 5.6, Sonnet 5.6 or Haiku 5.5 for a Claude chat or bot, and (PR 2) can change the Claude model of a chat that has started, keeping the talk.

The owner asked on 2027-01-01: "claude has new models, and I still can't switch the model in the agent".

## Today (main 38bb45fc)
- The list is fixed (`protocol.rs`, `providers.ts`): Opus 5.5, Sonnet 5.5, Haiku 5.5.
- Defaults are taken by position (`MODELS[1]`, `MODELS[2]`, `CLAUDE_MODELS[1]`).
- A Claude chat that has a message keeps its model (S15, S23).

## Acceptance criteria
PR 1, the list:
- [x] The menus of a new chat and a new bot offer Fable 5.2, Opus 5.6, Sonnet 5.6, Haiku 5.5; the default is Sonnet 5.6, by name: a test fails if the order of the list changes the default.
  - Default by name: `the_effort_table_and_the_model_list_agree` (`engine/claude/protocol.rs`), "a new chat with Claude ready: Claude lists its models and picking one passes id and name" (`providers.test.ts`), `s33_a_claude_bot_starts_its_chat_with_its_engine_level_and_instructions` (`chat/tests.rs`).
  - The four rows: "S37: an empty chat on an earlier model keeps that row, …" (`ChatPane.test.tsx`, new chat) and "S37: on Claude the form offers the four newer models and starts on Sonnet 5.6" (`app/bots.test.tsx`, new bot).
- [x] A chat or bot on Opus 5.5 or Sonnet 5.5 still opens and answers on that model, with its name. Nothing moves it.
  - Chat: `s37_a_chat_on_an_earlier_model_opens_and_answers_on_it_after_a_restart` (`chat/claude_tests.rs`). Bot: `s33_a_claude_bot_starts_its_chat_with_its_engine_level_and_instructions` (`chat/tests.rs`).
  - Name: "S37: a chat on an earlier model has that model's row, marked and named; no other list offers one" (`providers.test.ts`).
- [x] A chat whose model is not in the list shows its own model as checked, never another one; an id the app does not know shows as itself and nothing else is checked. Both are tested.
  - "S37: a chat on a model its list lacks shows its own model, never the list's first or default one" (`modelpick.test.tsx`) and "S37: a saved chat on a model the app doesn't know shows as itself, and no row is checked" (`claude-saved.test.tsx`).
- [x] A started chat's model rows stay locked until PR 2 makes the change work.
  - Held in #398 by "… keeps its model: no Claude model can be picked" (`providers.test.ts`). #399 then made the change work (below).
- [x] Each new model has its 1M model window, 128,000 output tokens and its five Thinking levels in the pinned CLI (0-token probe).
  - 0-token probe `models` (`docs/probes/s37-claude-models-probe.py`), results under Numbers.

PR 2, change model in a started chat:
- [x] The owner picks another Claude model in the same menu; it applies from the next message, also when picked while a reply runs. The talk is kept.
  - "S37: a chat that has started picks another Claude model in the same menu: …" (`modelpick.test.tsx`), `s37_a_claude_chat_changes_model_from_its_next_message_and_keeps_it_after_a_restart` and `s37_a_model_picked_while_a_reply_runs_goes_with_the_next_message_and_stays_after_a_refusal_and_a_crash` (`chat/claude_tests.rs`).
- [x] The init gate and every model check expect the new model, also after a reopen and after a crash. A pick with no message sent yet is kept in the chat's index row, so it is there after the app is closed.
  - Reopen and a pick kept in the index: `s37_a_claude_chat_changes_model_from_its_next_message_and_keeps_it_after_a_restart`. Crash: `s37_a_model_picked_while_a_reply_runs_…_and_a_crash`. The gate refuses another model: `s37_a_new_model_that_cannot_start_leaves_the_chat_on_the_old_one_and_a_failed_turn_keeps_the_old_row` (all `chat/claude_tests.rs`).
- [x] A chat on Opus 5.5 or Sonnet 5.5 keeps that row, and can pick it again, until the first reply of the new model has ended; then the row is gone. If the restart with the new model fails, the chat stays on the old model and the row stays, and the card says so.
  - The row: "S37: an older model keeps its row, and can be picked again, until a message has gone out on the new one" (`modelpick.test.tsx`).
  - A failed restart: `s37_a_new_model_that_cannot_start_…` (`chat/claude_tests.rs`) and "a new model that does not start: the card says the chat stays on its old model (S37)" (`claude-saved.test.tsx`).
- [x] No line in the chat about a change of model.
  - "S37: an older model keeps its row, …" (`modelpick.test.tsx`): after the change the chat holds the messages and replies only.
- [x] A Thinking level the new model does not have becomes that model's default. The context ring shows the window the CLI reports for the chat.
  - Level: "a model starts at its default effort, else its first, else none; a pick keeps the effort when the model has it" (`modelpick.test.tsx`).
  - Ring: `each_claude_turn_reports_the_clis_own_use_and_window_once_the_turn_is_over` (`chat/claude_tests.rs`).

## Choices
- **The newer models and the pinned CLI (bumped).** The pin moves from CLI 2.1.309 to 2.1.358 (SDK 0.3.358, #400), under this story's other PRs. 2.1.309 counts Fable 5.2, Opus 5.6 and Sonnet 5.6 as 200k-window models with 32,000 output tokens, and Claude Code's model page asks for a newer CLI for all three. 2.1.358 takes the plain ids with a 1M window and 128,000 output tokens, so the app passes and reads plain ids only. (An earlier choice here, `<id>[1m]` on 2.1.309 with no bump, was never merged.)
- **Change of model (PR 2): restart with `--resume --model` on the next message**, not the `set_model` control request. Reopen and crash already start the process that way, so there is one path; `set_model` also answers `success` to a model that does not exist.
- **The line under Fable** is "May cost extra on some Claude plans" (the owner's choice, 2027-01-01 01:32, over "Uses your Claude limits faster"): Claude's docs say some plans bill Fable usage extra.
- **A pick not sent with yet is kept in the chat index** (`picked`, written only while it waits), so it survives a restart of the app. The index refuses a file with a field it does not know, so an older build refuses it while a pick waits.
- **A new model that does not start** (its process never passes the init gate) puts the chat back on its old model, keeps the talk and shows "Claude couldn’t start the new model / This chat is still on its old model. Send again to get a reply from it." (words beyond the approved pictures; the owner sees them before PR 2 merges). A Stop, a full pool, a sign-in or folder refusal keeps the pick.
- **A declined message** has its own card, "Claude declined this message" (CLI's switch to another model is off). No button; a sent message cannot be edited, so the card says to ask in a different way, or switch to another model. A refusal after a switch is not a failed start: the pick stays.
- **After an app update** a saved chat needs the new Claude first: a download card ("Download Claude") takes the sign-in card's place (also when the last download failed, or Claude's state isn't known yet), and no browser opens when the sign-in is still good. While the new Claude is not downloaded yet or is downloading, the chat's header says Update needed (a status check that did not answer leaves the header quiet). Still signed out after the download, or the sign-in check failed: the sign-in card, never a download error. Hide closes the card; the download itself can't be stopped and goes on.
- **Not hardcoding the list (option, not built):** ask the CLI's `initialize` answer for its models. CLI 2.1.358 answers with its own short menu (default, Opus, Fable, Sonnet, Haiku); it does not list Opus 5.5 or Sonnet 5.5, so the app would still keep those itself, and the list only moves when the pin does. The app never reads `~/.claude`.

## Known limits
- **The CLI compacts a chat earlier than before.** On 2.1.358 `get_context_usage` answers a 400,000 window and compacts near 367,000 for every model (2.1.309: 1,000,000 and 967,000), though the model window is 1M. The context ring shows what the CLI answers. Not changed here.

## Limits and extra charges (the real-app try)
- The CLI says it in the stdout event `rate_limit_event`, field `rate_limit_info`: `isUsingOverage` (the plan is used up and extra usage pays), `overageInUse`, `overageStatus`, `status`. It comes with a claude.ai sign-in only, on the first reply of a CLI process and on a change. The CLI writes it to no file and the app shows it nowhere; a debug build (`npm run tauri dev`) prints `Claude rate_limit_event: {…}` in the terminal.
- **Not proven:** that the real service marks a charge for Fable in those fields. The sure check is the extra-usage balance on the owner's Claude usage page, before and after.
- Claude Code's model page (read 2027-01-01) says Fable 5 and later, Opus 4.7 and later and Sonnet 5 and later run with the 1M window by default. It also says Fable usage can bill to usage credits on some plans, and that `-p` (which the app uses) bills it without asking.

## Out of scope
- Codex to Claude stays as it is; Claude to Codex in a started chat stays out.
- The CLI's own auto-compact window.

## Tasks
- [x] Pinned CLI 2.1.358 and what it needs (#400)
- [x] PR 1: list, named defaults, earlier models kept
- [x] PR 2: change model in a started chat (look and words: UX/UI), and the cards (#401)
- [ ] Follow-up PR: Hide on the download card, the header while the new CLI is missing, missing tests
- [ ] Real-app try (Tester, at most 3 real calls for the whole story): the API accepts these models and the owner's plan takes no charge the screen did not warn of
  - Done on 2027-01-02 with 3 calls: Haiku 5.5, Opus 5.6 and Sonnet 5.6 answered. Still open: Fable 5.2 was not tried, and no charge or limit message was recorded.

## Numbers
0-token probe `docs/probes/s37-claude-models-probe.py`, pinned CLI 2.1.358, fake loopback API.

| Measure | Value | Source |
|---|---|---|
| Model window, all six models, plain id | 1,000,000 | probe `models` |
| Output limit sent to the API, all six models | 128,000 | probe `models` |
| Window and auto-compact point in `get_context_usage`, all six models | 400,000 / 367,000 | probe `models` |
| Thinking levels accepted and sent to the API, all six models | low, medium, high, xhigh, max | probe `models` |
| CLI SIGKILLed the moment `result` is read, 20 runs after a full reply and 20 after a Stop: talk still sent on `--resume` | 20 / 20 and 20 / 20 | probe `kill` |
| `rate_limit_event` with a made-up claude.ai token / made-up API key | sent / not sent | probe `limits` |
| The same three new ids on CLI 2.1.309: window / output | 200,000 / 32,000 | probe, before the bump |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Tester | passed | f73a6e65 | [#400](https://github.com/hotaq/agent-workspace/pull/400#issuecomment-8284447316) |
| Security | passed | f73a6e65 | [#400](https://github.com/hotaq/agent-workspace/pull/400#issuecomment-8284456658) |
| UX/UI | passed | f73a6e65 | [#400](https://github.com/hotaq/agent-workspace/pull/400#issuecomment-8284365419) |
| Real app | passed | f73a6e65 | [#400](https://github.com/hotaq/agent-workspace/pull/400#issuecomment-8286271243) |
| Tester | passed | feb7ab3b | [#398](https://github.com/hotaq/agent-workspace/pull/398#issuecomment-8284447870) |
| Security | passed | feb7ab3b | [#398](https://github.com/hotaq/agent-workspace/pull/398#issuecomment-8284457498) |
| UX/UI | passed | feb7ab3b | [#398](https://github.com/hotaq/agent-workspace/pull/398#issuecomment-8284366076) |
| Real app | passed | feb7ab3b | [#398](https://github.com/hotaq/agent-workspace/pull/398#issuecomment-8286272133) |
| Tester | passed | 008b7932 | [#399](https://github.com/hotaq/agent-workspace/pull/399#issuecomment-8284448404) |
| Security | passed | 008b7932 | [#399](https://github.com/hotaq/agent-workspace/pull/399#issuecomment-8284458252) |
| UX/UI | passed | 008b7932 | [#399](https://github.com/hotaq/agent-workspace/pull/399#issuecomment-8284366795) |
| Real app | passed | 008b7932 | [#399](https://github.com/hotaq/agent-workspace/pull/399#issuecomment-8286272875) |
| Tester | passed | 4627a271 | [#401](https://github.com/hotaq/agent-workspace/pull/401#issuecomment-8285136290) |
| Security | passed | 4627a271 | [#401](https://github.com/hotaq/agent-workspace/pull/401#issuecomment-8285151915) |
| UX/UI | passed | 4627a271 | [#401](https://github.com/hotaq/agent-workspace/pull/401#issuecomment-8285090135) |
| Real app | passed | 4627a271 | [#401](https://github.com/hotaq/agent-workspace/pull/401#issuecomment-8286273854) |

## Log
- 2027-01-01: created (draft); PR 1 started
- 2027-01-01 00:59: the owner approved UX/UI's model menu pictures ("ผ่านภาพโมเดล", `Shared/uj-claude-models/`), shown with Engineering Lead's decisions: new chats and bots start on Sonnet 5.6; an older model can be picked again until the next message is sent. Words and layout are fixed.
- 2027-01-01: PR 2 built: the next message restarts the CLI with `--resume --model`; menu words and layout as approved
- 2027-01-01 01:32: the owner changed the line under Fable to "May cost extra on some Claude plans"; this differs from the approved pictures in these words only.
- 2027-01-01: the pin bump to CLI 2.1.358 (#400) replaces the `[1m]` names; probe rerun on it.
- 2027-01-01 23:43: the owner approved the card pictures (download, declined message, new model that did not start).
- 2027-01-02: the real-app try passed on a build of #397, #400, #398, #399 and #401 together. All five merged (`c0107fd3`); main has the same files as that build. Retro: `docs/retro/2027-01-02-s37-claude-models.md`.
