# S17: Claude works in a folder you pick

Status: draft · Owner: Engineering Lead · PR: — · Plan step: after 15 (S15 "folder chats come later, after Security")

## Goal
The owner picks a folder for a Claude chat, and Claude can read and edit files in it and run commands in it on its own, the way Codex does in S10. Commands have no network. Anything outside the folder needs the owner's Allow, on the same Allow / Decline card as Codex.

This story is the plan. **No app code is written until Security answers the questions below** (S15: folder chats "only after Security verifies process confinement, path restrictions and approval parity").

## Where we start
- Claude chats are text-only. The runtime starts with `--tools ""`, an empty MCP config and no settings. The init gate cuts the turn if `system/init` lists any tool, MCP server, plugin or agent (decisions 2026-12-06/07).
- The runtime runs under a Seatbelt profile (`runtime/sandbox.rs`): no file writes outside the account dir, no read or write of HOME, the app data folder or `HOME_DENY`, exec only of the pinned binary. Network is open, because the CLI needs the API.
- Saved Claude chats open under a fixed read-only cwd. One process per session, at most 3, idle close.
- Codex folder chats (S10) already have the rules to reuse: folder checks in Rust, path filter, "Allow for this chat" kept by the app, 300 s card timeout, decline on Esc, release, quit or Stop.

## Approach (proposal, for Security to confirm or change)

```
 Thoth (Rust)
   │ folder check (S10 rules 3, 4) → realpath, no symlink
   │ profile_for_folder(realpath, account dir, temp dir)
   ▼
 sandbox-exec -p <profile> claude --tools "Read,Edit,Write,Glob,Grep[,Bash]"
   │                              --permission-prompts host --permission-prompt-tool stdio
   │ stream-json  ◄──── control_request can_use_tool ────►  approval card (existing)
   ▼
 init gate: tools list == allowed list, exactly
```

1. **One Seatbelt per folder chat**, around the whole Claude process. The CLI's file tools run inside its own process, so the CLI's own Bash sandbox does not confine them (S15). Only an outer profile does.
   - Read and write: the folder (realpath), the account dir, the pinned runtime, the temp dir this process owns, system read paths the binary needs.
   - Always denied, and the deny comes **after** the folder allow (last rule wins): HOME-level secrets, app data, `HOME_DENY`, `.env`, `.git`, `.codex`, `.agents` inside the folder (S10 rule 3 and path filter).
   - Exec stays `(deny process-exec*)` plus the pinned binary only. See "Commands" for Bash.
2. **Tools to enable** (`--tools`): `Read`, `Edit`, `Write`, `Glob`, `Grep`, `Bash`. Off: web fetch and search, MCP, plugins, agents, hooks, memory, notebook, task and todo tools, `--add-dir`. MCP servers come in a later story (S10 has a "shown on screen" list to match).
3. **New init gate.** In folder chats `system/init` must list exactly the allowed tools (as a set, no extras, none missing), no MCP server, plugin or agent. Anything else cuts the turn, same as today. A text-only chat keeps the empty gate. The gate is chosen from the chat's mode in Rust, never from the screen.
4. **Approval.** Thoth runs `--permission-prompts host` with `--permission-prompt-tool stdio`. Each ask comes as a `control_request` with `subtype: "can_use_tool"` (fields: `tool_name`, `input`, `display_name`, `description`, `blocked_path`, `decision_reason`, `tool_use_id`, `permission_suggestions`). Thoth maps it to the existing card and answers:
   - Allow → `{behavior:"allow"}` with `updatedInput` left out and `updatedPermissions` left out (the CLI must not remember anything; "Allow for this chat" is kept by Thoth as an exact match, as in S10).
   - Decline, Esc, release, quit, Stop, 300 s timeout → `{behavior:"deny", message}` and for Stop `interrupt:true`.
   - A request Thoth cannot read (missing field, unknown shape) → deny. A card never opens for a path on the deny list; it is declined with a short reason.
