# Retro: S35, every bot its own folder (2026-12-23)

This retro covers [#352](https://github.com/hotaq/agent-workspace/pull/352) (story), [#354](https://github.com/hotaq/agent-workspace/pull/354) (PR 1, Rust), [#358](https://github.com/hotaq/agent-workspace/pull/358) (PR 2, Default and the screens; merged 2026-12-23 as `9ffc271c`) and the follow-up PR that carries this file.

## What shipped

- **A folder for every bot**, `~/Thoth/Bots/<name>`, made at the first chat that needs it and recorded by bot id in `bots/homes.json`. Renaming does not move it; deleting a bot keeps the files.
- **Default gets one too**, at its first message. It can edit files and run commands there without asking. Opening the app makes no folder.
- **MCP servers.** A Claude chat in a bot's folder gets none. A Codex chat in Default's own folder gets the ones in the owner's Codex setup, and asks before each tool call.
- **The screens** say where a new chat will work, show the bot's folder in Bot settings, and give one fixed reason when a folder can't be used.
- **Follow-ups:** the lines about servers added in Thoth's Settings say Claude and a project folder the owner chose; the line in Default's Codex chat says its servers come from the Codex setup; a chat sent with no folder keeps the reason on screen.

## Real runs

- Tester, 2 calls at `4c00cf74`: Codex 1, Claude 1.
- The third call was not used: a Codex chat takes MCP servers only from the user's own Codex config, so no test server could be added. **A real MCP tool card in a Codex chat of Default has not been tried; the owner accepted that when approving #358.** Calls used: 2 of 3.

## Review rounds

| Round | Who | Result |
|---|---|---|
| Story | Security | Plan stands, conditions B1 to B12 added |
| Story | UX/UI | Spec and mock pictures; the owner approved them |
| PR 1 | Security | Pass, B1 to B10 met, Low follow-ups only |
| PR 1 | Tester | Pass on macOS: 1,191 tests, Thai names and two Unicode forms |
| PR 2 | Security | Pass at `4c00cf74`; no Rust change after it |
| PR 2 | UX/UI | Pass on mock pictures; real-app pictures were still needed |
| PR 2 | Tester | Pass, no blockers; two follow-ups (the reason line, "Used by Default") |

## Decisions

- **Two PRs, Rust first.** PR 1 changed no screen, so Security and Tester could check the folder rules alone.
- **MCP by where the folder is.** No new state was needed to cover a chat that could not be tied to its bot.
- **One engine holds a folder** (S17) also for a bot's own folder. Sharing is a later story.
- **The reason for a text-only chat lives in the screen only.** It stays while that chat's page is loaded, like the same line in a bot chat. Keeping it after a reload would need a Rust change.

## What went well

- The new tests failed before their changes.
- Testers on a real Mac tried names and links that CI does not.

## What slipped, and to do earlier next time

- **Two server lists, one name.** Thoth's Settings list is read by Claude only; Codex reads its own config. The story said "the owner's MCP servers" without saying which list, and screen lines followed it. Next time: every sentence about servers names the engine and the list, checked against the code that reads it.
- **The waiting state.** Before Rust had answered about Default's folder, the screen said "text only". Next time: every screen that waits for Rust has a test with the answer still pending.
- **A line that did not outlive the send.** The reason a chat had no folder was tied to the chat being new. Next time: test a state line again after the first message.
- **Real-app pictures came last.** UX/UI could only pass mocks until then. Next time: take real-app pictures before the screen review.

## Numbers

| PR | Lines | Files |
|---|---|---|
| #352 story | +121 / −0 | 1 |
| #354 Rust | +599 / −27 | 13 |
| #358 screens | +719 / −112 | 31 |

- #358 checks: vitest 1085/1085 after merging `main`; `cargo test --lib` 1205 passed, 7 ignored, and Playwright WebKit 250/250 before that merge (CI ran them again).
- App JS and CSS: 194,901 to 196,615 bytes gzip in #358.
- Follow-up PR checks: vitest 1086/1086, Playwright WebKit 260/260; JS and CSS 198,706 to 198,737 bytes gzip (the base already has `main` merged, so it is not comparable with the #358 figures).
- No new dependency.
