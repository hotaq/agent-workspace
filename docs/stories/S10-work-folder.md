# S10: Codex works in a folder you pick

Status: done · Owner: Engineering Lead · PR: #65, #66, #68 (plan, security, probes), #67 (folder checks), #72, #75 (engine), #76 (screens), #80 (history and MCP list) · Plan step: 2 (work folder + approvals)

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
   - Always decline: the v1 `execCommandApproval` / `applyPatchApproval`, `item/tool/call`, `account/chatgptAuthTokens/refresh`, `attestation/generate`, and anything unknown.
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
   - approval and permission tools: `guardian_approval`, `exec_permission_approvals`, `request_rule` (`request_permissions_tool` is now on in the folder process only: rule 7)
   - code execution: `js_repl*`, `code_mode*`, `shell_zsh_fork`, `unified_exec_zsh_fork`, `shell_snapshot_v2`
   - installs and imports: `skill_mcp_dependency_install`, `worktrees`, `enable_mcp_apps`, `external_agent_memory_import`
   - network and background services: `network_proxy`, `respect_system_proxy`, `system_proxy_fallback`, `daemon_auto_start`, `remote_control`, `realtime_conversation`, `auth_elicitation`

   Also force `project_doc_max_bytes=0`: no AGENTS.md from the folder in S10. `shell_tool` and `unified_exec` are on only in the folder process.

## Security conditions on scoped grants (Security, PR #68 at `eae2857`: approve with conditions)
These replace rule 4's "always decline `item/permissions/requestApproval`" and take `request_permissions_tool` out of rule 6.
7. **Codex's own barrier.**
   - Folder process only: `request_permissions_tool` on; `exec_permission_approvals` stays off (probe 8: granular rejects its requests anyway). `code_mode_host` on; `code_mode` and `code_mode_only` off.
   - `approval_policy = {granular = {sandbox_approval = false, rules = false, skill_approval = false, request_permissions = true, mcp_elicitations = true}}` as defence in depth. Codex then rejects every request to run outside the sandbox itself, and the Rust auto-decline stays as a second layer.
   - The text-only process keeps `code_mode_host`, `shell_tool` and both permission features off.
