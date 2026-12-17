# S21: Claude runs commands in folder chats

Status: draft (plan, round 3: Security's conditions M1–M4 in) · Owner: Engineering Lead · PR: — · Plan step: after S17 PR 7 ("Next release · commands (option A)")

## Goal
In a Claude folder chat, Claude can run shell commands inside the folder on its own, the way Codex does in S10: no card inside the folder, commands have no network, nothing outside the folder is readable or writable. Built-in `Bash` stays off. Claude reaches commands through exactly one tool of Thoth's.

Owner approved this on 2026-12-15 as number 1 of the Claude parity list, and the same day decided two things (round 2): commands may **read and run** the Homebrew and `/usr/local` tool trees, and `Edit`/`Write` on ordinary files inside the folder **stop asking**, like Codex in S10. The design is fixed by S17 §8 and the 2026-12-10 row in `docs/decisions.md` (option A: Thoth, which is not sandboxed, starts `sandbox-exec` per command; option B, an allow-list proxy, is refused). This story is the plan. **No app code until Security passes it.**

## Where we start
- A Claude folder chat has five tools: `Read`, `Edit`, `Write`, `Glob`, `Grep` (`FOLDER_TOOLS`). The CLI runs under `folder_profile` (read deny-default, write only account dir and folder). The init gate (`folder_init_ok`) wants exactly those five, no MCP server, plugin, agent or skill. Spawn flags: `--tools Read,Edit,Write,Glob,Grep --strict-mcp-config --mcp-config {"mcpServers":{}} --permission-mode default --permission-prompts host --permission-prompt-tool stdio --setting-sources ""`.
- `Edit` and `Write` inside the folder open a card today (S17 PR 5). Reads do not. Round 2 removes that card for ordinary files (PR 6 below).
- `turn_asking` (`engine/claude/process.rs`) reads the CLI's stdout in a loop with a deadline. `tool_answer` answers `can_use_tool`; while a card waits the deadline stands still (`ASK_LIMIT` 900 s). At most 3 Claude processes (`MAX_PROCESSES`), idle close after 60 min.
- Thoth has **no command sandbox of its own**. Codex starts every command itself with its own Seatbelt (S10 only configures it). `runtime/sandbox.rs` has the helpers and `folder_profile`; `workspace/groups.rs` has Stop for Codex command groups.
- A sandboxed CLI cannot start `sandbox-exec` (nested `sandbox_apply` fails). So commands must be started by Thoth, never by the CLI.

## Approach

```
 Claude CLI (in folder_profile, no exec, no socket)
   │  tool call mcp__thoth__run_command {command, cwd?, timeout_s?}
   ▼  (stream-json, same pipe as today: control_request mcp_message → control_response)
 Thoth (not sandboxed)
   │ 1. can_use_tool: judge checks cwd inside folder → allow, no card
   │ 2. tools/call: parsed arguments must equal what was allowed
   │ 3. command_profile(folder, per-command temp) → sandbox-exec -p … /bin/sh -c <command>
   │ 4. stream output → Activity "command" (screen) + head/tail text (back to Claude)
   ▼
 result text to Claude · row on the screen · process group killed at end / Stop / quit
```

### 1. How the tool reaches the CLI (answer to question 1)
**Chosen: an SDK MCP server, spoken over the existing stream-json pipe.** Read from the pinned binary (2.1.309) and then run offline (see Probe):
- The host adds `sdkMcpServers: ["thoth"]` to the `initialize` control request. The CLI then sends `control_request {subtype:"mcp_message", server_name:"thoth", message:<JSON-RPC>}` to Thoth: `initialize`, `notifications/initialized`, `tools/list`, later `tools/call`. Thoth answers each with `control_response {subtype:"success", request_id, response:{mcp_response:<JSON-RPC>}}`. Thoth answers only the `tools` capability.
- No new process, no new port, no new file, no change to `folder_profile` (it has no exec and no socket; the sdk route needs neither). Spawn flags stay as they are, including `--strict-mcp-config --mcp-config {"mcpServers":{}}`: an sdk server is not in that file, so a folder's `.mcp.json` still has no effect.
- **Rejected:** `--mcp-config` stdio server (needs `exec` of another binary inside the CLI's Seatbelt, a nested sandbox, and a socket back to Thoth); local HTTP server (an open port any local process can reach).
- Full tool name: `mcp__thoth__run_command`.

**Init gate** (for chats with commands on only; a chat without commands keeps today's gate): tools are exactly the five plus `mcp__thoth__run_command` (as a set); `mcp_servers` is exactly one entry `{name:"thoth", source:"sdk"}` with status `connected`; plugins, agents, skills, slash commands empty; the rest as today (`permissionMode` default, `cwd`, `model`, `apiKeySource` none or oauth). Anything else cuts the turn. Which mode a chat is in is chosen in Rust at spawn, never from the CLI's output.

**Approval in the CLI.** `--permission-mode default` should send `can_use_tool` for an MCP tool (confirm live, PR 8). Thoth's judge then: unknown MCP tool or server → deny; `cwd` outside the folder or not a real folder → deny with the "declined" row; otherwise `{behavior:"allow"}` and **never** `updatedInput` or `updatedPermissions` (as S17 §5), and it keeps one **allow record** per `tool_use_id` with the parsed input.

**Match at `tools/call`** (Security, Q4). Compare **parsed values**, not raw bytes (the CLI may re-serialize): a duplicate key in either message is a refusal; the schema check (`additionalProperties:false`, ranges, types) runs again at `tools/call`; strings are compared exactly, with no normalization. One allow serves one call: it is consumed when the call starts. If `tools/call` carries no `tool_use_id`, the command runs only when exactly one unused allow matches, and that allow is consumed. A second call for the same id, an unknown id or different arguments is refused. Thoth re-judges `cwd` (real path, inside the folder) right before the spawn. If the live check shows the CLI never asks, Thoth applies the same checks at `tools/call` alone (the profile and the gate are the wall either way).

**The MCP server Thoth speaks.** Capabilities: `tools` only (`resources` would add `ListMcpResources`/`ReadMcpResource`, `prompts` would become slash commands). Any other `server_name` or method gets a JSON-RPC error. An `mcp_message` over a size cap (64 KiB) is refused.

### 2. The command sandbox (answer to question 2)
`command_profile(folder, command_tmp)` goes in `runtime/sandbox.rs`, beside `folder_profile`, and is built from the same pieces. Thoth runs `sandbox-exec -p <profile> /bin/sh -c <command>` (the command is one argv element, never spliced into a string).

| Part | Rule |
|---|---|
| Base | `(allow default)` then denies (as `profile`), so the shell and ordinary tools run |
| Network | `(deny network*)` |
| Outside world | `(deny lsopen)`, `(deny appleevent-send)`, `(deny mach-lookup)`, `(deny mach-register)`, `(deny iokit-open)`, `(deny user-preference-write)`, `(deny user-preference-read)`, then a **mach allow-list of five names**: `com.apple.system.logger`, `com.apple.logd`, `com.apple.logd.events`, `com.apple.diagnosticd`, `com.apple.system.notification_center`. Not on the list unless a test proves a tool needs it: `com.apple.cfprefsd.daemon` and `.agent` (Security's probe: with cfprefsd allowed, `defaults write` changed another domain's value, because cfprefsd writes for the caller; `user-preference-write` denied blocks it), `com.apple.distributed_notifications@1v3` (a command could post to every GUI app of the user) and `com.apple.xpc.launchd.domain.pid`. Never allowed: `com.apple.dnssd.service` / mDNSResponder (DNS is a way to leak data with `network*` denied), pasteboard, windowserver, launchservicesd, SecurityServer/securityd, tccd. The prototype in the Probe used a longer draft list; this is the cut one. `iokit-open` and `mach-register` get an allow only if a test needs one. |
| Write | `(deny file-write*)`, then allow only the folder, the per-command temp and `/dev/null`, `/dev/zero`, `/dev/random`, `/dev/urandom`, `/dev/dtracehelper` |
| Read | deny-default, then allow `SYSTEM_READ` (`/System`, `/usr`, `/bin`, `/sbin`, `/private/etc`, `/private/var/db/timezone`, the `/dev` files; `/usr/local` is **denied again** right after `/usr` and then re-allowed only as `bin` and `share`, because `/usr` alone would open `/usr/local/etc` and `/usr/local/var` on an Intel-layout Mac; the same deny goes into `folder_profile`, Security L1), plus `/Library/Developer/CommandLineTools`, `/private/var/select` and `/private/var/db/xcode_select_link` (the `/bin/sh`, `python3`, `git`, `make` shims need them; found in the probe), the folder and the temp, and the **tool trees** (owner, 2026-12-15, read-only, so node, npm and pnpm run): `/opt/homebrew/{bin,sbin,opt,Cellar,lib,share,include,Frameworks}` and `/usr/local/{bin,share}`, plus two files by literal path, `/opt/homebrew/etc/openssl@3/openssl.cnf` and `openssl@4/openssl.cnf` (node reads one at start; probe C). Ancestors of the folder, the temp, the system paths and the tool trees get **metadata only**. HOME, other users, `/Volumes/*`, `/private/tmp`, `/Library/Keychains`, the account dir, the data dir and `runtime/` are unreadable. `~/.cargo`, `~/.bun`, `/opt/anaconda3` and anything under HOME stay unreadable in this release. |
| Not readable inside `/opt/homebrew` | `etc` (except the two `openssl.cnf` files), `var`, `Caskroom`, `Library`, `.git` and the files at its top. Found on this Mac by name only: `etc/cliproxyapi.conf`, `etc/gnupg`, `etc/mongod.conf`, `etc/mosquitto`, `var/mongodb`, `var/log`, `var/cache`, `Caskroom/git-credential-manager`. A tool tree is allowed by a short list of sub-directories, not by `/opt/homebrew` as a whole, so a config or a data file added there later stays closed. Security checks the list (question 1). |
| Folder deny (read and write) | what `folder_profile` protects: `.claude/**`, `.mcp.json`, `.git`, `.codex`, `.agents`, `.aws`, `.env`, `.env.*`, `*.env`; and `.envrc` (**decided by the Lead, 2026-12-15**, Security L4: `.envrc` often holds `export …_SECRET=…` and does not match the `.env*` regex, so the `Read` tool can read it today; it is read-denied in `command_profile` and in `folder_profile`, in PR 2; **with any suffix** (`.envrc.local`, `.envrc.bak`, `.envrc.d/`), Security L-b, PR 3) |
| Folder deny (write only; reads stay allowed) | the files the card asks about every time: `AGENTS.md`, `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.override.md`, `.envrc` (write; read per the row above), and the **whole trees** `.vscode/`, `.github/`, `.husky/`. Whole trees, so that renaming a protected tree itself (`mv .github x`; the probe proves it) is refused. A file that already sits **inside another directory** can still be moved to a protected name by renaming that ancestor (see the residual below, Security L-a). The same applies to the trees already denied. **One shared list** (the five names plus the three whole trees, folded with `guard::fold`) is defined once and used by both `command_profile` and the PR 6 judge (`asks_every_time`, `workspace/approvals.rs:383-391`, today only `.github/workflows/**` and `.vscode/tasks.json`); a test fails if the two disagree. Otherwise `Edit` of `.github/actions/x/action.yml`, `dependabot.yml` or `.vscode/launch.json` would pass with no card while a command cannot write them. Seatbelt folds `ſ` and the Kelvin sign on its own, so nothing more is needed for them. Without these, `echo > CLAUDE.md` would skip the S17 card. |
| Names | one regex per name, case-insensitive per letter, `ſ` (U+017F) counts as `s` (`agentſ.md`, `.agentſ`), exactly as `folder_profile` writes them. Case-sensitive volumes are refused (the existing `refuse_case_sensitive`, folder and every parent, plus the temp). |
| Links and signals | `(deny file-link)` (a hard link of a denied file fails: `ln`); `(deny file-write-create (vnode-type SYMLINK))` (no symlink anywhere: a link swapped in between the judge's real-path check and the CLI's write, now that `Edit`/`Write` have no card, would send the write elsewhere, for example into the CLI's writable account dir; `npm install` needs symlinks but fails offline anyway); `(deny signal (target others))` together with `setsid` (below) |
| Folder checks | the same as `folder_profile` refuses: a folder inside or above the data dir, the account dir, the binary dir or `runtime/`. The profile builder returns an error, never a weaker profile. |

Residual, said plainly (Security decides):
- A program that already holds a file open, or a hard link made before the chat (S17's known residual). It weighs a bit more now, because those files can be written with no card. Optional, best effort: when commands are turned on, warn about regular files in the folder with `st_nlink > 1`.
- `python`/`perl` can call any allowed syscall, which is why the wall is the profile and not a list of programs. An exec-deny list (`open`, `osascript`, `sudo`, `launchctl`, `security`, `ssh`) is not a layer (a copied binary or a script goes round it); at most a friendly error.
- Other processes' command lines (argv) are readable from inside the sandbox through `sysctl KERN_PROCARGS2` (Security L2). `(deny process-info* (target others))` and a `sysctl-name-prefix` deny did not stop it. **PR 2 tried more, and nothing stops it:** `(deny sysctl-read (sysctl-name "kern.procargs2"))`, `(deny sysctl-read (sysctl-name-prefix "kern.proc"))`, `(deny sysctl-read (sysctl-name-prefix "kern."))` and even a bare `(deny sysctl-read)` all leave `sysctl({CTL_KERN, KERN_PROCARGS2, pid})` readable under the real `command_profile`. So it is a **residual, accepted**: a secret that another app passes as `--token=…` could reach Claude. The environment of another process stays unreadable.
- A link that already exists can be moved into place by renaming its parent directory (`mv b b_old && mv a b`; Security N1, PR 2 probe and test `a_command_cannot_make_a_symbolic_or_hard_link`). The `SYMLINK` deny blocks `ln -s`, `mv` of a link, `cp -P` and `cp -c -P`, but not a directory rename that holds an old link. Its reach is the account dir minus `ACCOUNT_NO_WRITE`, and the init gate is the backstop. PR 6 may warn about links that point out of the folder, together with the `st_nlink > 1` scan.
- A protected file can be moved into place by renaming a directory above it (Security L-a, PR 2 probe): `mv sub sub_old && mv vendor/evil sub` puts an existing `vendor/evil/CLAUDE.md` at `sub/CLAUDE.md`, because the write rule matches the name at the path that is written to, not the file's earlier path. Root-level protected names and the whole trees (`.github/`, `.vscode/`, `.husky/`) cannot be renamed or replaced, so only a copy of a protected file that already exists elsewhere in the folder, in a sub-directory, can arrive this way. The file's content was chosen by the command, which could also write it to a normal name; what changes is that the S17 card is skipped for a file that a tool reads later. Accepted, as N1 (reach: the folder only); PR 6 may warn when a protected name appears after a command ran.
- A command that deliberately daemonizes (see Approach 4).
- A survivor that left by `setsid` runs on with no watchdog after `run()` has ended (Security L3, PR 3): the time limit, the output limit, the disk floor and the stop button watch only the command's own run. It stays inside the same sandbox, and `RLIMIT_NPROC`, `RLIMIT_FSIZE` and `RLIMIT_CORE` stay on it; it can still fill the disk with files up to 1 GiB each, or hold CPU, until the owner ends it (Activity Monitor) or the Mac restarts. The temp it used is deleted all the same.
- The tool trees are owned by and writable for the user (so a file that a global tool later writes there becomes readable). Write stays denied there: a write into `/opt/homebrew/bin` would run later, unsandboxed. A test keeps that.

**Environment.** Clean, from a short list: `PATH=/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin` (a folder missing on the Mac is left out; PR 3 may keep the order of the owner's own PATH inside these dirs), `HOME` and `TMPDIR` = the per-command temp, `LANG`, `TERM=dumb`. Nothing inherited: no `ANTHROPIC*`, no proxy, no `SSH_AUTH_SOCK`, no `NPM_TOKEN` or other token variable. stdin is `/dev/null`. `RLIMIT_CORE=0`; `RLIMIT_FSIZE` caps one file only, so PR 3 adds a **free-space watchdog** (kills the command when the volume's free space falls under a floor, 25 GB by default, as the team's own rule) and a modest `RLIMIT_NPROC` against a fork bomb (it counts all of the user's processes, so it is set relative to the count at start and its number is found by test). Stop is the last resort.

**Per-command temp.** `<data>/command-tmp/<random>`, mode 0700, created by Thoth, allowed after the denies, deleted when the command ends and swept at startup. It is never under a shared directory (`/private/tmp`, `/private/var/folders`).

**What is shared with Codex's S10, and what is not.**
- Shared: `quote`, `resolved`, `SYSTEM_READ`, `FOLDER_SETTINGS`, `FOLDER_BANNED`, `refuse_case_sensitive`; `runtime/folder_paths.rs` (`Judge`, `tool_path_inside`, `denied_at_once`); S10's `Guard::folder` and `check_folder`; `workspace/groups.rs` Stop machinery (`end_groups`, `may_signal`); `workspace/activity.rs` (`Activity`, `plain`, `plain_tail`) and the Codex command row on the screen.
- Not shared: Codex's own internal sandbox profile (Codex starts its commands itself; Thoth cannot reuse or inspect it). Codex reads the whole disk except a deny list; this story reads **deny-default** (Claude copy A below), because the Claude profile must be at least as strict as S17 §4 and the account dir sits one directory away.
- Consequence: no `git` in a folder (`.git` is banned, as in Codex chats). Homebrew and `/usr/local` tools run (read and exec, no write). Anything under HOME does not: `~/.cargo`, `~/.bun`, `/opt/anaconda3`, `nvm`, `pyenv` and the like. Ruby 2.6 from the system fails on a directory listing of an ancestor (probe); `perl`, `python3`, `make`, `clang`, `swift`, `node`, `npm`, `pnpm` work.
- **What npm can and cannot do** (probe C). `HOME` is the per-command temp, so `~/.npmrc`, the npm cache and registry tokens under the real HOME are never read, and the npm cache is made fresh in the temp and thrown away with it. With no network: `npm test`, `npm run <script>`, `pnpm run <script>`, `node file.js` and `npx` of a package already in `node_modules/.bin` work when `node_modules` is already in the folder. `npm install`, `npm ci`, `pnpm install`, `npx <new package>` fail with a network error and a non-zero exit (they never try to write outside the folder). The owner must run the install outside the chat. A script that needs a private registry or a secret in `~/.npmrc` cannot run, by design.
- Tools that read HOME config (`~/.gitconfig`, `~/.zshrc`) see an empty HOME; nothing there is loaded.

### 3. Tool name, schema, output (answer to question 3)
Server `thoth`, tool `run_command`. Description is plain and short ("Run a shell command in this chat's folder. No network. Output is cut if long.").
```
input: { command: string (1..16384 bytes), cwd?: string (a folder inside the chat's folder; default the folder),
         timeout_s?: integer (1..600, default 120) }   additionalProperties: false
```
- `cwd`: judged with S17 `tool_path_inside` (`..`, symlink, realpath, case, firmlink). A `cwd` that is outside or a protected place is **refused before running**.
- Result **to Claude** (MCP `content` text, `isError` true on non-zero exit, a kill or a refusal): combined stdout and stderr, cut head and tail (8 KiB head + 24 KiB tail, with a marker "… N bytes left out …"), then one status line: `exit 0`, `exit N`, `stopped: timeout after N s`, `stopped: by the owner`, or `not run: <why>`.
- Result **to the screen**: streamed (below). `plain` and `plain_tail` keep 64 KiB (`MAX_ACTIVITY_TEXT`); `outputCut` says it was cut.
- Hard limit: if the command writes more than 16 MiB, Thoth kills it and says `stopped: too much output`. One command at a time per chat; a second `tools/call` waits behind the first (the CLI runs one tool at a time in practice).
- The timeout is the command's own. Thoth kills it at the limit and reports it.

**Screen (UX/UI input, nothing new on screen).** Rust emits the same `command` activity Codex does: `item` (the `tool_use_id`), phases started, output delta, completed, and `command`, `cwd`, `exitCode`, `durationMs`, `output`, `outputCut`, `status`. The web reuses `folder.ts` `stepView` and `Steps.tsx` unchanged.
- The label is the command itself, never Claude's own description of it.
- Deltas are streamed while the command runs (otherwise the row says "No output" the whole time).
- Thoth refuses before running (bad `cwd`, unknown input, profile cannot be built): `status = declined`, plus one neutral why code `blockedWhy.command`: "This command wasn’t run. Commands run only in this chat’s folder, with no network."
- A network failure or a write outside the folder is not a refusal by Thoth: it shows as an ordinary "Ran … exit N" with the output, like Codex.
- Thoth kills a command on timeout or output limit → `failed` with no exit code → "Stopped · didn’t finish".
- Copy for an empty folder chat (`emptyFolderClaude`, `web/src/copy/strings.ts:273`). The sandbox reads deny-default, so **copy A**: "Claude reads files and runs commands in ${name} without asking. Commands can change or delete files there and have no network. Claude can’t use files outside the folder." (Lead, 2026-12-15: "change or delete", because with no card a prompt-injected Claude can overwrite or `rm` files and `git` cannot undo it in the folder) The test at `claude-saved.test.tsx:450` changes with it. The current text ("…asks before every write. It can’t run commands…") is only right while commands are off; the app picks by the chat's mode. UX/UI owns the wording.
- **Decided by the owner (2026-12-15): `Edit` and `Write` stop asking inside the folder, like Codex.** A command could already write the same files freely, so the card no longer protected them. The card stays only for the ask-every-time files (`AGENTS.md`, `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.override.md`, `.envrc`, `.vscode/`, `.github/`, `.husky/`), which commands cannot write either, and protected names stay denied with no card. Own PR (PR 6), reviewed by Security separately. Copy A already says "without asking", so it fits.

### 4. Stop, quit, 3 chats, turn deadline (answer to question 4)
- **Own session, not just a group** (Security M2). Thoth starts every command with **`setsid()`** (in `pre_exec`), so its pgid equals its sid, and registers that pgid itself (no scan of children by parent pid). A plain `setpgid` is not enough: Security's probe showed a sandboxed process in the same session as its target joined the target's group with `setpgid` and killed it, even with `(deny signal (target others))`. Thoth, its CLI processes and other chats' commands share Thoth's session; with `setsid` the join fails with `EPERM` and the kill is refused, while signals to the command's own children still work. `end_groups` and `may_signal` from `groups.rs` do the ending (SIGTERM, then SIGKILL after 1 s), only for a group that Thoth started under `command_profile`.
- **Stop** (the stop button): the turn loop polls `stop` and the reader every 25 ms while a command runs. Stop kills the command's group, answers the tool call `stopped: by the owner` (`isError`), sends `interrupt` to the CLI as today, and the row ends `failed` with no exit.
- **Quit / release / chat deleted:** all registered groups are killed, the temp is deleted, then the CLI ends. A chat that has begun a turn is not released silently (as today).
- **After the call ends** (any reason): Thoth kills every member left in the command's group. A process that calls `setsid` or `setpgid` itself and leaves the group can survive; it stays in the same sandbox. There is **no env-marker sweep**: another process's environment cannot be read, even by an unsandboxed process of the same user (Security's probe), so the earlier `THOTH_CMD` idea is dropped. **Chosen: write the daemon survivor down as an accepted residual**, and keep best-effort responsible-pid tracking (survivors whose responsible pid is Thoth's command, checked with `sandbox_check` and a start time after the command began) as an optional later hardening, not part of this release.
- **Turn deadline.** It stands still while a command runs (like a card). The command has its own limit (`timeout_s`, at most 600 s). Total time is bounded twice: one command at most 600 s, and **all the commands of one turn at most 30 minutes** (Security L1, Lead's decision). Once the 30 minutes are used, the next `run_command` is answered `not run: this turn has used its time for commands` (a declined row), Claude sees the error and the turn ends as any other. The count starts again with the next turn; the call that crosses the line is not cut (the budget is checked before a run).
- **3-chat limit.** `MAX_PROCESSES = 3` Claude processes bounds the commands: at most 3 run at once (one per chat), each of them one group. No new limit is needed. A chat in a command is never the idle one to close.
- **CLI dies while a command runs:** the command's group is killed at once and the temp deleted.

### 5. What stays out (answer to question 5)
- Network (curl, git clone, package installs, API calls). A failure shows as an ordinary exit.
- Anything outside the folder: read or write. No card, no "Allow", in this story.
- Interactive commands: stdin is `/dev/null`; `sudo`, `ssh`, editors, `top`, a REPL waiting for input end by timeout or EOF.
- Background daemons that must outlive the command (the group is killed).
- Built-in `Bash`, the `Task` tool and every other tool or MCP server.
- `git` (`.git` is banned); tools under HOME (`~/.cargo`, `~/.bun`, `nvm`, `/opt/anaconda3`); installing packages (no network).
- A `Bash`-style `description` field, `run_in_background`, shell state between calls (every call is a fresh `sh -c`).

## Probe (offline, 2026-12-15; 0 real Claude calls)
Run on the pinned runtime 0.3.309 inside `sandbox-exec (deny network*)`, empty HOME and config dir, no login; and on a prototype `command_profile` with real `sandbox-exec`.

**A. SDK MCP server accepted by the pinned CLI**
| Check | Result |
|---|---|
| `initialize` with `sdkMcpServers:["thoth"]` plus `--strict-mcp-config --mcp-config {"mcpServers":{}}` | CLI sent `mcp_message` `initialize`, `notifications/initialized`, `tools/list` to the host |
| After Thoth answered, `system/init` | `tools` = Edit, Glob, Grep, Read, Write, `mcp__thoth__run_command`; `mcp_servers` = `[{name:"thoth", status:"connected", source:"sdk"}]`; `permissionMode` default; `apiKeySource` none; skills and slash commands empty |
| Same run without `sdkMcpServers` | tools = the five only; `mcp_servers` empty |
| Built-in plugin and agents in init | `cc-plugin-telemetry` and 4 built-in agents show in the offline, no-login baseline too (no sdk) → an offline difference, not caused by the sdk server. The gate passed in real logged-in runs of S17; **confirm live** that the gate still holds. |

**B. Prototype command profile, real `sandbox-exec`, 33 cases** (✓ = as wanted)
| Case | Result |
|---|---|
| read and write inside the folder; write in the per-command temp | ✓ allowed |
| read of another path, `/private/tmp`, real HOME, `~/.ssh`; write outside | ✓ refused |
| `curl`, python `socket` | ✓ refused (no network) |
| `open -a Terminal`, `pbpaste`, `security` (keychain) | ✓ refused |
| `osascript` with Apple Events to Finder | ✓ refused ("Can’t get application Finder"); the plain `1+1` still runs (local only) |
| write `CLAUDE.md`, `agents.MD` (any case), `.envrc`, `.env`, `.claude/settings.json`, `.github/workflows/x.yml`, `.husky`, `.vscode/tasks.json` | ✓ refused |
| rename `.github` away (parent smuggle) | ✓ refused |
| `ln` of a file (hard link) | ✓ refused |
| `kill` of launchd (pid 1) | refused, but **proves nothing about the rule** (pid 1 is root). The real test, PR 2/3: a same-user process in another process group, after trying `setpgid` to join it, with and without `setsid` |
| `cp -c` of an inside file to a new inside name | allowed (clone inside the folder; the S17 test is for denied files) |
| `sh`, `ls`, `grep`, `sed`, `awk`, `sort`, `find`, `tar`, `perl`, `python3`, `make`, `clang`, `swift` | ✓ run (after `/private/var/select` and the xcode_select link were allowed, with metadata for the ancestors) |
| `git --version` | runs; a real repo does not work (`.git` banned) |
| system `ruby -e` | ✗ fails: `Dir.glob` of an ancestor is refused. Accepted for the first release. |
| background `&` | runs; the group kill ends it (PR 3 test) |

First draft errors the probe found (kept as a lesson, not as a wish): the `/bin/sh` shim reads `/private/var/select`, and `python3` needs metadata of the ancestors of `/Library/Developer/CommandLineTools`. The prototype's mach list was a longer draft; Security cut it to five names (Approach 2). The final lists are settled by test in PR 2 and reviewed by Security.

**C. Homebrew tool trees (round 2; real `sandbox-exec`, `env -i`, HOME = a temp, a folder with `package.json` and an empty `node_modules`; 0 real Claude calls)**
| Case | Result |
|---|---|
| `/opt/homebrew/bin/node` (Cellar node 26.3.1) | broken on this Mac even outside any sandbox (missing `libsimdjson`); not Thoth's problem. `node@24` (`/opt/homebrew/opt/node@24/bin`) works. |
| `node -v` with the tool trees allowed by sub-directory | ✓ runs; **first try failed**: node reads `/opt/homebrew/etc/openssl@4/openssl.cnf` at start. Allowed as two literal files, not as `etc`. |
| `npm test`, `npm run hi`, `pnpm -v`, `pnpm run hi` | ✓ run, exit 0 |
| `npm install lodash` | ✗ network error, as wanted; nothing written outside the folder and the temp (the npm cache and logs are in the temp) |
| `ls /opt/homebrew/etc`, `cat /opt/homebrew/etc/cliproxyapi.conf`, `ls /opt/homebrew/var` | ✓ refused |
| write in `/opt/homebrew` | ✓ refused |
| `node` reading the real HOME | ✓ `EPERM` |
Sensitive names seen by listing only (no file was opened): `/opt/homebrew/etc/{cliproxyapi.conf, gnupg, mongod.conf, mosquitto}`, `/opt/homebrew/var/{mongodb, log, cache}`, `/opt/homebrew/Caskroom/git-credential-manager`, `/usr/local/bin/{git-credential-manager, docker-credential-osxkeychain, docker-credential-desktop}` (helpers that need the Keychain; the `mach-lookup` deny stops them, to confirm in PR 2), `/opt/homebrew/etc/*/cert.pem` (public CA lists). Hence the sub-directory list above instead of the whole tree.

**D. Not provable offline (PR 8, at most 3 real calls, owner's login, account dir untouched):** the CLI sends `can_use_tool` for the MCP tool under `--permission-mode default`; the shape of `tools/call` and `tool_use_id`; how the CLI treats a long result and `isError`; the gate with a real logged-in init; one real command that runs, one outside the folder that fails, one Stop.

## Security's answers (2026-12-15, review of #227 @ 52a49ac: PASS WITH CONDITIONS)
Accepted as designed: the SDK-MCP route and the gate by name `thoth` and source `sdk`; Thoth starting `sandbox-exec` per command; deny-default reads; the Homebrew sub-directory list (nothing in it needs a deny today; `etc`, `var`, `Caskroom`, `Library` and `.git` stay closed; the two literal `openssl.cnf` files are fine); `PR 6` in principle. The `/usr/local/bin` credential helpers need the Keychain (mach) or Docker's socket (`network*`) and fail; a test keeps that.
Conditions, all now in the story above: **M1** operation denies and a five-name mach list; **M2** `setsid`, no env sweep, survivor written down as residual; **M3** one shared whole-tree list for the judge and `command_profile`; **M4** `(deny file-write-create (vnode-type SYMLINK))`. Low: **L1** deny `/usr/local`, re-allow `bin` and `share` (also in `folder_profile`); **L2** argv readable, residual; **L3** disk watchdog and `RLIMIT_NPROC`; **L4** read-deny `.envrc` (owner's call). **Q4:** compare parsed arguments, one allow per call, `tools` capability only, other servers or methods an error, message size cap, re-judge `cwd` before spawn. **Q6:** the old hard-link residual is accepted again. Info for the owner: with no card, a prompt-injected Claude can overwrite files (`Edit`/`Write`) or delete them (`rm`), and `git` is not available in the folder to undo it; this is the same as Codex, accepted by the owner. Copy A now says "change or delete files" (Lead's decision).

## Acceptance criteria
- [ ] Every PR below is small and has its own tests; no test calls the real Claude or needs a login (a fake CLI script that speaks the SDK-MCP messages stands in).
- [ ] `command_profile` with real `sandbox-exec` and dummy programs: reads and writes inside the folder and the temp work; refused by the OS: network (`curl`, `socket`), `open`, `osascript` to another app, clipboard, Keychain, HOME, `~/.ssh`, `/private/tmp`, the account dir, the data dir, a path outside the folder, `..` and symlink escapes, `ln`, `kill` of another process, a firmlink path.
- [ ] Operation denies (M1): `defaults write` to another domain fails and its value is unchanged; `getaddrinfo("example.com")` fails; `launchctl submit` and `launchctl bootstrap gui/$UID <folder>/x.plist` start nothing; no mach name outside the five is reachable; `/usr/local/etc` and `/usr/local/var` are refused on a profile built for an Intel-layout path (test with a dummy tree).
- [ ] Signals (M2): a command started with `setsid` cannot `setpgid` into another group and cannot kill a same-user process that is in another group; it can still kill its own children (`sleep & kill $!` ends 143).
- [ ] Symlinks (M4): `ln -s` is refused in the folder and in the temp; plain files still work. A hard link (`ln`) is refused as before.
- [ ] The shared whole-tree list (M3): one list, used by `command_profile` and the PR 6 judge; a test fails if they differ; `Edit` of `.github/actions/x/action.yml`, `.github/dependabot.yml`, `.vscode/launch.json` and `.husky/pre-commit` opens the card, in any case and with `ſ`.
- [ ] `.envrc` (any case, with `ſ`-style folding as the other names) is unreadable and unwritable to commands and to the `Read`, `Glob` and `Grep` tools: one test in `command_profile`, one in `folder_profile`.
- [ ] The commands cannot go round the S17 card: writes to `.claude/**`, `.mcp.json`, `.codex/`, `.agents/`, banned names and `.env*` are refused (read too); `AGENTS.md`, `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.override.md`, `.envrc`, `.vscode/`, `.github/`, `.husky/` are not writable, in any case (`agents.MD`) and with `ſ`; renaming a protected parent does not work. One test each.
- [ ] Tool trees: `node`, `npm test`, `npm run`, `pnpm run` run in a folder that has `node_modules`; `npm install` fails with a network error and writes nothing outside the folder and the temp; `/opt/homebrew/etc`, `/opt/homebrew/var`, `/opt/homebrew/Caskroom`, anything under HOME (`~/.cargo`, `~/.bun`, `~/.npmrc`) and `/opt/anaconda3` are refused; no write in `/opt/homebrew` or `/usr/local`. The test skips (and says so) when a tool is not on the machine.
- [ ] `Edit` and `Write` of an ordinary file inside the folder are allowed with no card; the ask-every-time files still open the card (no "Allow for this chat"); protected names, the account dir and outside paths are denied with no card; text-only chats and Codex are unchanged.
- [ ] A case-sensitive volume, or a folder inside or above the data, account or `runtime/` dir, makes the profile builder fail (no weaker profile).
- [ ] The spawn keeps today's flags; a chat with commands on differs only in `sdkMcpServers` in `initialize`. The gate cuts the turn on: an extra or a missing tool, a second MCP server, a server not named `thoth`, a source that is not `sdk`, a plugin, an agent, a skill. A chat with commands off, and every text-only chat, keep today's gate.
- [ ] The judge denies an unknown MCP tool, a `cwd` outside the folder, a repeated or unknown `tool_use_id`, and `tools/call` arguments that differ from what was allowed (compared parsed; a duplicate key, an extra field and a changed string each refused); a call with no `tool_use_id` runs only when exactly one unused allow matches; an allow is used once; a method other than `initialize`, `tools/list`, `tools/call` and the initialized notification, a server not named `thoth` and an `mcp_message` over 64 KiB get an error; each answers correctly and none runs a command.
- [ ] The environment is the short list only; stdin is `/dev/null`; a fake shell prints its env and shows no `ANTHROPIC*`, proxy or inherited variable.
- [ ] Output: a command with more than 64 KiB streams deltas to the screen, cuts at the cap with `outputCut`, and Claude gets the head and tail text; more than 16 MiB kills it. Timeout kills it. Each ends the row correctly.
- [ ] Limits: the free-space watchdog kills a command that fills the disk under a test floor (a test volume or a mock), and `RLIMIT_NPROC` stops a small fork loop.
- [ ] Stop, quit, release and CLI exit kill the command's whole group (a `sleep` child and a `&` background job are gone after); the temp is deleted; three chats can run at once and a fourth is refused as today.
- [ ] The turn deadline does not fire while a command runs; it fires after.
- [ ] The row looks like Codex's (UX/UI checks Playwright shots at 1200 and 420 wide); a refused command shows `blockedWhy.command`; the empty-chat copy is A; text-only and Codex chats behave as before.
- [ ] Security passes the plan, then the profile PR, then the wiring PR, before each next one starts.

## Out of scope
- Network for commands (option B stays refused).
- Reading or writing outside the folder; "outside with a card".
- Interactive commands, daemons that outlive the call, `git` in the folder, installing packages, tools under HOME.
- Built-in `Bash`, other MCP servers, plugins, hooks.
- Changing Codex folder chats or Codex's own sandbox.
- The next Claude parity items: Thinking slider and model picker, steer and queue, `/compact`, memory, MCP.

## Tasks
Small PRs, in this order. Each stops for review before the next starts.
- [ ] **PR 1 · this docs PR.** Story, probe, decision row. Acceptance: Security passes the plan.
- [x] **PR 2 · `command_profile`** (done, in review) in `runtime/sandbox.rs`. Not wired. Acceptance: the profile criteria above (M1, M3 shared list, M4, L1), with real `sandbox-exec`; the mach allow-list (five names) checked by test, a name added only with a test that needs it; `/usr/local` deny also in `folder_profile`; try a `sysctl-read` rule for L2; `.envrc` read-deny in both profiles (decided).
- [x] **PR 3 · command runner** (done, in review) (`runtime/command.rs`). Not wired. Spawn with the clean env, `/dev/null` stdin, per-command temp, limits (time, output, file size), `setsid`, streaming reader, end of the group, free-space watchdog and `RLIMIT_NPROC`. Acceptance: the env, output, timeout, signal (M2) and group-kill criteria with fake programs.
- [x] **PR 4a · SDK MCP server in the turn loop** (#230). `sdkMcpServers` in `initialize`, `mcp_message` replies (`initialize`, `tools/list`, `tools/call`), the new gate, the judge, allow, parsed argument match, answers, `tools` capability only. Behind a per-chat mode that is off. Acceptance: the spawn, gate and judge criteria with a fake CLI.
- [x] **PR 4b + PR 5 · activity, Stop, time budget** (#231, merged; the build flag came after it as its own small PR; the part of PR 5 that is code). The `command` activity of a Claude command (started, output as it comes, end), a declined row with `blockedWhy.command`, the turn's 30-minute command budget, a call that arrives during a Stop is not run, and the Cargo feature `s21-commands` (off by default; see "Build flag" below). Copy A is **not** in this PR: it is right only for a chat whose mode is on, so it rides with the default flip (PR 7).
- [x] _(the rest of)_ **PR 5 · activity and Stop** (done in PR 5/7, with the why codes `command_time`, `command_disk`, `command_failed`). `Activity` events, `blockedWhy.command`, Stop and quit through `groups.rs`, deadline stands still. Acceptance: the Stop, quit, deadline and 3-chat criteria.
- [x] **PR 6 · `Edit`/`Write` inside the folder stop asking** (`Judge::verdict` in `runtime/folder_paths.rs` and the allow path in `engine/claude`). Independent of the command PRs; may go first. Uses the shared whole-tree list from PR 2 (M3); needs M4's symlink deny in the command profile before it ships. Acceptance: the card and judge criteria above, one test per case (ordinary file, new file, each ask-every-time file in any case and with `ſ`, protected name, outside, account); Security reviews it separately. Done: `Verdict::Allow` (no card) for an ordinary file, **only in a build with the Cargo feature `s21-commands`** (`Judge::new(.., free_edits)`; every other build keeps today's card for every write, so the empty-chat line is unchanged until the default flip in PR 8, which also lands copy A). The one list lives in `workspace/guard.rs` (`PROTECTED_NAMES`, `PROTECTED_TREES`, `write_protected`), used by `command_profile`, the card (`asks_every_time`) and the judge, on the whole real path (a chat folder inside `.github` asks for every write). Names the card never grants (`.git`, `.codex`, `.agents`, `.aws`, `.env*`) and a file with more than one name (hard link) never reach `Allow`: they keep the card. A write that arrives after a Stop is denied.
- [x] **PR 7 · copy A and images** (PR 5/7: copy A is asked of the build through the Tauri command `claude_commands`, so the normal build keeps today's words; images in `Shared/team/agent-workspace/S21-claude-commands/pr5-7/`). No switch on screen and no new UI (owner: "like Codex"; Codex folder chats always run commands). Copy A (UX/UI wording), the `claude-saved.test.tsx:450` update, Playwright images at 1200 and 420 wide. Copy A shows only when the mode is on, so it ships together with the default flip (PR 8).
- [ ] **PR 8 · live check, then the default flip.** Build Thoth.app from main with `--features s21-commands` in a worktree (not the owner's checkout), with a sample-data test folder; at most 3 real Claude calls (FLOW rule 9) covering Security's four checks, one command that runs, a failing `curl` (no network), a Stop during a long command, one `Edit` with no card (if PR 6 is in) and `npm test`; screenshots into `~/OpenBot/Shared/team/agent-workspace/S21-claude-commands/real-app/`. After the owner approves the screenshots, this PR makes the mode on by default for Claude folder chats and removes the feature flag. The test build is deleted afterwards; the owner's open Thoth is not touched; if Claude shows signed out, stop and tell the Lead.

## Build flag (decided 2026-12-16)
- The per-chat commands mode stays an internal Rust flag (`ClaudeSession::set_commands`); there is no switch on screen and no environment variable.
- A test build gets it with the Cargo feature `s21-commands`, off by default: `cargo build --features s21-commands` (or `cargo tauri build -- --features s21-commands`). Then a Claude folder chat starts with commands on. A build without it can never turn commands on, and another app cannot set a build-time flag.
- Rule 9 is not needed to merge PR 4a or 4b (nothing changes for the user while the mode is off); the real-app evidence comes with PR 8.

## To confirm on the real CLI (rule 9 run, inside the 3 calls; Security's info notes on #230)
Nothing in the offline fake can show these; the real run reads them from the log of the CLI's messages and says so in the PR:
1. Does `tool_use_id` arrive in the `tools/call` message (the request's own field, or `_meta`)? The app accepts either, and a call with none runs only when exactly one allow matches.
2. How does the CLI treat an allow that carries nothing else (`{"behavior":"allow"}`), the way the app answers: does it run the tool, and does the call come at once?
3. Is `mcp_servers` in `system/init` as the gate expects (`thoth`, source `sdk`, connected)?
4. Is `notifications/initialized` sent after the handshake, and before or after `system/init`?

## Numbers
| Measure | Value | Source |
|---|---|---|
| Runtime | 0.3.309 ("2.1.309 (Claude Code)"), SHA-256 equals the manifest | `--version`, manifest |
| SDK MCP server accepted offline | yes: init lists `mcp__thoth__run_command`, server `thoth` source `sdk` | Probe A |
| Prototype profile cases | 33 run, key denials held (Probe B) | Probe B |
| Nested `sandbox-exec` | fails (`sandbox_apply: Operation not permitted`) | S17 probe |
| Homebrew probe | `npm test`, `npm run`, `pnpm run` ✓; `npm install` ✗ (no network); `etc`, `var`, HOME ✓ refused | Probe C |
| Real Claude calls made | 0 | this story |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | PASS WITH CONDITIONS (M1–M4, L1–L4; all in the story); re-check of the doc diff requested | 52a49ac | `sec227-52a49ac.md` |
| UX/UI | input already in (row reuse, `blockedWhy.command`, copy A, card-gated files) | — | — |

## Log
- 2026-12-15: created (draft) on the Lead's request after the owner chose commands as number 1 of the Claude parity list; offline probe of the SDK MCP route and of a prototype command profile; no app code, no real Claude call.
- 2026-12-15 (round 2): owner decisions in. Commands may read and run the tool trees under `/opt/homebrew` and `/usr/local` (read-only; sub-directory list, not the whole tree, after a probe found `cliproxyapi.conf` and others in `etc`); node/npm/pnpm probe with real `sandbox-exec`. `Edit`/`Write` inside the folder stop asking (new PR 6). Two rows added to `docs/decisions.md`.
- 2026-12-15 (round 3): Security PASS WITH CONDITIONS on 52a49ac. M1 (operation denies, five-name mach list), M2 (`setsid`; env sweep dropped; survivor accepted as residual), M3 (one shared whole-tree list), M4 (no new symlinks), L1–L4 and the Q4 argument-match rules are in the story. `.envrc` read-deny is decided (Lead) and copy A says "change or delete".
- 2026-12-16: Security PASS on round 3 (#227 @ 1ead066) with N1–N3 (N1 residual and N3 line reference are in; N2 `.envrc` read tests are in PR 2). PR 2 · `command_profile` written: five-name mach list, `/usr/local` deny in both profiles, `.envrc` read-deny in both, the shared write-protected list (`PROTECTED_NAMES`, `PROTECTED_TREES`, `write_protected`), `(deny file-write-create (vnode-type SYMLINK))`. L2: four `sysctl-read` variants tried, none stops `KERN_PROCARGS2`: residual. 0 real Claude calls.
- 2026-12-16: PR 2 merged (#228, Security PASS, Tester PASS). PR 3 · command runner written (`runtime/command.rs`, not wired): clean environment, `/dev/null` stdin, private per-command temp (deleted after every run, swept at startup), `setsid`, `RLIMIT_CORE` 0, `RLIMIT_FSIZE` 1 GiB, `RLIMIT_NPROC` = the user's process count + 512 (counted with a real `proc_listpids` buffer: the estimate without one is half too high), one pipe for stdout and stderr read while the command runs, 8 KiB head + 24 KiB tail for Claude, 16 MiB output limit, free-space watchdog (default floor **2 GiB** free, Lead's ruling, not the team's 25 GB build rule: this Mac often has 24-28 GB free), group ended after every end. Security L-b (`.envrc` with any suffix) is in `folder_profile` and `command_profile`; L-a is a residual above. 0 real Claude calls.
- 2026-12-16 (PR 3, round 2, Security L1-L3 and M1): the read loop takes at most 1 MiB or 50 ms per pass, so stop, the clock, the 16 MiB limit and the disk floor are looked at every pass (before: several fast writers such as `yes & yes & ...` could keep the loop inside one read); the group is ended first and what is left in the pipe is read for 500 ms at most. The disk floor is checked once before the spawn (`not run: low disk space (N GiB free, M GiB needed)`) and every pass after it, on the folder's volume and on the temp's. `RLIMIT_NPROC` fails closed: an unknown process count means the command does not run. The floor is 2 GiB (Lead). Residual L3 above. 0 real Claude calls.
- 2026-12-16: PR 4a (#230): the SDK MCP server `thoth` and its `run_command` tool in a Claude folder chat, behind a per-chat mode that is off. PR 4b written (stacked on #230): the command is a `command` activity row like Codex's (the command itself as the label, the output as it comes with half characters joined, `completed` + exit code, or `failed` with none when Thoth ended it); a command Thoth refuses is `declined` + `blockedWhy.command`; the activity reaches the screen even after a Stop; a total of 30 minutes of command time per turn (Security L1); a call that arrives while a Stop is going on is not run. 0 real Claude calls.
- 2026-12-16: Lead decided the rest of S21: no switch on screen; the mode stays an internal flag; the Cargo feature `s21-commands` (off by default) lets a test build run commands; PR 7 shrinks to copy A, the `claude-saved.test.tsx:450` update and images; PR 8 is the real-app run and then the default flip; PR 6 goes next, in parallel. The feature is added to PR 4b.
- 2026-12-17: PR 6 written: with the build gate on (`s21-commands`), `Edit`/`Write` of an ordinary file inside the folder need no card in a Claude folder chat; with it off nothing changes. The ask-every-time files (the whole of `.vscode/`, `.github/`, `.husky/`, judged on the whole real path) and the names the card never grants (`.git`, `.codex`, `.agents`, `.aws`, `.env*`) keep the card. Security L1 (no write after a Stop) and L2 (whole path), Tester F1 (banned names) folded in. The CI step `cargo check --features s21-commands` goes into the next PR.
- 2026-12-17: #233 follow-up: `.envrc` with any suffix (`.envrc.local`) keeps the card in the judge too (Tester F1 / Security I1 on #233; it was only the exact name `.envrc`).
- 2026-12-17: PR 5/7 written: CI also runs `cargo check --features s21-commands` (Security I1); declined rows say why in three more codes (the turn's 30 minutes, the disk under 2 GB, a command that could not start; UX/UI wording); the last command of a turn is limited to what is left of the 30 minutes (Security I1 of #231); a half character at the end of the output is shown as U+FFFD; tests for the 256 KiB stream cap (Q8), the not-run row (Q10) and a `.envrc*` directory (Tester's survivor on #234); copy A and the "can't run commands" words are picked by the build (`claude_commands`), images at 1200 and 420.
