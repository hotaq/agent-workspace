# S27 PR C: real-run evidence
Release Thoth.app built at `main` `4230a099` (has #271 to #274), run by Dev on 2026-12-19 (+07). Owner approved and was at the machine. **Real calls: 1 of 1** for PR C (S27 budget 3, now 1 used).
## Rules kept
- Real login and real `<home>` only because the Claude CLI needs them. Nobody opened `~/.claude`, `~/.claude.json` or `~/.codex`, and no owner chat was opened or described.
- The server is a sample (Perl, `x` echoes its text and says if it has the sample secret). The secret is a random sample value made for this run. Screenshots are cropped: no sidebar, no paths, no names.
- One call, no retry. Allow was pressed by hand only after Tester's CHECK-1 passed, while the card waited.
## Steps
| Time | Step | Result |
|---|---|---|
| 18:55 | Owner pressed Add Server in the Mac dialog (sample entry `prc-sample`, one variable, no files) | `settings.json` 0600 holds the entry; `mcp-secrets/prc-sample.json` 0600 in a 0700 folder |
| 19:01 | New Claude chat (Haiku 5.5) in a sample folder holding `sample.txt` | no server yet (see Finding 3) |
| 19:03:22 | One message: call tool `x` of `prc-sample` with `{"text":"sample"}`, say what it returned | the CLI is already running; Thoth starts the server inside this first turn |
| ~19:03:22 | Server process | parent is Thoth, not the CLI; ps age 7 s when read 6 s after Send, so it started within about 1 s |
| 19:03:57 | Card ([image](../screenshots/s27/s27-prc-card.png)) | "Use a tool on an MCP server": Server `prc-sample`, Tool `x`, `{"text":"sample"}`; Decline / Allow once / Allow for this chat. One card only. |
| 19:04:09 | Tester CHECK-1 (card still waiting, tool not yet run) | PASS, no stop rule |
| 19:04:21 | Pressed **Allow once** | row `prc-sample · x` done |
| ~19:04:30 | Result ([image](../screenshots/s27/s27-prc-result.png)) | `S27-RESULT sample secret_in_server_env=true len=23`: the server got its secret (23 characters) and nothing else |
| 19:05 | Settings ([image](../screenshots/s27/s27-prc-settings.png)) | `prc-sample` shows **Running** |
| 19:06 | Cleanup | entry removed in Settings (Thoth deleted the secret file itself); chat deleted (CLI and server ended at once); Thoth quit; sample folders deleted |
| 19:08 | Tester CHECK-2 | PASS |
## Numbers
| What | Value |
|---|---|
| Server start | within about 1 s of Send (ps age, see above) |
| Whole turn context shown by the app | "Context 1% used · 7k of 1.0M tokens" (Thoth's own text, the tool list, the prompt, the tool call and the reply) |
| Tokens the tool list alone adds | **not measured.** It needs a second call without the server, and the budget is one. The sample has 2 tools, so it is the smallest case. |
| Time to the card | on screen by 19:03:57 at the latest (about 35 s after Send; the first poll was then). Send to result about 70 s including the wait for Allow |
## Counts (names and numbers only)
| Check | Result |
|---|---|
| Server parent | Thoth (CLI has no server child) |
| Cards | 1, for `x` only |
| Sample secret in ps args (CLI and server) | 0 |
| Sample secret in `settings.json`, `settings.json.bak`, Thoth files changed during the run | 0 |
| `updatedPermissions` in those files | 0 (Thoth keeps no record of its own control answers; the code and test are at `engine/claude/mod.rs` 2899-2905) |
| `.claude` in the work folder | 0 |
| Entry name in `settings.json` after cleanup | 0 |
| Processes, temp folders, secret file left | 0 |
## Why Perl, not Python
The probe in `docs/probes` is Python and stays unchanged. Under the narrow server profile `/usr/bin/python3` is the Xcode shim, and it cannot start (Finding 1). Perl is part of the base system and started.
## Findings (follow-ups, none blocks PR C)
1. **I42 FAILS for `/usr/bin/python3`.** Under the narrow profile the shim cannot read `/var/select/developer_dir`, so it does not start (an approximation test printed "xcode-select: error: unable to read data link at '/var/select/developer_dir', expected symbolic link (Operation not permitted)"). A user who adds `python3` as the program gets a server that fails to start. Options: allow that one read, or tell the user to point at a real interpreter.
2. **The Settings form has no "files" field.** A script passed as an argument (for example `node /path/x.js`) is outside the readable set, so it cannot be read. The server's own folder is readable only when the program sits in `bin/` or beside its files.
3. **Servers start at the first message, not when the chat opens.** The chat shows no server chip before that, and a "started, N tools" check is possible only during the first turn. Fine for safety (the card still comes first), but a user cannot see a failed start until they send.
4. Dev's process note: a first approximation test ran `/usr/bin/python3` under `sandbox-exec` and made macOS show the "Install Command Line Developer Tools" dialog for a few seconds. It touched no owner file and was closed at once. No more Python under `sandbox-exec`.
## Verdict
| Check | Result |
|---|---|
| Real call (1) with the app's own login | PASS |
| Server is a child of Thoth, sandboxed Perl, secret reaches only the server | PASS |
| One card, for `x`, args shown, Allow once ran it once | PASS |
| No secret in args, settings, `.bak` or new files | PASS |
| Cleanup (entry, secret file, chat, folders, processes) | PASS |
| I42 for Python | FAIL (follow-up 1) |
