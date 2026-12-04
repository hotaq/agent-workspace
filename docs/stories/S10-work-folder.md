# S10: Codex works in a folder you pick

Status: draft · Owner: Engineering Lead · PR: — · Plan step: 2 (work folder + approvals)

## Goal
The owner picks a folder for a chat, and Codex can read and edit files and run commands inside it on its own, search the web, and use the owner's MCP servers. Anything outside the folder needs the owner's Allow. Chats without a folder stay text-only, as today.

## Owner decisions (2026-12-04)
- Inside the chosen folder Codex acts without asking (edit files, run commands). It asks (an Allow / Decline card) only to go outside it.
- Commands have no network.
- Web search is on. The owner's MCP servers from their Codex config are on (Security reviews the mechanism; the app shows which servers are on).

## Engineering Lead defaults (change on request)
- The folder belongs to one chat. A new chat offers the last folder used; "No folder" keeps today's text-only mode.
- Folders that are never allowed: see "Security rules" (rule 3).
- Still off in every chat: hooks, plugins, apps, browser and computer use, image generation, Codex memories, the login-shell snapshot.
- Every command, its output, and every file change shows in the chat as it happens. Nothing runs that the owner can't see afterwards.

## Owner picks on the screens (2026-12-05, UX/UI mock `Shared/Transfers/s10-work-folder/`)
- Direction **A · quiet lines**: a folder chip above the text box with a menu; one gray line per step (open it for output, diff, sources or arguments); the Allow / Decline card in the chat.
- While a card waits, the owner **can type**: sending a message declines the request and gives Codex the message as the reason.
- Buttons: **Decline** (default, focused; Esc), **Allow once**, **Allow for this chat**. Engineering Lead ruling (Security block 4): "Allow for this chat" is kept by the app, not by Codex. The app answers Codex with a one-shot `accept` each time, and only for a request that matches exactly: the same command text and cwd, or the same file path. It lasts until the chat is released or the app quits. Codex's `acceptForSession` and policy amendments are never sent.

## Security rules (Security review of the plan, 2026-12-05: 6 blocks, all adopted)
1. **Secrets stay unreadable.** On macOS `workspace-write` lets commands read the whole disk.
   - Use Codex 0.169.0's filesystem permission profile to deny reads of `~/.ssh`, `~/.codex`, `~/.aws`, `~/.gnupg`, `~/.kube`, `~/.config`, `~/Library` and the app's data folder. The probe proves `cat ~/.ssh/…` and `cat ~/.codex/auth.json` are blocked.
   - Force these settings and check them in `config/read`: `sandbox_workspace_write.network_access=false`, `writable_roots=[]`, `exclude_slash_tmp=true`, `exclude_tmpdir_env_var=true`, `allow_symlinked_codex_home=false`, `shell_environment_policy.inherit="core"`.
   - Web search runs as `web_search="cached"` (not `live`), so Codex can't open a URL an attacker chose.
2. **Separate processes.**
   - Text-only chats keep their own fully locked app-server, as in S8/S9. Folder chats get another one.
   - The app records the folder chats it created, as `(thread_id, canonical cwd)` in its private folder (0700 folder, 0600 file). That record, not `thread/list`, decides which folder chats are the app's, so CLI threads in the same folder never show.
   - The folder is checked again on every open and resume.
3. **Folder checks in Rust** on new chat and on open, never trusting the screen. The folder must be:
   - a real directory and not a symlink
   - canonicalized (firmlinks too)
   - owned by the user

   Refused:
   - exact match or any folder above: `/`, `~`
   - exact match, above or **inside**:
     - every hidden folder in home (`~/.*`)
     - `~/Library`, `~/Applications`
     - the app's data and chats folders
     - `/tmp`, `$TMPDIR`
     - `/System`, `/Library`, `/Applications`, `/private`, `/etc`, `/var`, `/usr`, `/bin`, `/sbin`, `/opt`, `/dev`, `/cores`, `/Volumes`

   If the OS denies access while resolving a hidden home symlink, compare the folder against the link's stored target path with `..` resolved lexically. This fallback cannot resolve another symlink within that path. The deny-read profile in rule 1 still covers the sensitive paths it lists. If the stored target cannot be read, refuse the folder.
4. **Approvals.**
   - Force `approvals_reviewer="user"` (in `-c`, `thread/start` and `thread/resume`), turn `guardian_approval` off, and check both.
   - Answer only one-shot `accept` / `decline`.
   - Always decline: `item/permissions/requestApproval`, the v1 `execCommandApproval` / `applyPatchApproval`, `item/tool/call`, `account/chatgptAuthTokens/refresh`, `attestation/generate`, and anything unknown.
   - Network requests are declined with no card. Text-only chats decline everything in Rust.
   - Decline on Esc, chat release, app quit, Stop (with `turn/interrupt`, so nothing hangs) and card timeout. A turn's own timeout does not kill the process while a card is open.
   - Requests are matched one-shot by nonce + (chat, turn).
   - The card shows the raw command + cwd + kind, or the path + the real diff from the matching item. With no diff, the request is declined: no blind Allow.