5. **Path rules**, checked in Rust on the folder (new chat, open, resume) and on every `can_use_tool` with a path:
   - the folder is a real directory, not a symlink, owned by the user, canonical (firmlinks too), not `/`, `~`, not above or inside the deny list (S10 `check_folder`, same code);
   - a tool path is made absolute against the folder, `..` is resolved, then `realpath` is taken; a path whose realpath is outside the folder is "outside" even if it looks inside (a symlink in the folder pointing out);
   - a path that does not exist yet (Write) is judged by its nearest existing parent's realpath;
   - the Seatbelt profile is the real wall. The Rust check only decides when to show a card, so a bug in it cannot widen access.
6. **Commands.** The CLI process needs the network for the API, so a profile that closes the network for the process also closes it for Claude itself. Probe result (below): the CLI's own Bash sandbox cannot be stacked inside Thoth's Seatbelt on this macOS. Three options, Security chooses:
   - **A. Thoth runs Bash itself** (recommended). Built-in `Bash` stays off. Thoth offers one tool of its own to Claude, `mcp__thoth__bash`, which runs each command in a new `sandbox-exec` with no network, write only in the folder and temp, no read of HOME or the account dir. The Claude process keeps network and exec denial. Cost: Thoth hosts a small MCP server (stdio helper or loopback socket) and the init gate allows exactly that one MCP tool.
   - **B. Local allow-list proxy.** The Claude process profile allows network only to a loopback port; Thoth runs a CONNECT proxy that allows the Anthropic API host only. Commands inherit the profile, so they reach only that host. Weakness: commands can still read the account dir (the CLI needs it) and talk to the API host.
   - **C. No Bash in the first release.** Read, Edit, Write, Glob, Grep only; Bash ships in a later PR when A or B is built.
7. **Outside the folder.** A Seatbelt profile is fixed when the process starts, so "Allow" cannot reach a path the profile denies. Proposal: Allow once and Allow for this chat both restart the process with `--resume` and a profile widened by that exact path (read for Read, Glob and Grep; read and write for Edit and Write), once the current tool call is finished. Allow once drops the path again at the end of the turn. The deny list can never be widened. Until this PR exists, an outside path is declined with the message "outside the folder".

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

What this means: the CLI's `sandbox.enabled` Bash sandbox is **not** usable inside Thoth's Seatbelt. That is why option A or B is needed and why the built-in Bash stays off (it also cannot start while exec is denied).

### Cannot be proven here (needs a login or a live run)
- A real `can_use_tool` round trip and the exact order of fields in the live stream.
- The tools list in `system/init` for `--tools "Read,Edit,Write,Glob,Grep"` (the gate compares against it).
- Whether `--permission-prompt-tool stdio` with `--permission-prompts host` works together in 0.3.309, and what `--restricted` does at run time.
- Whether `Grep` and `Glob` need to start another process (ripgrep) that `(deny process-exec*)` would block.
- Whether `initialize` answers without a login.
- Whether the control protocol stays the same on the next pinned version. It is not a public interface; every runtime bump needs this probe again.
- A run with the real account. Needs the owner to log in; this story does not log in for them.

## Questions for Security
1. Network for commands: option A (Thoth runs Bash in its own Seatbelt), B (allow-list proxy) or C (no Bash at first)? Engineering Lead recommends A with C as the first release.
2. Is one outer Seatbelt per process enough for the file tools, given `Read`, `Edit`, `Write`, `Glob`, `Grep` run inside the CLI process? Which system read paths may the profile allow?
3. Hard links: a command can `ln` a denied file (for example a key in HOME) into the folder, and then the folder path is allowed. Does the profile need `(deny file-link*)` or a check on `nlink`? PR 2 tests this with a dummy binary.
4. Outside the folder: restart with a widened profile (item 7), or never allow outside paths in Claude chats?
5. The CLI reads its own `.claude` files, history and settings from the account dir. Should the profile deny anything inside the account dir to commands and tools (credentials file, other chats)? The account dir has to stay readable for the CLI itself.
6. May a Claude chat and a Codex chat open the same folder at the same time? (S10 allows two Codex chats; the rule for two providers is not set.)
7. Is relying on the `can_use_tool` stream-json request acceptable while it is not a documented interface, if every runtime bump re-runs the probe and an unknown shape is always a deny?

