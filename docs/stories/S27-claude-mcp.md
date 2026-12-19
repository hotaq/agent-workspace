# S27: MCP servers in a Claude chat

Status: draft, **owner decisions recorded 2026-12-19**, probe done (PR #270, **0 real calls**), Security fact check passed with fixes F1 to F5 (applied) · Owner: Engineering Lead (probe and draft: Dev) · PR: story (docs only) · Plan step: Claude parity, item 6 (commands → Thinking → steer/queue → `/compact` → memory → **MCP**; `decisions.md` 2026-12-15)

## Goal
The owner can add MCP servers in Thoth's settings and use their tools in Claude chats, the way Codex chats use MCP tools today: the screen shows server names and status only, every tool call is a card the owner decides, and a step card shows the call. Today a Claude folder chat runs with `--strict-mcp-config` and only Thoth's own `thoth` server.

## How to read this draft
- Facts come from `docs/probes/S27-claude-mcp.md` (pinned CLI 2.1.309, fake HOME, a test server written for the probe, a fake model API on loopback: **0 real calls**) and Security's risk view for this story (X1 to X4, §1 to §4) and its fact check of #270.
- The CLI's control protocol is not a stable public interface (S15). Only the pinned version was tested.

## Facts (from the probe)
| # | Finding | Status |
|---|---|---|
| 1 | Under the app's flags, `--safe-mode` makes the CLI **ignore** every `--mcp-config` server. SDK servers (`initialize` with `sdkMcpServers`) still work under it. | Observed |
| 2 | **Bridge works under the app's own flags:** init lists `{name, source:"sdk", status:"connected"}` per server, the CLI sends `control_request mcp_message` (`initialize`, `notifications/initialized`, `tools/list`, `tools/call`), the host answers `{"mcp_response": …}`. The server ran in a process Rust started, outside the CLI. | Observed |
| 3 | An MCP call goes through the same `can_use_tool` as `mcp__thoth__run_command`: `tool_name`, `input`, `tool_use_id`, `display_name`, `mcp_server{name,source}`, `server_policy_ask_only`, `permission_suggestions`. Event order: `assistant tool_use` → `can_use_tool` → `user tool_result`. | Observed |
| 4 | A server the **CLI** starts inherits the folder profile: it can read the account folder and has the network. `python3`/node servers cannot start there at all (reads deny-default, `PATH` is the stub folder). `sandbox-exec` inside the profile is refused by macOS (`sandbox_apply: Operation not permitted`). | Observed |
| 5 | `mcp_status` (control request) answers with no model call: per server `status`, `error`, `source`, `transport`, `tools`, `config`. For http servers `config.headers` holds the **real expanded values**; stdio `env` is left out. | Observed |
| 6 | The CLI answers a server's `roots/list`, `elicitation/create` and `sampling/createMessage` by itself (folder, `cancel`, `-32601`); it sends no control request to the host. Over the bridge its client capabilities are `{}`. `tools/list_changed` did not change the tool list. | Observed |
| 7 | Server names are kept in init; **tool names are changed** (`.` and space become `_`; `a__b` stays and is ambiguous). Nothing is refused. | Observed |
| 8 | With default setting sources the project `.mcp.json` starts without a prompt. `--setting-sources ""` plus `--strict-mcp-config` blocks user, local and project servers. | Observed |
| 9 | claude.ai connectors: disabled in safe mode and by `disableClaudeAiConnectors` (already set); strict is not named as a switch. | Binary text, **not run** (needs a login) |

## Owner decisions (2026-12-19, through Engineering Lead)
| # | Question | Decision |
|---|---|---|
| 1 | Source of servers | **C.** Thoth keeps its own list, set in Thoth's settings. Thoth never reads `~/.claude.json` or Codex config servers (A and B are out). |
| 2 | Asking | A **card for every MCP call**, with "Allow in chat" only on an exact (server, tool, raw arguments) match, timeout 300 s, never `updatedPermissions`. Security: not something the owner can turn off (F3). |
| 3 | node / uvx | **Allowed.** A bridged server may read the installed node/uvx runtime, inside a narrow profile Rust chooses; it never reads the account folder. |
| 4 | Real call | **One** real call for the full chain, from the S27 budget (3 in total), at the real app run (PR C), not before. |
| 5 | Settings look (PR 2) | **Direction A** (2026-12-19, from `Shared/team/agent-workspace/S27-mcp-shots`): one Settings page, one row per server (name, status, on/off, edit, remove), the add and edit form inline. Saved command, args, address and env values show as "set" with Replace only; the Mac's native confirmation is the only place that shows the full line (rule 7). The MCP card keeps "Allow for this chat". Status: **On** (on, no chat uses it), **Running** (a chat uses it now), **Failed**, **Off**. |

## Design: B, Rust runs the servers and bridges them (X1)
```text
owner's list (Thoth settings, source C)
        │
   Rust starts each server  ── own narrow profile (sandbox-exec), own env, outside the CLI
        │  stdio JSON-RPC
   bridge in mcp.rs  ◄── control_request mcp_message (server_name, message) ── Claude CLI
        │                 {"mcp_response": …}                                  (--safe-mode, strict, no config servers)
   can_use_tool ─► card (server, tool, raw arguments) ─► allow / deny
```
- `initialize` sends `sdkMcpServers: ["thoth", <approved names>]`; `--mcp-config` stays `{"mcpServers":{}}`, `--safe-mode`, `--setting-sources ""`, `--strict-mcp-config`, `--disable-slash-commands` and `--permission-mode default` stay.
- `mcp.rs` answers by `server_name`: `thoth` as today; others are relayed to the Rust-owned child. Rust answers server-to-client requests itself and never forwards them: `elicitation/create` → `{"action":"decline"}`, `sampling/createMessage` and `roots/list` → `-32601`; notifications (`tools/list_changed`) are dropped. No OAuth, no browser.
- The tool list is fixed at session start. Rust refuses a bridged tool whose name does not match `^[A-Za-z0-9_-]{1,64}$` or repeats another `mcp__<server>__<tool>`. `can_use_tool` for a tool not in that list → deny. The card shows the server and tool from Rust's approved list, never the server's `display_name`.
- The init gate (`folder_init_ok`) becomes: `mcp_servers` equal exactly the approved set (`thoth` when commands are on, plus the approved names, all `source:"sdk"`, all `connected`), and `tools` equal file tools + thoth's + the approved servers' tools. Anything else stops the chat.
- `ListMcpResourcesTool` and `ReadMcpResourceTool` stay out of `--tools`. A **text-only chat gets no MCP**, as with Codex.

## Security's rules (blocking; X1 to X4 and §3, §4 of its risk view, F1 to F5 of its check)
1. **X1.** No server runs as a child of the CLI, and the folder profile is not widened to let one start. Rust starts every server, in a narrow profile of its own.
2. **X2.** No secret in argv, in the CLI's env, in files the CLI can read, on the screen, in IPC or in logs. Only the bridge meets this; `${VAR}` expansion and CLI env are out. Server secrets live in the app's own Keychain item (a new name, never the CLI's) or a 0600 file in the data dir, never in the chat database or in IPC answers; the screen shows only that a value is set. `mcp_status` replies go to no screen and no log. Env vars are named one by one, no passthrough of the app's env. `settings_get` and every other IPC reply never carry the MCP list's `env`, headers, `command` or `args`. `settings_set` stays typed and cannot write the MCP list: in PR 1 the list is read only, and writes come only with PR 2's native confirmation. Secret values are not kept in `settings.json` (nor its `.bak`): only a reference by name to the Keychain item or the 0600 file.
3. **X3.** `.mcp.json`, local scope and claude.ai connectors are always refused; `--strict-mcp-config` and `disableClaudeAiConnectors` stay; the init gate catches anything else.
4. **X4.** Server names match `^[A-Za-z0-9-]{1,64}$`, no `__`, `thoth` reserved, and a name the CLI would change is refused.
5. **Cards (§3).** Every MCP call needs a card (server, tool, raw arguments); no auto-allow, not even for `readOnlyHint`; "Allow in chat" only on an exact match; 300 s timeout declines; after a Stop, deny; the allow answer carries no `updatedPermissions` and `--settings` has no allow rule.
6. **Declined or off:** elicitation, sampling, roots, OAuth, MCP prompts as slash commands, and resource tools.
7. **Adding or editing a server** needs a **native** confirmation that shows the full `command` or `url`, not a web-view-only action (a compromised web view could add `command: /bin/sh …`). A `command` is an absolute path to a file the owner owns or a system file (no group or other write), and a shell (`sh`, `bash`, `zsh`, `-c`) is refused unless the owner confirms the full line natively.
8. **Env of a started server:** `env_clear` + CORE_ENV + only the vars named for that server. The narrow profile reads only the install folder of the chosen runtime (real path, owned by the owner or root, no group/other write) and the server's own files; nothing else in the home and never the account folder. npm/uv caches go to a private folder per server under app data, not the owner's caches. The server does not read the work folder (default: no) and has network (default: yes, the card is the guard).
9. **Screen (S10 rules carried over):** server names and status only, never `env`, headers, URLs, `command` or `args`; tool output is plain text with ANSI/OSC stripped (an image or resource link shows as a line of text).
10. **Prompt injection:** tool descriptions and results are untrusted text; the cards, the judge on files and `run_command` with no network stay the guards.
11. Tests use a fake HOME and servers written for the tests only, never the owner's servers (S10 rule).

## PR split (by layer, one at a time)
0. **This story** (docs only), with the probe (#270).
1. **PR 1, Rust, no screen:** the bridge in `mcp.rs` (multiplex by `server_name`), the Rust-owned server runner (narrow profile, env rules, name and command checks, X1/X2/X4), tool-list checks, the extended init gate, `can_use_tool` cards for MCP calls with the exact "Allow in chat" match, declined elicitation/sampling/roots, step cards from `tool_use`/`tool_result`. The server list comes from a Thoth settings value (no screen yet). Tests with a fake CLI and a fake server on a fake HOME: init gate (extra server, extra tool, a failed server), card on every call, deny after Stop, deny of a tool not in the start list, name rules, secret never in argv/env of the CLI/IPC/log, the server cannot read the account folder; 'Allow in chat' allows only the same (server, tool, raw arguments); other arguments get a new card; a 300 s timeout denies; the allow answer has no `updatedPermissions`; `elicitation/create`, `sampling/createMessage` and `roots/list` get fixed answers and nothing is forwarded; the server's env is only CORE_ENV + its named vars; the secret store cannot be read by Read/Glob/Grep or `run_command`. **0 real calls.**
2. **PR 2, settings UI** (**UX/UI first: mock shots to the owner before any code**): the server list in Thoth's settings (add, edit, remove, switch on/off), the native confirmation, status by name, the card copy for an MCP call. Code only after the owner passes the shots. The native confirmation and the card copy tell the owner to keep a server's code outside any folder used for chats (Security M1 on #271: PR 1 already refuses a server whose command or `files` sit in the chat's folder or above it). Follow-up: pin a hash of the command and `files` when the owner confirms.
3. **PR C, real run** by the owner's app: **1 real call** (of the S27 budget of 3) with the probe's own server on a fake HOME, never the owner's servers; the full chain of one bridged tool call, screenshots with sample data only.

## Acceptance criteria
- [ ] A Claude folder chat with an approved server lists it in `chat_mcp_servers` (names and status only) and the model is offered its tools; a text-only chat gets no MCP.
- [ ] Every MCP call raises a card with the real server, tool and raw arguments; "Allow in chat" works only for the same triple; no timeout answer allows; no `updatedPermissions` is ever sent.
- [ ] The init gate stops the chat on an extra or missing server or tool; a tool not in the start list is denied.
- [ ] No server is a child of the CLI; the server runs in Rust's narrow profile and cannot read the account folder (test).
- [ ] No secret in the CLI's argv or env, in IPC, in logs or on the screen (tests); `mcp_status` output is never shown or logged.
- [ ] `.mcp.json`, local scope and connectors are refused; names follow X4; `thoth` is reserved.
- [ ] Elicitation, sampling and roots get the fixed answers; nothing reaches the screen.
- [ ] The CLI flags (`--safe-mode`, `--setting-sources ""`, `--strict-mcp-config`, `--mcp-config '{"mcpServers":{}}'`) and the folder profile are unchanged (argument-list tests stay green).
- [ ] Numbers in each PR: Rust test time, server start time, tokens added per request for the tool list, JS/CSS gzip change (screen PR).

## Risks
- **The control protocol is not stable** (S15); the pinned CLI is the only one tested. A pin update repeats the probe.
- **A server's tools are unaudited code the model can call.** Cards on every call, the narrow profile and no secrets in the CLI are the guards; an allowed call can still send folder content wherever the owner's server sends it.
- **Server-to-client messages have no path** over `mcp_message`; a server that needs sampling or elicitation will not work (by design).
- **The tool list is fixed per session**; a changed server needs a new chat.
- **Real model behaviour with MCP tools was not tested** (fake API only) until PR C.

## Out of scope
- Reading `~/.claude.json` or Codex servers (A and B), claude.ai connectors, OAuth servers, project `.mcp.json`.
- Per-server timeouts, output caps and a call log (follow-ups unless already on the shared step path); re-approval on any server change if PR 1 ships a simple on/off per name; moving secrets from a file to Keychain if the first version uses a file.
- MCP in text-only chats.

## Tasks
- [x] Probe (PR #270): fake HOME, test server, fake API, 0 real calls.
- [x] Security fact check of #270; F1 to F5 applied.
- [x] Owner decisions 1 to 4.
- [ ] PR 1: Rust bridge, runner, gate, cards.
- [ ] PR 2: settings UI wired (in review): Settings button (Claude builds only), page, `admin.rs` (list, edit info, save with native confirmation, on/off, remove, undo), secrets in `<data>/mcp-secrets/` (0700, files 0600, by server name), status board (On, Running, Failed, Off). Follow-ups: secrets to Keychain; pin hash of command and `files`; web address servers (not offered).
- [ ] PR C: real run, 1 real call.

## Numbers
| Measure | Value | Source |
|---|---|---|
| Real calls so far | 0 of 3 | probe |
| Probe scenarios | 10 (`init`, `status`, `tool`, `scopes`, `secrets`, `echo`, `bridge`, `names`, `client`, `narrow`) | `docs/probes/s27-claude-mcp-probe.py` |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | Fact check of the probe: answers right, design B meets X1 to X4, F1 to F5 asked | 86dd8a05 | #270 |
| Security | Re-check: F1 to F5 applied @ a8fafa91; G1 to G3 asked and applied (Engineering Lead, Security's exact text) | a8fafa91 | #270 |

## Log
- 2026-12-19: created (draft) from the probe (#270), Security's risk view and fact check, and the owner's decisions.
- 2026-12-19: owner picked direction A for the settings look (decision 5); PR 2 view code started (UX/UI).
- 2026-12-19: PR 2 wired (Dev 2): Rust `engine/claude/admin.rs` and web `features/settings/SettingsPage.tsx`. The entry's `"off": true` keeps a server saved but never started; the list can only be changed through the native confirmation (add, edit) or by name (on, off, remove, undo). Hash pin and Keychain logged as follow-ups.
- 2026-12-19: PR 2 review round 1 fixed (Dev 2): with four icons "New chat" is a pen only (named, tooltip kept); program and arguments refuse invisible, direction-changing, separator and private-use characters (Security L1); the Mac's OK within 1 s counts as Cancel and a refusal cools off 10 s (L2; the Mac dialog makes OK the default button and cannot be changed); `program_shell` and `var_not_allowed` error kinds; a case-only rename keeps its secret file; Undo never goes over 8 servers; load failure keeps title and lead with Try again.
- 2026-12-19: PR 2 review round 2 (Dev 2): a retry within the 10 s cool-off gets its own error kind `wait` ("Not saved. Wait a few seconds, then save again.", UX/UI 7); the New chat pen is centred in its row (UX/UI 8); an edit that keeps the saved command also checks the whole shown line for invisible characters (Security I46). Follow-up issue: show the real path in the dialog (I47), `mcp_edit` on an unreadable settings file (I43).
