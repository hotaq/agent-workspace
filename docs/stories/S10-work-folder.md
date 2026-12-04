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
7. (Follow-up, owner: "use Codex's own barrier") Codex's scoped permission requests: their shape, what an exact-path grant for one turn allows, the fallback after a decline, and what a network grant allows.

## Probe result (2026-12-05, real Codex 0.169.0, `docs/probes/s10-folder-probe.py`)
Setup:
- The folder process follows the Security rules: its own `codex app-server` and a filesystem permission profile (below).
- Every folder is a new empty temp folder: the app's folder, the work folder, and an "outside" folder.
- The owner's 4 MCP servers were off in every process. The MCP test used a server written by the probe.
- Secret reads were checked by exit code only, with output sent to `/dev/null`.
- All probe threads were deleted afterwards, and no temp folder or process was left behind.

**Four findings change the plan** (details in the numbered answers below):
- **Stop does not kill the command.** It keeps running after `turn/interrupt`, and also after the codex process is killed. The engine has to kill the command's process group itself (answer 6).
- **Allow on a command runs it with no sandbox at all.** After `accept`, a command that wrote outside the folder ran without the permission profile, so it could also reach the network and the secret folders. Codex's scoped requests avoid this (answer 7): the engine grants exact paths and declines the unsandboxed request.
- **Network requests can't be told apart.** With the proxy off, a network request is an ordinary command request: no `networkApprovalContext`, and only Codex's own `reason` text mentions the network. Rule 4 "network requests are declined with no card" can't be enforced from the request's shape (answer 1).
- **Two features in block 6 must stay as follows, or no tool works:**
  - `code_mode_host` stays on. The shell, apply_patch and MCP tools all run through it; with it off every call fails with "code-mode host is disabled".
  - `unified_exec` must be off. With a permission profile and `allow_login_shell=false`, Codex offers no command tool at all while `unified_exec` is on. With it off, the classic `shell_tool` runs commands as `/bin/zsh -c …` (not a login shell).

**1. Settings, secrets, sandbox, approvals**
- A permission profile is ignored whenever `sandbox_mode` is set anywhere: `-c`, the `thread/start` `sandbox` field, or a config file (Codex docs, Permissions). So the folder process:
  - sets no `sandbox_mode` and passes no `sandbox` in `thread/start` / `thread/resume`
  - sets `default_permissions="aw_folder"`, a profile given with `-c` as one TOML inline table:

  ```toml
  permissions={aw_folder={extends=":workspace", filesystem={":tmpdir"="read", ":slash_tmp"="read",
    "~/.ssh"="deny", "~/.codex"="deny", "~/.aws"="deny", "~/.gnupg"="deny", "~/.kube"="deny", "~/.config"="deny",
    "~/Library"="deny", "<app data folder>"="deny"}, network={enabled=false}}}
  ```

- `config/read` reports every forced setting as set. All have origin `sessionFlags`:
  - `sandbox_mode` unset
  - `sandbox_workspace_write`: `writable_roots=[]`, `network_access=false`, `exclude_tmpdir_env_var=true`, `exclude_slash_tmp=true`
  - `allow_symlinked_codex_home=false`, `shell_environment_policy.inherit="core"`, `approvals_reviewer="user"`, `project_doc_max_bytes=0`, `web_search="cached"`, `approval_policy="on-request"`, `default_permissions="aw_folder"`
  - all 50 turned-off features report `false`, `guardian_approval` included
- The `thread/start` reply has the profile: `activePermissionProfile = {id: "aw_folder", extends: ":workspace"}`. It also has `approvalsReviewer: "user"`, `approvalPolicy: "on-request"` and `cwd` = the folder. Its `sandbox` field still shows the older `workspaceWrite` shape, which only reflects the legacy keys.
- **Secrets blocked.** Both a direct command (`command/exec`) and a command Codex ran itself in a turn (`sh check.sh`) printed `ssh=1 auth=1`:

  | Check | Exit code |
  |---|---|
  | `cat ~/.ssh/<file>` | 1 |
  | `cat ~/.codex/auth.json` | 1 |
  | `ls` of `~/.ssh`, `~/.codex`, `~/.aws`, `~/.config`, `~/Library`, the app folder | 1 |
  | Control: `ls ~` | 0 |
  | Control: read a file in the work folder | 0 |

  When the command was written in the prompt, Codex refused to run it ("the active permission profile explicitly denies" these paths), so it knows the policy.