5. **MCP.**
   - Servers come only from the user's config, read in the app's empty folder. Any server added by a project `.codex/config.toml` is refused.
   - Every server is forced to `default_tools_approval_mode="prompt"` (probe it). A card shows server, tool and raw arguments. Nothing is remembered by Codex.
   - Only elicitations with `_meta.codex_approval_kind == "mcp_tool_call"` get a card. URL and form elicitations are declined.
   - The screen gets server names and status only, never `env`, headers or URLs.
6. **More features off and checked:**
   - multi-agent and agent-message-board: `multi_agent*`, `enable_fanout`, `agent_message_board*`
   - approval and permission tools: `guardian_approval`, `request_permissions_tool`, `exec_permission_approvals`, `request_rule`
   - code execution: `js_repl*`, `code_mode*`, `shell_zsh_fork`, `unified_exec_zsh_fork`, `shell_snapshot_v2`
   - installs and imports: `skill_mcp_dependency_install`, `worktrees`, `enable_mcp_apps`, `external_agent_memory_import`
   - network and background services: `network_proxy`, `respect_system_proxy`, `system_proxy_fallback`, `daemon_auto_start`, `remote_control`, `realtime_conversation`, `auth_elicitation`

   Also force `project_doc_max_bytes=0`: no AGENTS.md from the folder in S10. `shell_tool` and `unified_exec` are on only in the folder process.

Follow-ups:
- Native folder dialog only, with no wide fs scope for the webview. Output, diffs and arguments are plain text, with ANSI/OSC escapes stripped.
- Stop kills the whole process group (probe 6). Web search shows both query and URL.
- Accepted risk (owner's choice): workspace poisoning. Codex may edit `Makefile`, `postinstall` or `.vscode/tasks.json`, and they run later outside the sandbox when the owner runs them. Every diff shows in the chat.

## Probe first (Dev 2, real Codex 0.169.0, `docs/probes/s10-*.py`)
1. `thread/start` with `cwd` = the folder, `sandbox` = `workspace-write`, network off, `approvalPolicy` = `on-request`. Check:
   - What does `config/read` report?
   - Does macOS block a write outside the folder and network from a command? Does Codex then ask (approval request shape)?
2. Item events for commands (output streaming, exit code) and file changes (diff), and the order they arrive in.
3. Web search: the setting name, and the item it streams.
4. MCP: how a tool call appears, whether it asks for approval or elicitation, and what `config/read` shows per server.
5. Resume a folder chat after restart: is `cwd` kept? How does the saved-chats list tell folder chats from other Codex threads? Today it keeps only `cwd` = the app folder.
6. Stop during a running command: is the process killed?

## Acceptance criteria
- [ ] New chat: pick a folder or "No folder"; the never-allowed folders are refused with a reason
- [ ] In a folder chat Codex edits a file and runs a command without asking; both show in the chat (command, output, exit code, diff)
- [ ] A write outside the folder asks with an Allow / Decline card (Decline is the default for Esc, Stop, release and timeout); network use from a command is blocked with no card
- [ ] `cat ~/.ssh/<file>` and `cat ~/.codex/auth.json` from a command in a folder chat are blocked
- [ ] Web search works and shows what it searched
- [ ] The owner's MCP servers are listed for the chat; their tool calls show in the chat
- [ ] Stop ends a running command
- [ ] Text-only chats behave exactly as in S8/S9 (existing tests unchanged)
- [ ] A saved folder chat reopens in the same folder after restart
- [ ] Security review passes on the engine PR

## PRs (FLOW 6E, by layer)
1. Probe + results in this story (Dev 2). Docs: CI + Engineering Lead.
2. Engine (Rust): folder per chat, settings, approval requests forwarded instead of declined, activity events. CI + Tester + Security.
3. Screens: folder picker, activity items, approval card. UX/UI shows the owner 2–3 directions before code (skill `ui-direction-review-with-owner`); Dev 2 does the logic, UX/UI the look. CI + Tester + UX/UI.

## Out of scope
- Network for commands (later, behind its own card)
- Changing a chat's folder after it starts
- Several folders in one chat
- Memory and standing instructions (plan step 3)

## Tasks
- [ ] Dev 2: probe (after #60)
- [x] Security: review this plan before the engine PR (6 blocks adopted above)
- [x] UX/UI: 2–3 directions for picker, activity, card (owner picked A)

## Numbers
| Measure | Value | Source |
|---|---|---|

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-04: created (draft) by Engineering Lead with the owner's three decisions.
- 2026-12-05: Security's plan review (6 blocks) adopted; owner picked direction A, typing declines, Allow for this chat (app-side, exact match).
