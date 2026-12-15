# S21: Claude runs commands in folder chats

Status: draft (plan, round 2) · Owner: Engineering Lead · PR: — · Plan step: after S17 PR 7 ("Next release · commands (option A)")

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
   │ 2. tools/call: arguments must equal what was allowed, byte for byte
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

**Approval in the CLI.** `--permission-mode default` should send `can_use_tool` for an MCP tool (confirm live, PR 7). Thoth's judge then: unknown MCP tool or server → deny; `cwd` outside the folder or not a real folder → deny with the "declined" row; otherwise `{behavior:"allow"}` with no `updatedInput` (as S17 §5), and remembers the `tool_use_id` with the exact input. At `tools/call`, Thoth runs the command only if the arguments equal what was allowed, byte for byte; a `tools/call` with no allowed `tool_use_id`, a second call for the same id, or different arguments is refused. If the live check shows the CLI never asks, Thoth applies the same checks at `tools/call` alone (the profile and the gate are the wall either way).

### 2. The command sandbox (answer to question 2)
`command_profile(folder, command_tmp)` goes in `runtime/sandbox.rs`, beside `folder_profile`, and is built from the same pieces. Thoth runs `sandbox-exec -p <profile> /bin/sh -c <command>` (the command is one argv element, never spliced into a string).

| Part | Rule |
|---|---|
| Base | `(allow default)` then denies (as `profile`), so the shell and ordinary tools run |
| Network | `(deny network*)` |
| Outside world | `(deny lsopen)`, `(deny appleevent-send)`, `(deny mach-lookup)` then an allow-list of the few names tools need (logging, notifications, preferences). The list is found by test in PR 2 and reviewed by Security. Candidates tried in the probe: `com.apple.system.logger`, `com.apple.system.notification_center`, `com.apple.distributed_notifications@1v3`, `com.apple.cfprefsd.daemon`, `com.apple.cfprefsd.agent`, `com.apple.logd`, `com.apple.logd.events`, `com.apple.diagnosticd`, `com.apple.xpc.launchd.domain.pid` |
| Write | `(deny file-write*)`, then allow only the folder, the per-command temp and `/dev/null`, `/dev/zero`, `/dev/random`, `/dev/urandom`, `/dev/dtracehelper` |
| Read | deny-default, then allow `SYSTEM_READ` (`/System`, `/usr`, `/bin`, `/sbin`, `/private/etc`, `/private/var/db/timezone`, the `/dev` files), plus `/Library/Developer/CommandLineTools`, `/private/var/select` and `/private/var/db/xcode_select_link` (the `/bin/sh`, `python3`, `git`, `make` shims need them; found in the probe), the folder and the temp, and the **tool trees** (owner, 2026-12-15, read-only, so node, npm and pnpm run): `/opt/homebrew/{bin,sbin,opt,Cellar,lib,share,include,Frameworks}` and `/usr/local/{bin,share}`, plus two files by literal path, `/opt/homebrew/etc/openssl@3/openssl.cnf` and `openssl@4/openssl.cnf` (node reads one at start; probe C). Ancestors of the folder, the temp, the system paths and the tool trees get **metadata only**. HOME, other users, `/Volumes/*`, `/private/tmp`, `/Library/Keychains`, the account dir, the data dir and `runtime/` are unreadable. `~/.cargo`, `~/.bun`, `/opt/anaconda3` and anything under HOME stay unreadable in this release. |
| Not readable inside `/opt/homebrew` | `etc` (except the two `openssl.cnf` files), `var`, `Caskroom`, `Library`, `.git` and the files at its top. Found on this Mac by name only: `etc/cliproxyapi.conf`, `etc/gnupg`, `etc/mongod.conf`, `etc/mosquitto`, `var/mongodb`, `var/log`, `var/cache`, `Caskroom/git-credential-manager`. A tool tree is allowed by a short list of sub-directories, not by `/opt/homebrew` as a whole, so a config or a data file added there later stays closed. Security checks the list (question 1). |
| Folder deny (read and write) | what `folder_profile` protects: `.claude/**`, `.mcp.json`, `.git`, `.codex`, `.agents`, `.aws`, `.env`, `.env.*`, `*.env` |
| Folder deny (write only; reads stay allowed) | the files the card asks about every time: `AGENTS.md`, `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.override.md`, `.envrc`, and the **whole trees** `.vscode/`, `.github/`, `.husky/`. Whole trees, so that renaming the parent cannot smuggle a file out and back in (`mv .github x`; the probe proves it). The same applies to the trees already denied. Without these, `echo > CLAUDE.md` would skip the S17 card. |
| Names | one regex per name, case-insensitive per letter, `ſ` (U+017F) counts as `s` (`agentſ.md`, `.agentſ`), exactly as `folder_profile` writes them. Case-sensitive volumes are refused (the existing `refuse_case_sensitive`, folder and every parent, plus the temp). |
| Links and signals | `(deny file-link)` (a hard link of a denied file fails: `ln`); `(deny signal (target others))` (no `kill` of other processes) |
| Folder checks | the same as `folder_profile` refuses: a folder inside or above the data dir, the account dir, the binary dir or `runtime/`. The profile builder returns an error, never a weaker profile. |