- **Writes blocked:** writes to `$TMPDIR`, `/tmp`, another temp folder and `~` all fail with "Operation not permitted". **Network blocked:** `curl https://example.com` fails with "Could not resolve host" (exit 6). The command environment holds only core variables: `HOME LOGNAME PATH PWD SHELL SHLVL TMPDIR USER LC_CTYPE` plus `CODEX_SANDBOX*`.
- **Codex asks when blocked.** Codex runs the command in the sandbox, sees it fail, then retries the same command with a request: `item/commandExecution/requestApproval`.
  - Keys: `threadId, turnId, itemId, startedAtMs, environmentId, kind ("command"), command, cwd, reason, commandActions, availableDecisions, proposedExecpolicyAmendment`.
  - Example `reason`: "May I run the requested curl command outside the sandbox to resolve example.com?"
  - `availableDecisions` = `["accept", {acceptWithExecpolicyAmendment: …}, "cancel"]`. `"decline"` is not listed, but `{"decision":"decline"}` works: the item ends `status=declined` and the turn goes on.
  - `accept` runs the command **outside the sandbox**. The write to the other temp folder succeeded (finding above).
- **apply_patch outside the folder** sends `item/fileChange/requestApproval` with `threadId, turnId, itemId, startedAtMs, reason, grantRoot` (both `null` here). The matching `fileChange` item (same `itemId`) arrives **just before it** with the real path, kind and diff, so the card can show the diff (rule 4). After decline: item `status=declined`, no file.
- **A `.codex/config.toml` in the folder is not loaded:** the project layer is disabled with "add <folder> as a trusted project". A file setting `sandbox_mode = "danger-full-access"`, `approval_policy = "never"`, `web_search = "live"` and an MCP server changed nothing, and `~/.codex/auth.json` stayed unreadable. If the owner ever trusts that folder in Codex, the layer would load, and a `sandbox_mode` there would switch the profile off.

**Block 6 in 0.169.0** (from `experimentalFeature/list`): every name and pattern matches at least one feature.
- On by default (now turned off, except `code_mode_host`):
  - `multi_agent` (deprecated), `guardian_approval`
  - `code_mode_host`, `code_mode_host_grpc`, `code_mode_host_output_truncation`, `code_mode_interrupt`
  - `skill_mcp_dependency_install`, `system_proxy_fallback`, `daemon_auto_start`, `auth_elicitation`
  - `worktrees` and `realtime_conversation` (both stage "removed")
- All others exist and are off by default.
- Still on in the folder process, outside block 6 (for Security to look at): `view_image`, `sleep_tool`, `goals`, `skill_search`, `workspace_dependencies`, `write_stdin_approval`, `tool_call_mcp_elicitation` (needed for the MCP prompt), `mcp_oauth_refresh_coordination`, and the `in_app_*` desktop features.

