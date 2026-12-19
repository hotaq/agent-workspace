# S28 PR 3b: 0-call probe of the Codex folder process with the memory tools

Script: `docs/probes/s28-codex-folder-probe.py` (run `cd docs/probes && python3 -I s28-codex-folder-probe.py [--only start|call|items|resume]`).
Codex **0.169.0**, the real `codex app-server` started with the folder arguments Thoth uses (`aw_folder` profile, granular approvals), a fake `HOME` and `CODEX_HOME`, and a fake Responses API on loopback. **0 real model calls.**

| # | Question | Result |
|---|---|---|
| F1 | `thread/start` with `dynamicTools` in the folder process (`experimentalApi:true` is already in its `initialize`): is it accepted, and do Thoth's own checks still pass? | **PASS.** Accepted. `check_effective` is true with and without the tools. `config/read` is the same before and after (granular approvals, `default_permissions` `aw_folder`, no `sandbox_mode`, 53 features off, `request_permissions_tool` on, network off, no MCP servers) |
| F2 | Does the model's tool call reach Thoth, and does Thoth's answer reach the model? | **PASS.** `item/tool/call` arrived for `memory_save` with our `threadId`, a `turnId`, `namespace` null; the answer reached the model. The model's tool list: `exec_command`, `write_stdin`, `request_user_input`, `request_permissions`, `view_image`, our three memory tools, and a `web_search` entry |
| F3 | Which items does a folder turn show (taint)? | `commandExecution` and `webSearch` items appear as `item/started` / `item/completed`; `thread/readState/changed` is sent (ignored). All of them taint the chat through the allowlist (`own_item`) |
| F4 | Do the tools survive a resume in a new folder process? | **PASS.** `thread/resume` in a new process: `check_effective` true, the three tools are still sent to the model, `item/tool/call` arrives with the right `threadId`. So resume needs no `dynamicTools` |

Result: no handshake change for folder processes; the fallback (Codex folder chats keep the old card) is not needed.

Not verified here (needs the 1 real Codex call in PR 4): that the real model accepts our specs in a folder chat and calls them, and what a signed-in account adds around `item/tool/call`.

Cleanup: every probe process was killed, the temp folders removed, the fake API closed.