Probably residual (to say plainly, Security decides): a program that already holds a file open or a hard link made before the chat (S17's known residual); `python`/`perl` can still call any allowed syscall, which is why the wall is the profile and not a list of programs. An exec-deny list (`open`, `osascript`, `sudo`, `su`, `launchctl`, `security`, `ssh`) may be added as a second layer; it is not the wall.

**Environment.** Clean, from a short list: `PATH=/opt/homebrew/bin:/opt/homebrew/sbin:/usr/local/bin:/usr/bin:/bin:/usr/sbin:/sbin` (a folder missing on the Mac is left out; PR 3 may keep the order of the owner's own PATH inside these dirs), `HOME` and `TMPDIR` = the per-command temp, `LANG`, `TERM=dumb`, `THOTH_CMD=<id>` (marker). Nothing inherited: no `ANTHROPIC*`, no proxy, no `SSH_AUTH_SOCK`, no `NPM_TOKEN` or other token variable. stdin is `/dev/null`. `RLIMIT_CORE=0`; `RLIMIT_FSIZE` as a file-size cap.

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
- Copy for an empty folder chat (`emptyFolderClaude`, `web/src/copy/strings.ts:273`). The sandbox reads deny-default, so **copy A**: "Claude reads files and runs commands in ${name} without asking. Commands can change files there and have no network. Claude can’t use files outside the folder." The test at `claude-saved.test.tsx:450` changes with it. The current text ("…asks before every write. It can’t run commands…") is only right while commands are off; the app picks by the chat's mode. UX/UI owns the wording.
- **Decided by the owner (2026-12-15): `Edit` and `Write` stop asking inside the folder, like Codex.** A command could already write the same files freely, so the card no longer protected them. The card stays only for the ask-every-time files (`AGENTS.md`, `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.override.md`, `.envrc`, `.vscode/`, `.github/`, `.husky/`), which commands cannot write either, and protected names stay denied with no card. Own PR (PR 6), reviewed by Security separately. Copy A already says "without asking", so it fits.

### 4. Stop, quit, 3 chats, turn deadline (answer to question 4)
- **Process group.** Thoth starts the command with its own `setpgid`, and registers the pgid itself (no scan of children by parent pid). `end_groups` and `may_signal` from `groups.rs` do the ending: SIGTERM, then SIGKILL after 1 s; signal only a group that Thoth started under `command_profile`.
- **Stop** (the stop button): the turn loop polls `stop` and the reader every 25 ms while a command runs. Stop kills the command's group, answers the tool call `stopped: by the owner` (`isError`), sends `interrupt` to the CLI as today, and the row ends `failed` with no exit.
- **Quit / release / chat deleted:** all registered groups are killed, the temp is deleted, then the CLI ends. A chat that has begun a turn is not released silently (as today).
- **After the call ends** (any reason): Thoth kills any member left in the group. A process that cleared its environment and called `setsid` can survive; it stays inside the same sandbox, and a sweep by the `THOTH_CMD` marker (best effort) ends the others. Said plainly as residual.
- **Turn deadline.** It stands still while a command runs (like a card). The command has its own limit (`timeout_s`, at most 600 s). Total time is therefore bounded: one command at most 600 s, and the deadline restarts from where it was.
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
| `kill` of launchd (pid 1) | ✓ refused |
| `cp -c` of an inside file to a new inside name | allowed (clone inside the folder; the S17 test is for denied files) |
| `sh`, `ls`, `grep`, `sed`, `awk`, `sort`, `find`, `tar`, `perl`, `python3`, `make`, `clang`, `swift` | ✓ run (after `/private/var/select` and the xcode_select link were allowed, with metadata for the ancestors) |
| `git --version` | runs; a real repo does not work (`.git` banned) |
| system `ruby -e` | ✗ fails: `Dir.glob` of an ancestor is refused. Accepted for the first release. |
| background `&` | runs; the group kill ends it (PR 3 test) |

First draft errors the probe found (kept as a lesson, not as a wish): the `/bin/sh` shim reads `/private/var/select`, and `python3` needs metadata of the ancestors of `/Library/Developer/CommandLineTools`. The final mach allow-list and read list are settled by test in PR 2 and reviewed by Security.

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

## Questions for Security
1. Deny-default read (copy A) plus the owner's tool trees (read-only, by the sub-directory list in Approach 2, not all of `/opt/homebrew` and `/usr/local`). Is the list right? Is any sub-path to deny (a cache or a config with a token under `Cellar`, `opt`, `lib` or `share`; the credential helpers in `/usr/local/bin`)? Are the two literal `openssl.cnf` files fine?
2. The `mach-lookup` allow-list: found by test, then reviewed by you. Is an exec-deny list (`open`, `osascript`, `sudo`, `launchctl`, `security`, `ssh`) wanted as a second layer?
3. `(deny signal (target others))` and the `THOTH_CMD` sweep: enough for a command that daemonizes?
4. Is the SDK-MCP route (no new process or port, one server named `thoth`, gate by name and source) acceptable, and is "arguments equal what was allowed, byte for byte" the right match at `tools/call`?
5. Write-only protection of `AGENTS.md`, `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.override.md`, `.envrc`, `.vscode/`, `.github/`, `.husky/` (reads allowed): right, or read-deny too?
6. A hard link made before the chat is not visible to Rust: the same residual as S17 §4. Accepted again?
7. PR 6 (separate review): `Edit`/`Write` of ordinary files inside the folder are allowed with no card; the card stays for the ask-every-time files and protected names stay denied. The judge allows only a path that `tool_path_inside` puts inside the folder and that is not on the ask-every-time or protected lists. Right?

## Acceptance criteria
- [ ] Every PR below is small and has its own tests; no test calls the real Claude or needs a login (a fake CLI script that speaks the SDK-MCP messages stands in).
- [ ] `command_profile` with real `sandbox-exec` and dummy programs: reads and writes inside the folder and the temp work; refused by the OS: network (`curl`, `socket`), `open`, `osascript` to another app, clipboard, Keychain, HOME, `~/.ssh`, `/private/tmp`, the account dir, the data dir, a path outside the folder, `..` and symlink escapes, `ln`, `kill` of another process, a firmlink path.
- [ ] The commands cannot go round the S17 card: writes to `.claude/**`, `.mcp.json`, `.codex/`, `.agents/`, banned names and `.env*` are refused (read too); `AGENTS.md`, `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.override.md`, `.envrc`, `.vscode/`, `.github/`, `.husky/` are not writable, in any case (`agents.MD`) and with `ſ`; renaming a protected parent does not work. One test each.
- [ ] Tool trees: `node`, `npm test`, `npm run`, `pnpm run` run in a folder that has `node_modules`; `npm install` fails with a network error and writes nothing outside the folder and the temp; `/opt/homebrew/etc`, `/opt/homebrew/var`, `/opt/homebrew/Caskroom`, anything under HOME (`~/.cargo`, `~/.bun`, `~/.npmrc`) and `/opt/anaconda3` are refused; no write in `/opt/homebrew` or `/usr/local`. The test skips (and says so) when a tool is not on the machine.
- [ ] `Edit` and `Write` of an ordinary file inside the folder are allowed with no card; the ask-every-time files still open the card (no "Allow for this chat"); protected names, the account dir and outside paths are denied with no card; text-only chats and Codex are unchanged.
- [ ] A case-sensitive volume, or a folder inside or above the data, account or `runtime/` dir, makes the profile builder fail (no weaker profile).
- [ ] The spawn keeps today's flags; a chat with commands on differs only in `sdkMcpServers` in `initialize`. The gate cuts the turn on: an extra or a missing tool, a second MCP server, a server not named `thoth`, a source that is not `sdk`, a plugin, an agent, a skill. A chat with commands off, and every text-only chat, keep today's gate.
- [ ] The judge denies an unknown MCP tool, a `cwd` outside the folder, a repeated or unknown `tool_use_id`, and `tools/call` arguments that differ from what was allowed; each answers correctly and none runs a command.
- [ ] The environment is the short list only; stdin is `/dev/null`; a fake shell prints its env and shows no `ANTHROPIC*`, proxy or inherited variable.
- [ ] Output: a command with more than 64 KiB streams deltas to the screen, cuts at the cap with `outputCut`, and Claude gets the head and tail text; more than 16 MiB kills it. Timeout kills it. Each ends the row correctly.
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
- [ ] **PR 2 · `command_profile`** in `runtime/sandbox.rs`. Not wired. Acceptance: the profile criteria above, with real `sandbox-exec`; the `mach-lookup` allow-list found by test.
- [ ] **PR 3 · command runner** (`runtime/command.rs`). Not wired. Spawn with the clean env, `/dev/null` stdin, per-command temp, limits (time, output, file size), own process group, streaming reader, end and sweep. Acceptance: the env, output, timeout and group-kill criteria with fake programs.
- [ ] **PR 4 · SDK MCP server in the turn loop.** `sdkMcpServers` in `initialize`, `mcp_message` replies (`initialize`, `tools/list`, `tools/call`), the new gate, the judge, allow, argument match, answers. Behind a per-chat mode that is off. Acceptance: the spawn, gate and judge criteria with a fake CLI.
- [ ] **PR 5 · activity and Stop.** `Activity` events, `blockedWhy.command`, Stop and quit through `groups.rs`, deadline stands still. Acceptance: the Stop, quit, deadline and 3-chat criteria.
- [ ] **PR 6 · `Edit`/`Write` inside the folder stop asking** (`Judge::verdict` in `runtime/folder_paths.rs` and the allow path in `engine/claude`). Independent of the command PRs; may go first. Acceptance: the card and judge criteria above, one test per case (ordinary file, new file, each ask-every-time file in any case and with `ſ`, protected name, outside, account); Security reviews it separately.
- [ ] **PR 7 · screen and copy.** Mode switch for the owner, row reuse, copy A, `claude-saved.test.tsx:450` (UX/UI). Acceptance: Playwright at 1200 and 420 wide, images in the PR.
- [ ] **PR 8 · live check by the owner** (needs a login): at most 3 real Claude calls (FLOW rule 9) for the items under "D", plus one `Edit` with no card and one `npm test`. The mode ships on after it.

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
| Security | plan review requested (round 1); round 2 with the owner's decisions requested | — | — |
| UX/UI | input already in (row reuse, `blockedWhy.command`, copy A, card-gated files) | — | — |

## Log
- 2026-12-15: created (draft) on the Lead's request after the owner chose commands as number 1 of the Claude parity list; offline probe of the SDK MCP route and of a prototype command profile; no app code, no real Claude call.
- 2026-12-15 (round 2): owner decisions in. Commands may read and run the tool trees under `/opt/homebrew` and `/usr/local` (read-only; sub-directory list, not the whole tree, after a probe found `cliproxyapi.conf` and others in `etc`); node/npm/pnpm probe with real `sandbox-exec`. `Edit`/`Write` inside the folder stop asking (new PR 6). Two rows added to `docs/decisions.md`.