## Acceptance criteria
- [ ] Every PR below is small, has its own tests, and no test calls the real Claude or needs a login (a fake CLI script stands in).
- [ ] A Claude chat with a folder can Read, Glob, Grep, Edit and Write inside the folder without a card, and cannot touch anything on the deny list or outside it. The profile test proves it with a dummy binary: read and write inside OK; outside, HOME, `~/.ssh`-like path, app data, the symlink escape, `..` escape, the hard-link case: all refused by the OS, not by Rust.
- [ ] Commands have no network (a test runs a command that tries a connection and sees it fail).
- [ ] An outside path shows the existing Allow / Decline card with the same buttons, Esc, 300 s timeout and "Allow for this chat" rules as Codex. A Decline, a timeout, Stop and quit all answer `deny`.
- [ ] The init gate for a folder chat accepts exactly the allowed tools and cuts the turn on one extra, one missing, an MCP server, a plugin or an agent. A text-only chat still cuts on any tool.
- [ ] The folder shown for a Claude chat comes from the app's own record (as in S10 rule 2), not from the CLI's history.
- [ ] A text-only Claude chat and every Codex chat behave as before (existing tests stay green).
- [ ] Security reviews the profile and the approval mapping before the first PR that spawns Claude with tools.

## Out of scope
- MCP servers, plugins, hooks, web search or fetch, image or computer tools in Claude chats.
- Letting the CLI keep its own permission rules (`updatedPermissions`).
- Logging in for the owner, or any real Claude call in tests.
- Other providers; ACP.
- A change to Codex folder chats.

## Tasks
Split in small PRs, in this order. Each stops for review before the next starts.
- [ ] **PR 1 · this docs PR.** Story and probe. Acceptance: Security answers the questions above; decisions are written in `docs/decisions.md`.
- [ ] **PR 2 · `profile_for_folder`** in `runtime/sandbox.rs` plus tests with `sandbox-exec` and a dummy binary. Acceptance: the cases in the criteria above pass on the CI Mac; the deny rules come after the folder allow; no change to the text-only profile (existing test unchanged).
- [ ] **PR 3 · path rules.** Reuse `check_folder`; add `tool_path_inside(folder, path)` with `..`, symlink, realpath, not-yet-existing file, case and firmlink tests. Acceptance: table test with at least 25 cases, all green; fuzz-style test that the result never says "inside" for a path whose realpath is outside.
- [ ] **PR 4 · read-only folder chat.** `--tools "Read,Glob,Grep"`, folder cwd, folder profile, new init gate by mode, folder record kept by the app. A fake CLI script drives the test. Acceptance: gate tests above; the chat cannot start if the folder check or the profile build fails.
- [ ] **PR 5 · approvals.** `can_use_tool` parsed in `protocol.rs`, mapped to the existing card, answers as in Approach item 4, plus Edit and Write inside the folder. Acceptance: Allow, Decline, Esc, timeout, Stop, quit, bad shape, deny-list path: one test each, all answer correctly.
- [ ] **PR 6 · commands.** Option A, B or C as Security decides. Acceptance: a command runs in the folder with no network; output and exit code show in the chat as in S10.
- [ ] **PR 7 · outside the folder** (restart with a widened profile), if Security says yes. Acceptance: Allow once widens until the turn ends; the deny list is never widened; `--resume` keeps the chat.
- [ ] **PR 8 · screens.** Folder chip and step lines for Claude chats, same as S10 (UX/UI). Acceptance: Playwright run at 1200 and 420 wide, images in the PR.
- [ ] **PR 9 · live check by the owner.** After the owner logs in: one real run of the probe items under "Cannot be proven here". Acceptance: the list is ticked off in the Numbers table with the output.

## Numbers
| Measure | Value | Source |
|---|---|---|
| Runtime | 0.3.309 ("2.1.309 (Claude Code)") | `--version` on the pinned binary |
| Nested `sandbox-exec` | fails (`sandbox_apply: Operation not permitted`) | probe above |
| Real Claude calls made | 0 | this story |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | — | — | — |

## Log
- 2026-12-10: created (draft) by Engineering Lead's request; offline probe of the pinned runtime; no app code.
