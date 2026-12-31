# S37: Claude's new models, and changing model in a started chat

Status: in progress · Owner: Dev · PR: #398, #399 · Plan step: after S36

## Goal
The owner picks Fable 5.2, Opus 5.6, Sonnet 5.6 or Haiku 5.5 for a Claude chat or bot, and (PR 2) can change the Claude model of a chat that has started, keeping the talk.

The owner asked on 2027-01-01: "claude has new models, and I still can't switch the model in the agent".

## Today (main 38bb45fc)
- The list is fixed (`protocol.rs`, `providers.ts`): Opus 5.5, Sonnet 5.5, Haiku 5.5.
- Defaults are taken by position (`MODELS[1]`, `MODELS[2]`, `CLAUDE_MODELS[1]`).
- A Claude chat that has a message keeps its model (S15, S23).

## Acceptance criteria
PR 1, the list:
- [ ] The menus of a new chat and a new bot offer Fable 5.2, Opus 5.6, Sonnet 5.6, Haiku 5.5; the default is Sonnet 5.6, by name: a test fails if the order of the list changes the default.
- [ ] A chat or bot on Opus 5.5 or Sonnet 5.5 still opens and answers on that model, with its name. Nothing moves it.
- [ ] A chat whose model is not in the list shows its own model as checked, never another one; an id the app does not know shows as itself and nothing else is checked. Both are tested.
- [ ] A started chat's model rows stay locked until PR 2 makes the change work.
- [ ] Each new model has its 1M context window and its five Thinking levels in the pinned CLI (0-token probe).

PR 2, change model in a started chat:
- [ ] The owner picks another Claude model in the same menu; it applies from the next message, also when picked while a reply runs. The talk is kept.
- [ ] The init gate and every model check expect the new model, also after a reopen and after a crash. A pick with no message sent yet is kept in the chat's index row, so it is there after the app is closed.
- [ ] A chat on Opus 5.5 or Sonnet 5.5 keeps that row, and can pick it again, until a message has been sent with the new model; then the row is gone. If the restart with the new model fails, the chat stays on the old model and the row stays, and the card says so.
- [ ] No line in the chat about a change of model.
- [ ] A Thinking level the new model does not have becomes that model's default. The context ring uses the new model's window.

## Choices
- **The newer models and the pinned CLI (no bump).** CLI 2.1.309 passes the four ids and their levels unchanged, but counts Fable 5.2, Opus 5.6 and Sonnet 5.6 as 200k-window models. Rust gives it `<id>[1m]` where it builds the command line (`cli_model`), for these three only; it then counts 1M, sends the plain id to the API with the beta `context-1m-2025-08-07`, and names `<id>[1m]` back. Everything the app keeps, compares or shows is the plain id: what the CLI gives back is read through `plain_model`, which takes off `[1m]` from these three and no other suffix from any. A bump of the pinned CLI would need Security and a rerun of every probe and gate.
- **One switch back** (`LONG_WINDOW` in `protocol.rs`): `false` sends the plain ids (200k window), for a real account that refuses the long window or charges extra for it. Seen with a fake API only.
- **Change of model (PR 2): restart with `--resume --model` on the next message**, not the `set_model` control request. Reopen and crash already start the process that way, so there is one path; `set_model` also answers `success` to a model that does not exist.
- **The line under Fable** is "May cost extra on some Claude plans" (the owner's choice, 2027-01-01 01:32, over "Uses your Claude limits faster"): Claude's docs say some plans bill Fable usage extra.
- **A pick not sent with yet is kept in the chat index** (`picked`, written only while it waits), so it survives a restart of the app. The index refuses a file with a field it does not know, so an older build refuses it while a pick waits.
- **A new model that does not start** (its process never passes the init gate) puts the chat back on its old model, keeps the talk and shows "Claude couldn’t start the new model / This chat stays on its old model. Send again to use it." (words beyond the approved pictures; the owner sees them before PR 2 merges). A Stop, a full pool, a sign-in or folder refusal keeps the pick.
- **Not hardcoding the list (option, not built):** ask the CLI's `initialize` answer for its models. The pinned CLI knows none of the three newest, so it would not have helped here; it becomes useful only if the pinned CLI is updated often. The app never reads `~/.claude`.

## Known limits
- **Output of the three newest models: 32,000 tokens at most** on the pinned CLI 2.1.309 (the models take 128,000). The same CLI gives Opus 5.5, Sonnet 5.5 and Haiku 5.5 128,000, so a long answer that fits on 5.5 can be cut on 5.6. A reason to bump the pinned CLI later. (The probe also saw `CLAUDE_CODE_MAX_OUTPUT_TOKENS=128000` raise it without a bump; not built.)

## Limits and extra charges (the real-app try)
- The CLI says it in the stdout event `rate_limit_event`, field `rate_limit_info`: `isUsingOverage` (the plan is used up and extra usage pays), `overageInUse`, `overageStatus`, `status`. It comes with a claude.ai sign-in only, on the first reply of a CLI process and on a change. The CLI writes it to no file and the app shows it nowhere; a debug build (`npm run tauri dev`) prints `Claude rate_limit_event: {…}` in the terminal.
- **Not proven:** that the real service marks a charge for the long window, or for Fable, in those fields. The sure check is the extra-usage balance on the owner's Claude usage page, before and after.
- Claude Code's model page (read 2027-01-01) says Fable 5 and later, Opus 4.7 and later and Sonnet 5 and later run with the 1M window by default, and names no extra-usage need for it on 5.6. It also says Fable usage can bill to usage credits on some plans, and that `-p` (which the app uses) bills it without asking.

## Out of scope
- Codex to Claude stays as it is; Claude to Codex in a started chat stays out.
- A bump of the pinned CLI.

## Tasks
- [ ] PR 1: list, named defaults, `[1m]` at the CLI boundary, earlier models kept
- [ ] PR 2: change model in a started chat (look and words: UX/UI)
- [ ] Real-app try (Tester, at most 3 real calls for the whole story): the API accepts the 1M beta for these models and the subscription takes no extra charge for it

## Numbers
0-token probe `docs/probes/s37-claude-models-probe.py`, pinned CLI 2.1.309, fake loopback API.

| Measure | Value | Source |
|---|---|---|
| Window and auto-compact point, Fable 5.2 / Opus 5.6 / Sonnet 5.6, plain id | 200,000 / 167,000 | probe `models` |
| The same with `[1m]` | 1,000,000 / 967,000 | probe `long` |
| Window, Haiku 5.5 / Opus 5.5 / Sonnet 5.5, plain id | 1,000,000 | probe `models` |
| Thinking levels accepted and sent to the API, all six models | low, medium, high, xhigh, max | probe `models` |
| Output limit sent to the API, Fable 5.2 / Opus 5.6 / Sonnet 5.6 | 32,000 | probe `models` |
| The same, Haiku 5.5 / Opus 5.5 / Sonnet 5.5 | 128,000 | probe `models` |
| `rate_limit_event` with a made-up claude.ai token / made-up API key | sent / not sent | probe `limits` |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2027-01-01: created (draft); PR 1 started
- 2027-01-01 00:59: the owner approved UX/UI's model menu pictures ("ผ่านภาพโมเดล", `Shared/uj-claude-models/`), shown with Engineering Lead's decisions: new chats and bots start on Sonnet 5.6; an older model can be picked again until the next message is sent. Words and layout are fixed.
- 2027-01-01: PR 2 built: the next message restarts the CLI with `--resume --model`; menu words and layout as approved
- 2027-01-01 01:32: the owner changed the line under Fable to "May cost extra on some Claude plans"; this differs from the approved pictures in these words only.
