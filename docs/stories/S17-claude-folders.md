# S17: Claude works in a folder you pick

Status: draft (round 2) · Owner: Engineering Lead · PR: — · Plan step: after 15 (S15 "folder chats come later, after Security")

## Goal
The owner picks a folder for a Claude chat, and Claude can read and edit files in it and run commands in it on its own, the way Codex does in S10. Commands have no network. Anything outside the folder needs the owner's Allow, on the same Allow / Decline card as Codex.

This story is the plan. Security blocked the first version (2026-12-10, B1–B3 in #150); this version covers them and the answers to the 7 questions. PR 2 (`folder_profile`, not wired to any chat) may be built now; no PR that starts Claude with tools is merged before Security reviews it (S15: folder chats "only after Security verifies process confinement, path restrictions and approval parity").

## Owner decision (2026-12-10)
The first release is **files only**: `Read`, `Edit`, `Write`, `Glob`, `Grep`, no `Bash`. Running commands with no network (option A below) is the next release.

## Where we start
- Claude chats are text-only. The runtime starts with `--tools ""`, an empty MCP config and no settings. The init gate cuts the turn if `system/init` lists any tool, MCP server, plugin or agent (decisions 2026-12-06/07).
- The runtime runs under a Seatbelt profile (`runtime/sandbox.rs`): no file writes outside the account dir, no read or write of HOME, the app data folder or `HOME_DENY`, exec only of the pinned binary. Network is open, because the CLI needs the API.
- Saved Claude chats open under a fixed read-only cwd. One process per session, at most 3, idle close.
- Codex folder chats (S10) already have the rules to reuse: folder checks in Rust, path filter, "Allow for this chat" kept by the app, 300 s card timeout, decline on Esc, release, quit or Stop.

## Approach (Security's conditions in)

```
 Thoth (Rust)
   │ folder check (S10 rules 3, 4) → realpath, no symlink, one provider per realpath
   │ folder_profile(realpath, account dir, process temp)   ← read deny-default
   ▼
 sandbox-exec -p <profile> claude  (clean env, --setting-sources "" , --settings <Thoth's>, --strict-mcp-config,
   │                                --tools "Read,Edit,Write,Glob,Grep", --permission-mode default,
   │                                --permission-prompts host --permission-prompt-tool stdio)
   │ stream-json  ◄──── control_request can_use_tool ────►  approval card (existing)
   ▼
 init gate: tools == allowed set, permissionMode, cwd, model, no MCP/plugin/agent/skill/command, no odd URL
```

Seatbelt is the wall. The card and the CLI's own rules are the second layer. A bug or a "never asks" in the CLI must not widen access.

### 1. Spawn (B1: the folder's own settings must not steer the CLI)
A cloned repo can carry `.claude/settings*.json`, `.mcp.json`, `.claude/{commands,agents,skills}`, `CLAUDE.md`, hooks, `apiKeyHelper` and `env.ANTHROPIC_BASE_URL`. The CLI reads them when its cwd is the folder. So:
- `--setting-sources ""` (no user, project or local) and `--settings` with a file or JSON that Rust builds. Nothing else configures the CLI.
- `--strict-mcp-config` with an empty `--mcp-config`.
- `--permission-mode default`, written out. Never `acceptEdits`, `auto`, `dontAsk`, `bypassPermissions` or `plan`.
- No `--allowedTools`, no `--add-dir`. `--restricted` and `--safe-mode` are not a security measure until proven.
- A clean environment, built from a short list. No `ANTHROPIC_BASE_URL`, `ANTHROPIC_API_KEY`, `*_PROXY` and nothing else inherited. Credentials by env instead of a file for folder chats are to be studied (PR 7).
- Seatbelt denies **write** to `<folder>/.claude/**` and `<folder>/.mcp.json` at any depth (and also `.codex/`, `.agents/`, which are fully denied). Deny read of them is proposed too and left to Security.
- Editing `AGENTS.md` or `CLAUDE.md` in the folder always shows the card, even inside the folder, because it is a prompt channel to other agents.

### 2. Tools
`--tools "Read,Edit,Write,Glob,Grep"`. Off: `Bash` (next release), web fetch and search, MCP, plugins, agents, hooks, memory, notebook, task and todo tools. MCP servers come in a later story.
- If `Grep` or `Glob` start ripgrep as another process, it must not run from a writable directory: use a pinned, checked copy outside the writable area, or an in-process one. PR 4 finds out which.

### 3. Init gate (new, by chat mode, chosen in Rust)
`system/init` in a folder chat must show exactly the allowed tools (as a set) and: `permissionMode` equal to the expected one, `cwd` equal to the folder's realpath, `model` in the allow-list, no MCP server, plugin, agent, skill or slash command from the project, and no odd URL or `apiKeySource`. Anything else cuts the turn. A text-only chat keeps the empty gate.

### 4. Seatbelt per folder chat (B3, B2)
- **Read is deny-default**, then allow: `/System`, `/usr`, `/bin`, `/sbin`, `/private/etc`, `/private/var/db/timezone`, the few `/dev` files needed, the pinned binary, the account dir, the process temp, and the folder. Parents get metadata only. So `/Users/Shared`, other users, `/Volumes/*`, `/private/var/folders`, `/private/tmp`, `/Library/Keychains` are unreadable.
- **Write** only in the account dir and the folder.
- After the folder allow, deny again (last rule wins): HOME, data, `HOME_DENY`; inside the folder `.git`, `.codex`, `.agents`, `.aws`, `.env`, `.env.*`, `*.env` (case-insensitive, `ſ`), and write to `.claude/**` and `.mcp.json`.
- The folder must not be inside or above the data dir, the account dir, the binary dir or `runtime/` (the profile refuses to build).
- **Account dir (B2).** The tools run in the same process as the CLI, so Seatbelt cannot tell them apart. Four layers:
  1. Seatbelt: no write to `settings.json`, `settings.local.json`, `CLAUDE.md`, `.mcp.json`, `commands/`, `agents/`, `skills/`, `hooks/`, `plugins/`.
  2. Thoth's `--settings` has `permissions.deny` for Read, Edit, Write, Glob and Grep on the account dir, the data dir and every `HOME_DENY` path.
  3. In `can_use_tool`, Thoth denies at once, with no card, any path in the account dir, the data dir or `HOME_DENY`.
  4. PR 7 proves with a real run that `Read <account>/.credentials.json` and `Edit <account>/settings.json` are refused.
- `(deny file-link)` everywhere (Seatbelt has no `file-link*`). Tests: `ln` and `cp -c` of a denied file into the folder fail. A hard link the user made before the chat cannot be seen by Rust (the CLI opens the file itself): a **known residual risk**.

### 5. Approval (`can_use_tool`, Security answer 7)
Thoth runs `--permission-prompts host` with `--permission-prompt-tool stdio`. Each ask is a `control_request` with `subtype: "can_use_tool"`. The card is not a wall: the CLI may never ask, and Seatbelt still holds.
- Allow → `{behavior:"allow"}` with **no** `updatedInput` and **no** `updatedPermissions`; `permission_suggestions` are ignored. "Allow for this chat" is kept by Thoth as an exact match, as in S10.
- Decline, Esc, release, quit, Stop, 300 s timeout → `{behavior:"deny", message}`; Stop adds `interrupt:true`.
- Unknown shape, missing field, a `tool_use_id` that matches no waiting request, a second request for the same `tool_use_id` → deny. One answer per `tool_use_id`.
- A sandbox network ask (`input.host`) → deny, always.
- Re-run the probe on every runtime bump (pinned binary SHA); the probe is a test that must pass before the runtime changes.

### 6. Path rules
- The folder: S10 `check_folder` (real directory, not a symlink, owned by the user, canonical incl. firmlinks, not `/` or `~`, not above or inside the deny list).
- A tool path: absolute against the folder, `..` resolved, then `realpath`; outside if the realpath is outside. A file not yet there is judged by its nearest existing parent. Names are compared as APFS does (case-insensitive, `ſ`).
- **Case-sensitive volumes are refused** (`pathconf(_PC_CASE_SENSITIVE)` not 0, or an error): there `proj` and `PROJ` are two folders, but Seatbelt matches a whole path without case. The folder **and every parent** are asked (a case twin can differ above a mount point), and so are the account dir and its parents. Both layers refuse: `tool_path_inside` gives `None` and `folder_profile` returns an error (Tester, #154; owner of Codex's `check_folder` decides separately). "Inside" is an exact compare of real paths.
- The Rust check is advisory (when to show a card or deny). It has the usual time-of-check gap; this is accepted because Seatbelt is the wall.
- Proposed, not blocking: always show the card, even inside the folder, for files that run by themselves: `.envrc`, `.vscode/{tasks,settings}.json`, `.github/workflows/**`, `.husky/**`, `.git*`.

### 7. Outside the folder
The first release **declines** it with "outside the folder" (a Seatbelt profile is fixed at spawn). **Gate for the later PR (Security, #154):** `realpath` keeps the `/System/Volumes/Data` prefix of a firmlink path, so `denied_at_once` misses it; strip the prefix (or add that form to `deny_list`) and add a test case before any "outside with a card" ships. A later PR (restart with a widened profile) is reviewed separately by Security: exact `literal` paths for files, read-only for Read, Glob and Grep, no write outside the folder, never HOME_DENY, data or account, and "Allow once" restarts again to take the grant back.

### 8. Commands (next release, option A only)
Option B (allow-list proxy) is rejected: commands read the account dir, and the API host becomes a way out (an attacker's API key can upload files). Option A: Thoth, which is not in a sandbox, starts `sandbox-exec` for each command, so nothing is nested. Conditions for that PR (Security reviews again):
- `(deny network*)`, `(deny lsopen)`, `(deny appleevent-send)` and a `mach-lookup` allow-list, so `open -a Terminal x.command` or `osascript` cannot run outside the sandbox, and the clipboard and Keychain stay out of reach.
- Write only in the folder, per-command temp outside any shared dir; no read of HOME (except the folder), the account dir or data.
- Clean env, stdin `/dev/null`, output size limit, timeout, kill the whole process group on Stop and quit.
- The init gate allows exactly one MCP tool of Thoth's, by name; built-in `Bash` stays off.

### 9. Claude and Codex in the same folder
Allowed once B1 is in: the Claude profile denies write to `.codex/`, `.agents/`, `.claude/`, `.mcp.json`, and edits of `AGENTS.md` and `CLAUDE.md` show the card. If that is not ready in the first release, one provider holds a folder per realpath (the app refuses the second).

## Probe of runtime 0.3.309 (offline, 2026-12-10)
Binary: the pinned one, SHA-256 equals the manifest. Run with an empty HOME, an empty config dir and an empty cwd. Only `--version` and `--help` were run, plus `strings` on the binary. Claude is not logged in on this machine and no model call was made.

| Fact | Evidence |
|---|---|
| Version "2.1.309 (Claude Code)" | `--version` |
| Flags exist: `--tools`, `--allowedTools`, `--disallowedTools`, `--permission-mode` (acceptEdits, auto, bypassPermissions, manual, dontAsk, plan), `--permission-prompts host\|none`, `--permission-prompt-tool <tool>` (also `stdio`), `--restricted`, `--add-dir`, `--safe-mode`, `--setting-sources`, `--settings`, `--strict-mcp-config`, `--session-id`, `--resume`, stream-json in and out | `--help` |
| `can_use_tool` request carries `tool_name`, `mcp_server?`, `title?`, `display_name`, `input`, `description?`, `tool_kind?`, `permission_suggestions`, `blocked_path`, `decision_reason`, `tool_use_id`, `matched_ask_rule`, `server_policy_ask_only` | strings in binary |
| Answer is `{behavior:"allow", updatedInput?, updatedPermissions?, toolUseID?, decisionClassification?}` or `{behavior:"deny", message, interrupt?, toolUseID?, decisionClassification?}` | strings in binary |
| Sandbox network asks arrive as `can_use_tool` too, with a synthetic tool name and `input.host` | strings in binary |
| CLI Bash sandbox: `sandbox.enabled` (default false), `autoAllowBashIfSandboxed` (default true), `allowUnsandboxedCommands`, per-call `dangerouslyDisableSandbox`, `filesystem.{allowWrite,denyWrite,allowRead,denyRead}`, `network.allowedDomains`; uses `/usr/bin/sandbox-exec` | strings in binary |
| `permissions.blockReadsOutsideWorkingDirectories` exists, with "ask" fallbacks for computed paths | strings in binary |
| **Nested `sandbox-exec` fails** on macOS 27.2.1: `sandbox-exec: sandbox_apply: Operation not permitted`, even when the outer profile is `(allow default)` plus `(allow process-exec*)`. The same inner profile run alone works (write allowed in folder, network closed) | `/usr/bin/sandbox-exec -f outer.sb /usr/bin/sandbox-exec -f inner.sb /bin/sh …`, dummy shell only, no Claude |

What this means: the CLI's `sandbox.enabled` Bash sandbox is **not** usable inside Thoth's Seatbelt. That is why commands need option A (Thoth starts `sandbox-exec` per command) and why the built-in Bash stays off (it also cannot start while exec is denied).

### Cannot be proven here (needs a login or a live run)
- A real `can_use_tool` round trip and the exact order of fields in the live stream.
- The tools list in `system/init` for `--tools "Read,Edit,Write,Glob,Grep"` (the gate compares against it).
- Whether `--permission-prompt-tool stdio` with `--permission-prompts host` works together in 0.3.309, and what `--restricted` does at run time.
- Whether `Grep` and `Glob` need to start another process (ripgrep) that `(deny process-exec*)` would block.
- Whether `initialize` answers without a login.
- Whether the control protocol stays the same on the next pinned version. It is not a public interface; every runtime bump needs this probe again.
- A run with the real account. Needs the owner to log in; this story does not log in for them.

## Security's answers (2026-12-10, review of #150 at 7889164)
| # | Question | Answer | Where |
|---|---|---|---|
| 1 | Commands without network | C first (no Bash), then A. B is refused | Owner decision, Approach 8 |
| 2 | One Seatbelt enough for the tools? | Yes, if reads are deny-default (B3) and the folder cannot overlap data, account, binary or `runtime/` | Approach 4, PR 2 |
| 3 | Hard links | `(deny file-link)`, tests with `ln` and `cp -c`; older links are residual risk | Approach 4, PR 2 |
| 4 | Outside the folder | Not in the first release | Approach 7 |
| 5 | What to deny in the account dir | Four layers (B2) | Approach 4 |
| 6 | Claude and Codex on one folder | Yes after B1, or one provider per realpath | Approach 9 |
| 7 | Rely on `can_use_tool` | Yes with conditions; the card is not the wall | Approach 5 |

Blocks: **B1** (High, folder settings steer the CLI), **B2** (High, tools reach the account dir), **B3** (Medium, reads were open outside HOME). Each is in Approach above.

## Acceptance criteria
- [ ] Every PR below is small, has its own tests, and no test calls the real Claude or needs a login (a fake CLI script stands in).
- [ ] A Claude chat with a folder can Read, Glob, Grep, Edit and Write inside the folder without a card, and cannot touch anything on the deny list or outside it. The profile test proves it with dummy binaries: reads and writes inside OK; outside, HOME, a `.ssh`-like path, app data, a symlink escape, a `..` escape, a firmlink path, `ln`, `cp -c`: all refused by the OS, not by Rust.
- [ ] Reads are deny-default: a test reads `/Users/Shared`, another path outside the folder and `/private/tmp` and is refused.
- [ ] The spawn has exactly the flags and the clean env of Approach 1; a test on the argument list fails when one is missing or extra. A folder with `.claude/settings.json` (`defaultMode: bypassPermissions`, `env.ANTHROPIC_BASE_URL`), `.mcp.json` and `CLAUDE.md` changes nothing (fake CLI asserts it was not given them).
- [ ] The init gate for a folder chat accepts exactly the allowed tools and cuts the turn on one extra, one missing, a wrong `permissionMode`, `cwd` or `model`, an MCP server, plugin, agent, skill, slash command or odd URL. A text-only chat still cuts on any tool.
- [ ] A path in the account dir, the data dir or `HOME_DENY` is denied at once with no card.
- [ ] An outside path is declined with "outside the folder" (first release). The card (Allow, Decline, Esc, 300 s, "Allow for this chat") works for the asks that remain, and Decline, timeout, Stop and quit all answer `deny`.
- [ ] The folder shown for a Claude chat comes from the app's own record (S10 rule 2), not from the CLI's history. A second provider on the same realpath is refused unless B1 is in.
- [ ] A text-only Claude chat and every Codex chat behave as before (existing tests stay green).
- [ ] Security reviews the profile and the approval mapping before the first PR that spawns Claude with tools.

## Out of scope
- `Bash` and any command running (next release, Approach 8).
- Going outside the folder with an Allow (a later PR, own review).
- MCP servers, plugins, hooks, web search or fetch, image or computer tools in Claude chats.
- Letting the CLI keep its own permission rules (`updatedPermissions`).
- Logging in for the owner, or any real Claude call in tests.
- Other providers; ACP; a change to Codex folder chats.

## Tasks
Small PRs, in this order. Each stops for review before the next starts.
- [x] **PR 1 · this docs PR (#150).** Story, probe, Security's conditions, owner decision. Acceptance: Security re-checks round 2; decisions are in `docs/decisions.md`.
- [x] **PR 2 · `folder_profile`** in `runtime/sandbox.rs` (#151). Not wired. Acceptance: deny-default reads; writes only account and folder; banned names (case, `ſ`, `.env*`) refused; `.claude/**` and `.mcp.json` not writable; account settings not writable; `file-link` denied; `ln`, `cp -c`, `..`, symlink and firmlink cases refused; unsafe folders make the profile fail; text-only profile unchanged; tests use real `sandbox-exec` with dummy binaries.
- [x] **PR 3 · path rules** (`runtime/folder_paths.rs`, not wired; the folder comes from `check_folder`). Add `tool_path_inside(folder, path)` for `..`, symlink, realpath, not-yet-existing file, case and firmlink; and `denied_at_once(path)` for account, data, `HOME_DENY`. Acceptance: table test of at least 25 cases; a test that "inside" is never returned for a path whose realpath is outside.
- [x] **PR 4 · read-only folder chat.** Spawn flags and clean env of Approach 1, `--tools "Read,Glob,Grep"`, folder cwd, `folder_profile`, new init gate, folder record kept by the app, one provider per realpath. A fake CLI script drives the tests. Acceptance: the spawn and gate criteria above; the chat cannot start if the folder check or the profile build fails; says how `Grep`/`Glob` start ripgrep, if they do.
  - Done in PR 4: `chat_new` with `engine: "claude"` and a `folder` (the screen comes in PR 6; `last` stays refused). The folder goes through `Guard::folder` (S10 rule 3) and the real path it gives is the one the process, the profile and the record get; each send runs rule 3 again and refuses a folder that is not the same real path. The record is the chat index (`Entry::claude_folder`), written at the first send like every Claude chat; Codex lists, opens and removes never see it (`FolderRecord` reads Codex entries only). One provider per realpath: Claude is refused a folder Codex holds, Codex a folder Claude holds (`folder_in_use`), before any process starts. The tool requests (`can_use_tool`) are all answered `deny`: protected place ("protected", no card), outside ("outside the folder"), other tool, and anything inside (no approval yet). The profile also denies writes in the folder (reads only until PR 5). `refuse_case_sensitive` also looks at the pinned binary and its parents.
  - **How `Grep` and `Glob` start ripgrep** (read from the pinned binary 0.3.309, to confirm live in PR 7): the embedded ripgrep, by re-running the pinned binary itself (`process.execPath`, `--no-config`, `argv0 rg`). It runs from the read-only, hash-checked `runtime/<sha>/` and never from a writable directory. The profile has `(deny process-exec*)` and allows only the pinned binary's literal path; the embedded ripgrep starts because it is that same pinned binary, so no other program can start. A system `rg` is used only if `USE_BUILTIN_RIPGREP` is set (the clean env clears it) or the embedded one fails (the PATH holds only the helper directory). No copy is needed.
  - For PR 7: `permissionMode` in `system/init` is assumed to be `default` for `--permission-mode default` (the gate fails closed if the real CLI says another word); `apiKeySource` must be absent, `none` or `oauth`; `skills` absent or empty.
  - Not in PR 4 (PR 6): list and reopen of saved Claude folder chats after a restart; the screen.
- [x] **PR 5 · approvals and writes.** `can_use_tool` parsed in `protocol.rs` with the conditions of Approach 5, mapped to the existing card; `Edit` and `Write` inside the folder; `AGENTS.md`/`CLAUDE.md` always ask. Acceptance: Allow, Decline, Esc, timeout, Stop, quit, unknown shape, wrong or repeated `tool_use_id`, network ask, account path, deny-list path: one test each, all answer correctly.
  - Done in PR 5: `--tools "Read,Edit,Write,Glob,Grep"` (the init gate wants exactly these five); no `Bash`, nothing outside the folder. The Seatbelt folder rule is writable again, still denying `.claude/**`, `.mcp.json` and the banned names; the judge also refuses them with no card. `Judge::verdict` (`runtime/folder_paths.rs`) settles each `can_use_tool`: a network ask or an unknown tool is denied; a protected path (account, data, `HOME_DENY`, the profile's own denies) is denied at once with no card (`denied_at_once` runs before `tool_path_inside`); a path outside the folder is denied; a read inside is denied (the CLI does not ask for one); an `Edit` or `Write` of one file inside the folder opens a card. The card is the S10 one (`Request::Permissions`, one `Write` path, sent as `chat://approval`, answered by `chat_approve`, 300 s, Stop, release and quit decline it). Allow is `{"behavior":"allow"}` and nothing else, and only if the judge still names the same file when the answer comes; anything else is `deny` (Stop adds `interrupt:true`). One answer per `tool_use_id`; a missing or repeated id is denied. The turn deadline stands still while a card waits. "Allow for this chat" is kept as in S10, except for `AGENTS.md`, `CLAUDE.md`, `CLAUDE.local.md` and `AGENTS.override.md` (any case): they ask every time, and so do `.envrc`, `.vscode/tasks.json`, `.github/workflows/**` and `.husky/**` (files that run on their own). Names are compared as macOS does (no case, `ſ` is `s`), in the app layer too.
  - Creation lock (Security note 1 on #155): a new Claude folder chat and a new Codex folder chat take one shared lock (`Chats::folder_create`) for the provider check, the process start and the keep, so two creations in one folder cannot both pass the check. A test holds a Claude start open and shows that Codex waits, then is refused.
  - Fails closed, to know: the card path goes through S10's `Guard`, which only grants a file whose parent folder already exists, so a write into a subfolder that does not exist yet is denied (the model can try again after the folder is there). The firmlink gate (`/System/Volumes/Data` is not stripped in `denied_at_once`) stays for the later "outside with a card" PR. Whether the real CLI accepts `allow` without `updatedInput` is a PR 7 check.
- [x] **PR 6 · screens.** Folder chip and step lines for Claude chats, same as S10 (UX/UI). Acceptance: Playwright at 1200 and 420 wide, images in the PR.
- Done in PR 6: Claude takes a folder. An empty chat (new, or a Codex folder chat with no message) becomes a Claude chat in the picked folder in one call (`chat_new` with `engine: "claude"`, `folder`, `replace`), so the empty chat never holds the folder. The model picker has no folder lock; the folder notice reads like Codex's. Refusals are said under the chip in Claude's words: case-sensitive disk (`why: case_sensitive`, refused before any process), folder Codex holds (`folder_in_use`). The Claude card shows what the judge checked (`Shown` from the same `Edit`/`Write` input, `shown_of`); a request that does not say what it writes is denied. Write: the content. Edit: old text with `- `, new text with `+ `, `replace_all` in the label. Each text is cut at 200 lines or 16 KiB with a visible line saying how much was left out. Files asked every time have no "Allow for this chat" and say why. Saved Claude folder chats are listed (index row plus session file in `projects/<encoded folder>`), reopen after a restart (text only), and can be archived or deleted; delete removes the session file too, which frees the folder for Codex.
- [ ] **PR 7 · live check by the owner** (needs a login). One real run of the items under "Cannot be proven here", including `Read <account>/.credentials.json` and `Edit <account>/settings.json` refused (B2 layer 4), credentials by env, and the real `system/init` list. Also (Security round 2): the runtime really accepts `--setting-sources ""`; a `.claude/settings.json` with `bypassPermissions` or `ANTHROPIC_BASE_URL` has no effect; `permissions.deny` from `--settings` still works when setting-sources is empty. If TLS needs `/Library/Keychains/System.keychain` or `/Library/Security/Trust Settings`, allow them as literal files only: never a subpath of `/Library/Keychains`, never `~/Library/Keychains`. Acceptance: each item ticked off in the Numbers table with the output. First release ships after this.
- [ ] **Next release · commands (option A)** with the conditions of Approach 8; **outside the folder** (restart with a widened profile) only if Security approves it. Each its own story entry and review.

## Numbers
| Measure | Value | Source |
|---|---|---|
| Runtime | 0.3.309 ("2.1.309 (Claude Code)") | `--version` on the pinned binary |
| Nested `sandbox-exec` | fails (`sandbox_apply: Operation not permitted`) | probe above |
| Real Claude calls made | 0 | this story |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | BLOCK (plan, B1 High, B2 High, B3 Medium; 7 answers) | 7889164 | #150 comment |
| Security | round 2 | — | — |

## Log
- 2026-12-10: created (draft) by Engineering Lead's request; offline probe of the pinned runtime; no app code.
- 2026-12-10: Security BLOCK on the plan (B1–B3) and 7 answers. Owner: first release is files only (no Bash), commands as option A later. Story rewritten to cover B1–B3 and the answers; PR 2 `folder_profile` opened as #151.
- 2026-12-10: PR 4 built (read-only folder chat, backend only); how Grep/Glob start ripgrep is in the Tasks entry.