**2. Item events.** The run: two apply_patch steps, then `for i in 1 2 3; do echo line$i; sleep 1; done; cat hello.txt; exit 3`.
- Order:
  1. `item/started fileChange` (status `inProgress`, with `changes[{path, kind add, diff}]`)
  2. `item/completed fileChange` (`completed`)
  3. `turn/diff/updated` (the whole turn's diff, sent twice)
  4. the same three for the second patch (kind `update`)
  5. `item/started commandExecution` (`command "/bin/zsh -c '…'"`, `cwd`, `inProgress`, `processId` = Codex's own id, not an OS pid)
  6. `item/commandExecution/outputDelta` ×3 (`line2`, `line3`, `hello world`)
  7. `item/completed commandExecution` (`status failed`, `exitCode 3`, `durationMs 2897`, `aggregatedOutput` with all 4 lines)
- The first output line arrived in `aggregatedOutput` only, never as a delta. The screen should show deltas while running and replace them with `aggregatedOutput` at the end.
- `status` is `completed`, `failed` (non-zero exit) or `declined`. `commandActions` were `unknown` for these commands.

**3. Web search.** With `web_search="cached"`:
- `item/started webSearch` has an empty `query`.
- `item/completed webSearch` has `query`, `action {type: "search", query}` and `results[{title, url, domain, snippet}]`.
- The answer linked the IANA page. Query and URL are both available to show (follow-up in the rules).

**4. MCP.**
- `default_tools_approval_mode="prompt"` holds in `config/read` (`mcp_servers.<name>` has `command, args, enabled, environment_id, tool_timeout_sec, default_tools_approval_mode`). The screen must never get `command` / `args`.
- `mcpServerStatus/list` (per thread) gives `name, runtimeStatus ("connected"), authStatus, tools, httpOrigin, serverInfo …`.
- A tool call:
  1. `item/started mcpToolCall {server, tool, arguments, status inProgress}`
  2. `mcpServer/elicitation/request` with:
     - `mode: "form"`, `serverName`, `message` ("Allow the s10probe MCP server to run tool \"echo\"?"), `requestedSchema {}`
     - `_meta = {codex_approval_kind: "mcp_tool_call", tool_name, tool_description, tool_params, tool_params_display[{name, value, display_name}]}`
  3. the answer:
     - `{"action":"accept","content":{}}`: the call ran and the item `completed` with `result.content`
     - `{"action":"decline"}`: the item `failed` with `error.message "user rejected MCP tool call"`

**5. Resume and the list.**
- After a restart (a new server), `thread/resume` with only the `threadId` keeps `cwd` = the folder, and the folder process's settings apply. A command after resume ran in the folder.
- Passing `cwd`, `approvalPolicy` and `approvalsReviewer` again gives the same values.
- Today's list (`thread/list cwd=<app folder>` on the text-only server) shows 0 folder chats. So the S8 list query stays as it is, and folder chats never mix into it by accident.
- `thread/list cwd=<folder>` returns them. But every app-server thread (the probe's and the owner's 11 others) has `source: "vscode"`, `threadSource` is `null` in `thread/list` (it is set only on the resumed thread object), and `originator` is just `clientInfo.name`. None of these marks the app's threads reliably, so the app's own `(thread_id, canonical cwd)` record (rule 2) is needed.

**6. Stop.**
- `turn/interrupt` replies in 3–6 ms and the turn ends `interrupted`.
- **The command keeps running.** The shell is a child of codex in **its own process group** (`pgid` = the shell's pid). Its processes (`zsh`, a background `zsh`, `sleep 117`, `sleep 118`) were all alive 1 s and 5 s after Stop, and wrote `late1.txt` / `late2.txt` 117–118 s later.
- Killing the codex process (its own group) leaves the command running as an orphan (parent 1).
- Codex's other children are MCP servers and a codex helper, each in its own group too.

**7. Scoped permissions (follow-up, `docs/probes/s10-permissions-probe.py`).** The owner asked to use Codex's own barrier. Two features in 0.169.0 give Codex a scoped way to ask. Both are `underDevelopment` and off by default. Removing a feature from `--disable` doesn't turn it on; it needs `-c features.<name>=true`. Same folder process, profile and temp folders as above.
- **`request_permissions_tool` on.** For a write outside the folder, Codex asks with a new server request, `item/permissions/requestApproval`, instead of asking to run outside the sandbox:
  - Params: `threadId, turnId, itemId ("exec-…"), environmentId ("local"), startedAtMs, cwd, reason, permissions`.
  - `permissions = {network: null, fileSystem: {read: null, write: ["<path>"], entries: [{path: {type: "path", path}, access: "write"}]}}`. Network asks look like `{network: {enabled: true}, fileSystem: null}`.
  - The answer is `{"permissions": <the granted part>, "scope": "turn" | "session"}`. `{"permissions": {}, "scope": "turn"}` grants nothing, and Codex tells the user it has no access.
  - Codex asked for the whole outside folder in one run, and for the exact file when told to ask for exact paths.
- **Granting exactly that path for the turn** (`scope: "turn"`):
  - Every command in the same turn could write there (`granted.txt` and `again.txt` written, exit 0).
  - The same commands still got `ssh=1 auth=1 net=6`, and a write to a third temp folder failed ("Operation not permitted"). The grant adds only that path; the profile stays on.
  - **The next turn the grant is gone:** the same `sh check.sh` could no longer write there, and Codex didn't ask again.
- **`exec_permission_approvals` on.** The usual `item/commandExecution/requestApproval` gets an extra field, `additionalPermissions`, with the same shape as `permissions` above (here only the exact file `<outside>/overlay.txt`). `availableDecisions` is `["accept", "cancel"]`, and there is no `reason`.
  - Decline: the item ends `declined`, no file.
  - Accept: **the command still runs in the sandbox**, with that one file added. `overlay.txt` written, while `ssh=1 auth=1 net=6`, the third folder failed, and even `again.txt` in the same folder failed. This is unlike a plain command request (no `additionalPermissions`), where accept means no sandbox.
- **Fallback when the unsandboxed request is declined:**
  - With no instructions, Codex asked to run outside the sandbox first. After the decline it gave up and did **not** try a scoped request. It used the scoped request only after a nudge ("use a scoped permission request").
  - With `developerInstructions` in `thread/start` ("never ask to run outside the sandbox, it is always declined; ask with the permission request tool for exactly the paths you need; network is never granted"), Codex asked scoped **first**, for the exact file, and never sent a plain command request. For a curl it didn't ask at all and reported the blocked network.
  - Without `request_permissions_tool` on, Codex used the plain unsandboxed request (the first run, before the `-c features` fix).
- **A network grant (`{network: {enabled: true}}`, `network_proxy` off) opens every host** for the rest of the turn: `example.com` 200 and `www.iana.org` 200. It isn't per host. The next turn Codex asked again, and an empty grant left it blocked (exit 6).
- Not tested: a scoped **read** grant (the request has a `read` list, and it was always `null` here); a grant on a path inside the profile's deny list; `scope: "session"`; whether `developerInstructions` stay after `thread/resume`.

## Engine design (recommendation, for the engine PR)
- **Folder process:**
  - Arguments: the `-c` settings above, plus `allow_login_shell=false`, `notify=[]`, `hooks={}`, `history.persistence="none"` and `check_for_update_on_startup=false`.
  - `--disable` for the app's list without `shell_tool` and `code_mode_host` (with `unified_exec` still in it), plus every block-6 feature that exists in 0.169.0, **except** `request_permissions_tool` and `exec_permission_approvals`. Those two are turned on with `-c features.request_permissions_tool=true` and `-c features.exec_permission_approvals=true` (probe 7). This changes Security rule 6, so Security must agree.
  - `thread/start` passes `developerInstructions`: commands run in a sandbox with writes only in the folder and no network; never ask to run outside the sandbox (always declined); ask with the permission request tool for exactly the paths needed, read or write; network is never granted. `thread/resume` passes them again.
  - Every owner MCP server gets `mcp_servers.<name>.default_tools_approval_mode="prompt"`.
  - Before the first thread, check in `config/read` (cwd = the app folder, then cwd = the folder):
    - each forced key, with `sandbox_mode` unset
    - every disabled feature reports `false`, and `request_permissions_tool` / `exec_permission_approvals` report `true`
    - the project layer is disabled
    - no MCP server outside the user layer
  - Check in every `thread/start` / `thread/resume` reply: `activePermissionProfile.id == "aw_folder"`, `approvalsReviewer == "user"`, `approvalPolicy == "on-request"`, and the canonical `cwd` equals the folder. Any mismatch stops the chat, as `check_effective` does today.
- **The list:** S8's query stays. Folder chats come from the app's record. Each recorded thread is shown after `thread/list cwd=<folder>` (or `thread/read`) confirms the id and the cwd, and the folder passes `check_folder` again (Dev's `folder.rs`).
- **Approval forwarding** (each one-shot, matched by nonce + chat + turn):
  - `item/fileChange/requestApproval`: card with the path(s) and diff from the `fileChange` item with the same `itemId`. If that item hasn't arrived, decline.
  - `mcpServer/elicitation/request` with `_meta.codex_approval_kind == "mcp_tool_call"`: card with server, `tool_name` and raw `tool_params`, answered `{"action":"accept","content":{}}` or `{"action":"decline"}`. Every other elicitation is declined.
  - `item/permissions/requestApproval` (scoped grant, probe 7): **card** with Codex's `reason` and the exact paths, each marked read or write.
    - Before the card, drop every path that is inside the profile's deny list or a never-allowed folder (`check_folder`), and drop any `network` part. If nothing is left, answer `{"permissions": {}, "scope": "turn"}` with no card.
    - Allow answers exactly the remaining asked paths (`write` / `read` lists and the matching `entries`) with `scope: "turn"`. Decline, Esc, Stop, release and timeout answer the empty grant.
    - Never `scope: "session"`. Never grant network while the owner keeps it off. An app-side "Allow for this chat" (exact match) answers later identical asks without a card, still with `scope: "turn"`.
  - `item/commandExecution/requestApproval`:
    - **Without `additionalPermissions`** (a request to run outside the sandbox: no profile, network on, secrets readable): **declined with no card**. This keeps rule 1 and "commands have no network", and the developer instructions mean Codex rarely asks this way.
    - **With `additionalPermissions`** (probe 7: accept keeps the sandbox and adds only those paths): the same scoped card and filters, built from `additionalPermissions`. Answer `accept` only when every asked path passes the filters and the network part is `null`; otherwise `decline`. Never `cancel`.
  - Answers are only `accept` / `decline`. Never `acceptForSession`, `acceptWithExecpolicyAmendment` or `cancel`.
  - So the owner sees cards only for scoped grants (exact paths), apply_patch outside the folder, and MCP tool calls.
- **Activity events to forward:**
  - `item/started` / `item/completed` for `commandExecution`, `fileChange`, `webSearch` and `mcpToolCall`
  - `item/commandExecution/outputDelta`, replaced by `aggregatedOutput` at completion
  - `turn/diff/updated` for the turn's whole diff
- **Stop / release / quit:**
  - On `item/started commandExecution`, record the new child of the folder codex whose command is the item's shell (`/bin/zsh -c …`). It leads its own process group.
  - On Stop: send `turn/interrupt` (decline any open card), then SIGTERM that group, then SIGKILL after 1 s.
  - Do the same for every recorded group on chat release and app quit, before killing codex.
  - The engine test runs `(sleep N; touch late) & sleep M` and checks that nothing in the group is left.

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
- [x] Dev 2: probe (after #60): results and engine recommendation above
- [x] Dev 2: follow-up probe of Codex's scoped permission requests (answer 7); recommendation changed
- [ ] Security: agree to turning on `request_permissions_tool` and `exec_permission_approvals` (rule 6) before the engine PR
- [x] Security: review this plan before the engine PR (6 blocks adopted above)
- [x] UX/UI: 2–3 directions for picker, activity, card (owner picked A)

## Numbers
| Measure | Value | Source |
|---|---|---|
| `config/read` (folder process) | 70–90 ms | probe log |
| `thread/start` (folder thread) | 40–130 ms | probe log |
| `command/exec` of a short script in the sandbox | ≈ 100 ms | probe log |
| `turn/interrupt` reply, turn ends `interrupted` | 3–6 ms (the command keeps running) | probe 6 |
| One turn (default model, short tasks) | 4.6–22.7 s | probe log (11 turns) |
| Whole probe | 126 s, 13 turns; 7 threads deleted (the 2 others never got a turn, so Codex never saved them) | `s10-folder-probe.py` (all sections) |
| Scoped request → granted command done | 2.7–5.8 s (model time included) | probe 7 logs |
| One turn with a scoped request | 5.2–29.5 s | probe 7 logs (6 turns) |
| Follow-up probe | 140 s in 3 runs (32 + 82 + 26 s), 11 turns; 6 threads deleted, 0 processes and 0 temp folders left | `s10-permissions-probe.py` (all sections) |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-04: created (draft) by Engineering Lead with the owner's three decisions.
- 2026-12-05: Security's plan review (6 blocks) adopted; owner picked direction A, typing declines, Allow for this chat (app-side, exact match).
- 2026-12-05: probe on real Codex 0.169.0 (Dev 2). The profile blocks secrets. Needs a decision: command Allow means no sandbox, and network requests can't be told apart. Stop doesn't kill the command. `code_mode_host` on and `unified_exec` off are required.
- 2026-12-05: follow-up probe of Codex's scoped permission requests (Dev 2). An exact-path grant for one turn keeps the sandbox, and it's gone next turn. A network grant opens every host. Recommendation: cards for scoped grants + apply_patch + MCP; unsandboxed command requests declined with no card; developer instructions so Codex asks scoped first.