8. **Path filter for scoped grants, `additionalPermissions` and apply_patch.** A grant beneath a denied path can open it (Codex's overlay keeps narrower grants under a deny), so no path reaches Codex unfiltered. Each path must:
   - be a `type: "path"` entry with an absolute path and access `read` or `write`; no glob or special entry, no `globScanMaxDepth`, no network
   - have no symlink anywhere on the path; its deepest existing ancestor must pass `check_folder` (rule 3)
   - not overlap the deny list, a never-allowed folder, `.env` files, or `.git`, `.codex` or `.agents` folders

   The answer is built only from Rust-canonicalized paths. apply_patch's `changes[].path` gets the same filter, and `grantRoot` is never granted. A command request with `additionalPermissions` would need `kind == command`, at least one path left after the filter, and no network. With rule 7 such a request doesn't arrive, so it's declined.
9. **Fail closed, and a wider deny list.**
   - If `sandbox_mode` is set anywhere, folder chats refuse to start and show the reason. Checks: `config/read` twice (cwd = the app folder, then the folder), then every `thread/start` / `thread/resume` reply: `sandbox_mode` empty, `activePermissionProfile.id == "aw_folder"`, the project layer off.
   - The deny list (rule 1) adds `~/.docker`, `~/.npmrc`, `~/.netrc`, `~/.pypirc`, `~/.git-credentials`, `~/.claude`, `~/.gemini`, `~/.agents`, `~/.password-store`, `~/.1password` and `~/.local`, plus the globs `**/*.env` and `**/*.env.*` (probe 8: they block read and write inside the folder).
   - Also off in the folder process: `goals`, `skill_search`, `workspace_dependencies`, `sleep_tool`.
10. **"Allow for this chat"** (changes the owner pick above): every auto-answer runs the path filter again and matches exactly on `(canonical_path, access)`. MCP: one-shot, or an exact `(server, tool, raw_arguments)` match. A card times out after **300 s**, which declines.

Follow-ups:
- A minimal environment for the folder app-server: core variables plus the env vars of the MCP servers the owner declared.
- Stop targets only processes with `ppid == codex pid` and `pgid == child pid`. Test with 2 folder chats where only one is stopped.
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
- Read grants, deny-list asks, `scope: "session"` and resume: answer 8.

**8. Granular policy and Security's open items** (`docs/probes/s10-permissions-probe.py` `granular|deny_glob|session|proxy`, and `docs/probes/s10-security-probe.py`). The last runs used the folder process exactly as rules 7–9 set it: granular, only `request_permissions_tool`, the four extra features off, the wider deny list and globs, and the developer instructions. The deny-list tests used a dummy temp folder added to the deny list (the "vault"); the real `~/.ssh` and `~/.codex/auth.json` were only checked by exit code and never granted.
- **Granular config.** `-c 'approval_policy={granular={sandbox_approval=false, rules=false, mcp_elicitations=true, request_permissions=true, skill_approval=false}}'`, and `thread/start` `approvalPolicy: {"granular": {…}}`. `config/read` and the `thread/start` reply echo it back. In the schema `sandbox_approval`, `rules` and `mcp_elicitations` are required; `request_permissions` and `skill_approval` default to `false`.
- **Codex rejects escalations itself.** No `item/commandExecution/requestApproval` reached the app in any granular run:
  - an explicit "run with escalated permissions" ended with no command item, and Codex said "the automatic approval policy rejected the requested `require_escalated` execution"
  - with `exec_permission_approvals` also on, the per-command `additionalPermissions` ask was rejected the same way ("command-level sandbox approval is disabled by the active approval policy"). So that feature adds nothing under granular: keep it off.
- **`item/permissions/requestApproval` still arrives, and the switch is smooth with the developer instructions:**
  - 3 of 3 fresh threads asked scoped first, each for the exact file. After the grant the write worked.
  - **apply_patch outside the folder becomes a grant:** Codex asked a scoped write for the exact file, then apply_patch wrote it (`fileChange` `completed`). No `item/fileChange/requestApproval` came.
  - Without the instructions it varied. One run asked scoped for both the shell write and apply_patch. Another gave up after Codex's own rejection ("operation not permitted"; apply_patch "rejected … by the automatic approval settings") and never asked. The developer instructions are needed.
  - MCP elicitations still arrive (`mcp_elicitations: true`), and accept runs the tool. A curl got no ask at all (exit 6).
- **Grant lifetime** (no public docs; this probe is the source):
  - `scope: "turn"`: until the end of that turn (answer 7).
  - `scope: "session"`: the exact file stayed writable in the next turn of the same process (exit 0), but **not after a restart and `thread/resume`** (exit 1). The sandbox still blocked secrets, network and other paths. The app never sends `session` (rule 10 keeps the per-chat memory in Rust).
- **Read grants and deny-list paths:**
  - Codex never asked for a deny-list path. Asked to read the vault file, it ran `cat` (blocked) and stopped. Told to use the permission tool anyway, it refused: "its parent directory is explicitly blocked by the active filesystem policy". For the real `~/.ssh/<file>` and `~/.codex/auth.json` it ran the check (`ssh=1 auth=1`) and asked for nothing.
  - **The only read ask came through a symlink:** for `view_image` on `<work>/picture.png` (a symlink to the vault picture) Codex asked a read grant for the symlink path. The empty answer kept it blocked. The run where the app would have granted it got no ask (the model varies), so **whether a grant beats a deny wasn't reproduced**. Security's code reading says it would, so rule 8's filter (no symlinks, no deny overlap) is required.
- **Deny globs work on macOS**, both under `":workspace_roots"={"."="write", "**/*.env"="deny", "**/*.env.*"="deny"}` and as an absolute glob, with `glob_scan_max_depth=3`:

  | Check (in the work folder) | Exit code |
  |---|---|
  | read `.env`, `sub/.env.local`, `a.env.production`, `sub/deep/.env` | 1 |
  | create `new.env`, `sub/.env.test` (files that didn't exist yet) | 1 |
  | read `ok.txt`, `envy.txt`; append to `ok.txt` | 0 |
  | Control without the glob: read `.env` | 0 |

  The same held for Codex's own `sh check.sh` in a turn.
- **`view_image` respects the profile.** On the vault picture the model refused (it knows the deny list). Through the symlink the tool itself was denied ("The image tool was denied access to the file"). With `view_image` off (`--disable view_image`) the tool is gone. Keep it on: it is blocked where reads are blocked.
- **`developerInstructions` survive a restart.** A canary word set in `thread/start` was answered after a restart and `thread/resume` without instructions. `thread/resume` with new `developerInstructions` did **not** replace them: the old word came back. So they are set once at `thread/start`; changing them later needs a new thread.
- **Domain proxy (for later; the owner keeps network off).** With `features.network_proxy=true` and profile `network={enabled=true, domains={"example.com"="allow"}}`, `example.com` gave 200 and `www.iana.org` was refused (exit 56, "domain is not on the allowlist"). With `{"*"="allow", "www.iana.org"="deny"}`, deny won the same way. Codex then asked to run outside the sandbox, with no `networkApprovalContext`.

## Engine design (recommendation, for the engine PR)
- **Folder process:**
  - Arguments: the `-c` settings above, plus `allow_login_shell=false`, `notify=[]`, `hooks={}`, `history.persistence="none"` and `check_for_update_on_startup=false`.
  - `--disable` for the app's list without `shell_tool` and `code_mode_host` (with `unified_exec` still in it), plus every block-6 feature that exists in 0.169.0 except `request_permissions_tool`, plus `goals`, `skill_search`, `workspace_dependencies` and `sleep_tool` (rule 9). `request_permissions_tool` is turned on with `-c features.request_permissions_tool=true` (rule 7).
  - `-c` the granular `approval_policy` (rule 7, probe 8), and the profile with the wider deny list and the `.env` globs under `":workspace_roots"` (rule 9).
  - `thread/start` passes the same granular `approvalPolicy` and `developerInstructions`: commands run in a sandbox with writes only in the folder and no network; never ask to run outside the sandbox (always declined); ask with the permission request tool for exactly the paths needed, read or write; network is never granted. They survive `thread/resume` and can't be replaced there (probe 8), so `thread/resume` doesn't pass them.
  - Every owner MCP server gets `mcp_servers.<name>.default_tools_approval_mode="prompt"`.
  - Before the first thread, check in `config/read` (cwd = the app folder, then cwd = the folder):
    - each forced key, with `sandbox_mode` unset
    - every disabled feature reports `false`, and `request_permissions_tool` reports `true`
    - `approval_policy` is the granular table above, field for field
    - the project layer is disabled
    - no MCP server outside the user layer
  - Check in every `thread/start` / `thread/resume` reply: `activePermissionProfile.id == "aw_folder"`, `approvalsReviewer == "user"`, `approvalPolicy` == the granular table, and the canonical `cwd` equals the folder. Any mismatch stops the chat, as `check_effective` does today. A set `sandbox_mode` refuses folder chats with the reason (rule 9).
- **The list:** S8's query stays. Folder chats come from the app's record. Each recorded thread is shown after `thread/list cwd=<folder>` (or `thread/read`) confirms the id and the cwd, and the folder passes `check_folder` again (Dev's `folder.rs`).
- **Approval forwarding** (each one-shot, matched by nonce + chat + turn):
  - `item/fileChange/requestApproval`: under granular it didn't arrive (apply_patch outside became a scoped grant, probe 8). If it does: card with the path(s) and diff from the `fileChange` item with the same `itemId`, every `changes[].path` through rule 8's filter, never `grantRoot`. If that item hasn't arrived or a path fails, decline.
  - `mcpServer/elicitation/request` with `_meta.codex_approval_kind == "mcp_tool_call"`: card with server, `tool_name` and raw `tool_params`, answered `{"action":"accept","content":{}}` or `{"action":"decline"}`. Every other elicitation is declined.
  - `item/permissions/requestApproval` (scoped grant, probes 7–8): **card** with Codex's `reason` and the exact paths, each marked read or write.
    - Before the card, every path goes through rule 8's filter, and any `network` part is dropped. If nothing is left, answer `{"permissions": {}, "scope": "turn"}` with no card.
    - Allow answers exactly the remaining paths, as Rust-canonicalized `read` / `write` lists and matching `entries`, with `scope: "turn"`. Decline, Esc, Stop, release and the 300 s timeout answer the empty grant.
    - Never `scope: "session"`. Never grant network while the owner keeps it off. "Allow for this chat" answers a later ask without a card only on an exact `(canonical_path, access)` match, after the filter runs again, still with `scope: "turn"` (rule 10).
  - `item/commandExecution/requestApproval`: **declined with no card**, every time. Under granular Codex rejects escalations itself (probe 8), so this is the second layer. With `exec_permission_approvals` off there is no `additionalPermissions` form.
  - Answers are only `accept` / `decline`, plus the empty grant. Never `acceptForSession`, `acceptWithExecpolicyAmendment` or `cancel`.
  - So the owner sees cards only for scoped grants (exact paths, which covers apply_patch outside the folder) and MCP tool calls.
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
- [x] New chat: pick a folder or "No folder". Never-allowed folders are refused with a reason. [Folder checks (#67)](https://github.com/hotaq/agent-workspace/pull/67) · [Picker (#76)](https://github.com/hotaq/agent-workspace/pull/76)
- [x] In a folder chat Codex edits a file and runs a command without asking. Both show in the chat (command, output, exit code, diff). [Activity (#72)](https://github.com/hotaq/agent-workspace/pull/72) · [Steps (#76)](https://github.com/hotaq/agent-workspace/pull/76)
- [x] An eligible write outside the folder uses a scoped Allow / Decline card. Esc, Stop, release and timeout decline it. Paths refused by the folder rules show a live Blocked line, and command network use is blocked without a card. [Approvals (#75)](https://github.com/hotaq/agent-workspace/pull/75) · [Card (#76)](https://github.com/hotaq/agent-workspace/pull/76) · [Blocked line (#80)](https://github.com/hotaq/agent-workspace/pull/80)
- [x] `cat ~/.ssh/<file>` and `cat ~/.codex/auth.json` from a command in a folder chat are blocked. [Real Codex probe (#68)](https://github.com/hotaq/agent-workspace/pull/68)
- [x] Cached web search works and shows what it searched. [Probe (#68)](https://github.com/hotaq/agent-workspace/pull/68) · [Steps (#76)](https://github.com/hotaq/agent-workspace/pull/76)
- [x] The owner's enabled MCP servers are listed for the chat and their tool calls show in the chat. [Steps (#76)](https://github.com/hotaq/agent-workspace/pull/76) · [MCP list (#80)](https://github.com/hotaq/agent-workspace/pull/80)
- [x] Stop ends a running command. See the known process-group limits in the engine log. [Stop (#75)](https://github.com/hotaq/agent-workspace/pull/75)
- [x] Text-only chats keep S8/S9 behavior, covered by the existing regression suites. [Final CI](https://github.com/hotaq/agent-workspace/actions/runs/47514619717)
- [x] A saved folder chat reopens in the same folder after restart. [Engine (#75)](https://github.com/hotaq/agent-workspace/pull/75) · [Reopen history (#80)](https://github.com/hotaq/agent-workspace/pull/80)
- [x] Security review passes on both engine PRs. [Engine 2a (#72)](https://github.com/hotaq/agent-workspace/pull/72) · [Engine 2b (#75)](https://github.com/hotaq/agent-workspace/pull/75)

## Open follow-ups
- Fixed in S12: the MCP chip asks again when a replacement folder process is ready, while its first turn is still running. The existing turn-end and card-close refreshes still apply.
- The reported ~60 s first folder-chat start after a reboot was not measured. The 3.2 → 1.7 s result is for a warm start with one MCP server.
- A Blocked line for a refusal without a card appears live only. Codex keeps no matching item. Restoring it needs a bounded private history keyed by the persistent Codex turn ID, so it remains live-only in S12.

## PRs (FLOW 6E, by layer)
1. Probe + results in this story (Dev 2). Docs: CI + Engineering Lead.
2. Engine (Rust), in two PRs (Engineering Lead, 2026-12-05):
   - 2a: the folder process per chat, its settings and checks, rule 8's filter, activity events, Stop, the folder-chat record; every request still declined. CI + Tester + Security.
   - 2b: chat commands for folder chats, approvals forwarded with rules 8–10, the 300 s timeout. CI + Tester + Security.
3. Screens: folder picker, activity items, approval card. UX/UI shows the owner 2–3 directions before code (skill `ui-direction-review-with-owner`); Dev 2 does the logic, UX/UI the look. CI + Tester + UX/UI.
4. Reopen history, MCP server list, live Blocked line, list follow-ups and warm-start improvement (#80). CI + Tester + UX/UI + Security.

## Out of scope
- Network for commands (later, behind its own card)
- Changing a chat's folder after it starts
- Several folders in one chat
- Memory and standing instructions (plan step 3)

## Tasks
- [x] Dev 2: probe (after #60): results and engine recommendation above
- [x] Dev 2: follow-up probe of Codex's scoped permission requests (answer 7); recommendation changed
- [x] Security: scoped grants approved with conditions (rules 7–10)
- [x] Dev 2: probe Security's open items (answer 8)
- [x] Security: pass rules 7–10 and answer 8 before the engine PR ([round 2 on #68](https://github.com/hotaq/agent-workspace/pull/68#issuecomment-7419562262))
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
| Granular: scoped ask → write done | 2.8–3.9 s (model time included) | probe 8 (4 shell writes) |
| MCP prompt `turnId` (PR 3) | 4 of 4 prompts carry the running turn's id, each while an `mcpToolCall` item of the same server + tool is open; 0 null. 17.5 s, 1 thread deleted, 0 processes left | `s10-folder-probe.py mcp_turn` |
| Folder list paging (PR 3) | 2,201 CLI threads in one folder: found after 23 pages, within the 10 s budget; budget 0 → `partial` | `chat.rs` test |
| Folder dialog dependency (PR 3) | `tauri-plugin-dialog` 2.9.0 (+ `rfd` 0.18.0, `tauri-plugin-fs` 2.8.0 as a library, `objc2-uniform-type-identifiers` 0.3.2: 4 new crates); release binary 3,586,640 → 3,769,456 B (+182,816 B, +5.1%) | `cargo build --release`, before/after |
| Screen JS (PR 3, logic only, before UX/UI's CSS) | 345,742 B (+19,360 B, +5.9%); gzip 105,963 B (+5,642 B) | `vite build`, main vs branch |
| Screen JS (PR 3 round 2, with UX/UI's CSS and main's #73) | JS 351,415 B (+2,555 B on round 1's 348,860 B); CSS 26,724 B. Vitest 364 tests (round 1: 348); Rust 193 + 2 ignored, 33.3 s | `vite build`, `vitest run`, `cargo test` |
| Folder chat start (PR 4, real Codex 0.169.0, warm, 1 MCP server) | each Codex start 1.5–2.1 s, of which `account/read` 1.4 s (`initialize` 0.1–0.3 s); with MCP servers it starts twice. Second start skips the sign-in check: new chat 3.2 → 1.7 s, new + open 7.1 → 3.5 s. The ~60 s first start after a reboot was not reproduced (no reboot here) | `real_codex_takes_the_folder_settings` timed, probe |
| MCP server list (PR 4) | `mcpServerStatus/list` `toolsAndAuthOnly` 31 ms; `full` 2.5 s (not used) | probe |
| Screen (PR 4) | JS 357,120 B (+5,090 B, +1.4% on main 352,030 B); gzip 111,040 B (+1,400 B); CSS 28,180 B (+1,270 B, UX/UI's). Vitest 380 (main 364); Rust 213 + 2 ignored, 36.8 s; e2e 27 | `vite build` main vs branch, `vitest run`, `cargo test`, `playwright test` |
| Probe 8 | 313 s in 7 runs, 35 turns; 22 threads deleted, 0 processes and 0 temp folders left | `s10-permissions-probe.py` `granular|deny_glob|session|proxy`, `s10-security-probe.py` |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-04: created (draft) by Engineering Lead with the owner's three decisions.
- 2026-12-05: Security's plan review (6 blocks) adopted; owner picked direction A, typing declines, Allow for this chat (app-side, exact match).
- 2026-12-05: probe on real Codex 0.169.0 (Dev 2). The profile blocks secrets. Needs a decision: command Allow means no sandbox, and network requests can't be told apart. Stop doesn't kill the command. `code_mode_host` on and `unified_exec` off are required.
- 2026-12-05: follow-up probe of Codex's scoped permission requests (Dev 2). An exact-path grant for one turn keeps the sandbox, and it's gone next turn. A network grant opens every host. Recommendation: cards for scoped grants + apply_patch + MCP; unsandboxed command requests declined with no card; developer instructions so Codex asks scoped first.
- 2026-12-05: Security approved scoped grants with conditions (rules 7–10). Probe 8 (Dev 2): granular rejects escalations inside Codex and keeps scoped asks; with the instructions Codex asks scoped 3 of 3 times, and apply_patch outside becomes a grant. `.env` globs block read and write. Session grants end at restart. developerInstructions survive resume and can't be replaced there. `exec_permission_approvals` stays off.
- 2026-12-05: engine PR 2a (Dev 2): the folder process, its checks, rule 8's filter, activity, Stop and the folder-chat record in `src-tauri/src/workspace.rs`; approvals still all declined until PR 2b. Real Codex 0.169.0: the settings pass every check, Stop kills a sandboxed command, and `.env` files 1–9 folders deep stay blocked without `glob_scan_max_depth`.
- 2026-12-05: PR 2a round 2 (Dev 2), the 6 blocks from Tester and Security:
  - **Stop:** also ends a command that is still `sandbox-exec`, in its first ~4 ms before it enters the sandbox. The stopped turn's command groups are listed at the Stop, and no new turn begins until they end.
  - **Config check:** the `aw_folder` profile must read back exactly (no merged keys). Every MCP tool's own `approval_mode` is forced to `prompt` and checked. `allow_login_shell`, `notify`, hooks, history and update checks are checked too.
  - **Rule 8:** names and the deny list are compared without case (`.ENV`, `.Git`), and `.aws` is added.
  - **Record:** it lives in a private 0700 folder. A file with any bad entry or another version is refused and never overwritten. A failed resume keeps the chat.
- 2026-12-05: engine PR 2b (Dev 2). Lead's ruling on #72: track every command group from its start.
  - **Commands:** `chat_new { folder }`, `chat_folders`, `chat_approve`, events `chat://activity`, `chat://approval`, `chat://approval-closed` (`src-tauri/src/chat.rs`).
  - **Approvals** (`src-tauri/src/approvals.rs`):
    - Cards for scoped grants, apply_patch and MCP calls. Each has a nonce plus its turn and is taken once.
    - Rule 8's filter runs again at the answer. "Allow for this chat" matches exact `(path, access)` or `(server, tool, raw arguments)`.
    - Cards decline after 300 s, on release, quit and turn end, and on Stop of their own turn only. After a Stop, that turn's requests are declined with no card (decided under the cards' lock).
    - An apply_patch that moves a file shows its target, and the target passes the filter too. Only `add`, `delete` and `update` changes are accepted.
    - Requests left from an earlier turn are declined before the next turn starts. Only an MCP prompt may come without a turn id.
  - **Stop:**
    - A kqueue fork notice records every process the folder process starts (about 0.005% of one core per idle chat). A group whose leader exited first is still ended.
    - A chat ends only groups its own Codex started, so another chat in the same folder is never touched.
    - A per-turn Stop pauses Codex while it lists and signals the groups. Close pauses it for good.
  - **Limits:**
    - A command's child that starts a new session (`setsid`) is not tracked. It stays in the sandbox.
    - The fork notice wakes the tracker, which then lists Codex's children. A command whose first process exits before that listing is not tracked, and it stays in the sandbox. A probe caught 40 of 40 shells that exit at once; `sandbox-exec` alone takes about 4 ms.
    - Every group is checked again (group > 1, every member sandboxed) right before each SIGTERM and SIGKILL.
    - Deferred to PR 3, before any card shows: a late MCP prompt with no `turnId` (probe what Codex 0.169.0 sends), the card timer threads, and the 20-page folder list cap.
    - The TOCTOU note from 2a stands.
- 2026-12-05: PR 3 (screens), the logic part (Dev 2; the look is UX/UI's, same branch, split by file):
  - **Before any card shows** (Lead's ruling on #75):
    - Real Codex 0.169.0 sends `turnId` on every MCP prompt (probe `mcp_turn`), so a prompt with no `turnId` is always declined.
    - A card's timer thread ends when its card does (answered or closed).
    - The folder list has no page cap. It pages until every recorded chat is found, within 10 s, and else says `partial`.
  - **Folder chip:**
    - A new chat starts in the last folder: `chat_new { last: true }`. Rust picks the newest recorded folder that still passes rule 3 as it is; with none, the chat is text-only.
    - Before the first message, the chip's menu moves the chat. The new chat is made first, then the old one is let go, so a refused folder changes nothing.
    - A refused folder shows Rust's reason code (`why`), in words from `copy.ts`.
    - After the first message, or for a saved chat, the folder is plain text. `chat_open` returns `folder`.
  - **Web search** (Codex 0.169.0 schema): `results` comes only from a standalone search and is often null, so the line shows a page count only when Codex listed results (never "0 pages"). `action` says what was done: Opened <url>, or Searched a page for <text> with the URL in the line's body.
  - **Paths:** a file inside the chat's folder is named from the folder (`src/week.ts`, mock A), with the full path as the tooltip. Files outside it, on the cards and their lines, keep the full path.
  - **Waiting line:** while a card waits, no "Waiting for reply" shows under it; once the card is answered, the waiting line comes back with the real time.
  - **Steps:** one line per item (`data-kind`, `data-state`), using native `<details>`. A running step is open, and a finished one starts closed. A command shows its last 4 lines and "Show all N lines". Its output is capped at 256 KiB, and a body is drawn only while open.
  - **Card:**
    - Decline comes first and gets focus (not while you are typing). Esc declines it; with no card, Esc is Stop.
    - Allow once / Allow for this chat. The status says "Needs you".
    - The card turns into its line at once. If Rust had closed it first, the line says why.
    - Owner pick: a message sent while a card waits declines it and goes to Codex as a steer.
  - **Saved folder chats in the list** (Lead: in PR 3): `chat_folders` is loaded once at launch, and again on Try again if it failed. Its chats are placed among the rows by date. One older than the last loaded page waits until its page (or every page) has loaded. If listing ran out of time or failed, the list says some folder chats couldn't be listed. A folder row opens with its folder fixed.
  - **"Choose folder…"** (owner: tauri-plugin-dialog). `chat_choose_folder` opens the native folder dialog from Rust only. capabilities/main.json is unchanged, and the webview's `plugin:dialog|*` calls are refused (test). Rule 3 runs on the pick before the screen gets it; a refused pick fails `folder_refused` with `why` and the path.
- 2026-12-05: PR 3 round 2 (Dev 2; Lead's ruling on round 1: Tester blocks 1–6, two follow-ups, Security's two):
  - **1 Folder chats at launch:** a text-only hub that starts drops only text chats' connections; a folder chat keeps its own process.
  - **2 Move then switch:** the old chat is let go by the list (`made`), once. A new chat made after its pane left is let go too.
  - **3 Partial list:** a page that runs out of time keeps the chats already found (`partial`). The note has Try again (asks `chat_folders` again; the text-only list stays). Until the folder chats come, a search says "Searching older chats…", never "No chats match", and asks for no page.
  - **4 What was granted:** `chat_approve` returns `{ granted: "all" | "part" | "none" | null }` (Rust checks the files again first). The line says "You allowed some: the other files changed" or "Not allowed: the files changed since Codex asked". When Rust says `not_waiting` before it says why it closed the card, the line takes the reason once it comes.
  - **5 Queue strip:** its send declines a waiting card and goes as the reason, as the box does.
  - **6 Steps:** a step's end that comes after its turn's end still shows (exit code, output). A turn that fails ends its running steps failed. Rust sends the last 64 KiB of a long output (from a line start, after "…"); the deltas win when they hold more.
  - **Follow-ups:** focus goes to the next card or the box when Rust closes the focused card. A saved folder chat whose folder is refused now says why and where, with Try again.
  - **Security:** the webview's `plugin:fs|read_file`, `read_dir` and `write_file` are refused (test). One folder dialog at a time; after it returns, the move is checked again (no message sent, no move under way, not opening, ready).
  - **Split to PR 4** (Lead; not started until Lead says so): history steps on reopen (Tester 7) and the MCP server list (Tester 8; UX/UI's design parked at `Shared/Transfers/s10-mcp-servers/`).
- 2026-12-05: PR 3 last commit (Lead's final ruling on #76, no round 3):
  - **T6:** Rust says a command's output was cut with `outputCut: true` (its last 64 KiB, from a line start), not with a leading "…", so an output that starts with "…" is whole. The screen joins the cut end to the streamed pieces by overlap: the end's lines already at the streamed end are not added again, and lines that never streamed (exit 3's last lines) are kept.
  - **T4:** after you answer, the card's line says "Sending your answer…" until Rust answers, then what came of it (what it granted, or why it closed). A close reason that comes after the line said "Codex went on" (the turn ended first) wins.
  - **To PR 4** (Lead): T3 (search pages while the folder chats load; a partial retry that keeps known chats) and Tester's round-2 follow-ups. Also from the real-app run: a write refused by rule 3 with no card (a root-owned parent such as `/Users/Shared`) shows a "Blocked" step line with the reason; measure the ~60 s first folder-chat start after a reboot.
  - **Owner on the real card:** buttons 28 px (UX/UI's CSS). The auto-focused Decline is marked `data-ring="off"` until the first key press, then `"on"`; leaving it drops the mark (WebKit draws `:focus-visible` for a focus set by code after Enter).
- 2026-12-05: PR 4 (Dev 2; Lead's scope, message 304a05d3):
  - **1 History steps (Tester 7):** a saved folder chat's turns come back with their steps: `thread/turns/list` (`itemsView: full`) items are read as their live `item/completed` was, into `kind: "step"` history items; the screen draws them with the same `addActivity`. A chat's history keeps the newest 2 MB of output and diffs; older steps say "Not kept for older steps" (no "+0 −0").
  - **2 MCP servers (Tester 8, UX/UI's design):** `chat_mcp_servers` returns names and status only (rule 5): connected, signIn, starting, failed (a status this app doesn't know is failed; turned-off servers are left out). The chip after the folder chip says how many, "K not connected" (red if one failed) or "K starting"; its list names each. Asked when the folder chat starts, after an MCP card closes, and every 2 s (5 times at most) while one starts. Couldn't list: a plain chip says so.
  - **3 T3:** no page while `chat_folders` is out; a partial retry merges with what was found before; with a partial list a search with no match says "No listed chats match".
  - **4 Blocked line:** a write rule 3 refuses with no card leaves "Blocked", the file, and why (`Guard::check_path` codes; `/Users/Shared` is `not_owned`). A patch with a refused path too.
  - **5 Start time:** see Numbers. Cheap fix taken: the sign-in is checked once per folder chat start.
  - **6 Follow-ups:** the queue send says "Decline and send" while a card waits; a hidden card that closes leaves focus where it is; Codex's start counts in the folder list's 10 s budget; a folder picked after the pane went away moves nothing; shorter partial/recheck lines; folderRefused names the folder first. Security to check: the Node folder first on a folder chat's PATH (#77).
  - **Round 2 (Tester's 4 blocks, Security's 2 ต่อยอด):**
    - An older step of several files still names them when its diffs were not kept.
    - A step Codex never ended in an interrupted or failed turn ends as the turn did (not done).
    - The MCP servers are asked again after each turn and after a late MCP card close; a chat that let go of its Codex keeps what the chip showed instead of "couldn't check".
    - "Show older chats" asks for no page while the folder chats load.
    - The history budget is strict newest-first.
    - No "No saved chats yet" next to the partial note.
    - MCP names pass `plain()`; status and reason lookups use `Object.hasOwn`.
  - **Round 3 commit (EL ruling, no review):**
    - A command that never finished (no exit code, in a stopped or failed turn, live or reopened) says "Stopped … didn’t finish", never "Ran".
    - "No saved chats yet" waits for the folder chats.
    - Follow-up: the MCP chip isn't asked again while a restarted Codex runs its first turn.
    - Known limit: a Blocked line is live only (Codex keeps no item for a request refused with no card).

