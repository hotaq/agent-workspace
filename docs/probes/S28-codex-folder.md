# S28 PR 3b: 0-call probe of the Codex folder process with the memory tools

Script: `docs/probes/s28-codex-folder-probe.py` (run `cd docs/probes && python3 -I s28-codex-folder-probe.py [--only start|call|items|resume]`).
Codex **0.169.0**, the real `codex app-server` started with the folder arguments Thoth uses (`aw_folder` profile, granular approvals), a fake `HOME` and `CODEX_HOME`, and a fake Responses API on loopback. **0 real model calls.**

| # | Question | Result |
|---|---|---|
| F1 | `thread/start` with `dynamicTools` in the folder process (`experimentalApi:true` is already in its `initialize`): is it accepted, and do Thoth's own checks still pass? | **PASS.** Accepted. `check_effective` is true with and without the tools. `config/read` is the same before and after (granular approvals, `default_permissions` `aw_folder`, no `sandbox_mode`, 53 features off, `request_permissions_tool` on, network off, no MCP servers) |
| F2 | Does the model's tool call reach Thoth, and does Thoth's answer reach the model? | **PASS.** `item/tool/call` arrived for `memory_save` with our `threadId`, a `turnId`, `namespace` null; the answer reached the model. The model's tool list: `exec_command`, `write_stdin`, `request_user_input`, `request_permissions`, `view_image`, our three memory tools, and a `web_search` entry |
| F3 | Which items does a folder turn show (taint)? | `commandExecution` and `webSearch` items appear as `item/started` / `item/completed`; `thread/readState/changed` is sent (ignored). All of them taint the chat through the allowlist (`own_item`) |
| F4 | Do the tools survive a resume in a new folder process? | **PASS.** `thread/resume` in a new process: `check_effective` true, the three tools are still sent to the model, `item/tool/call` arrives with the right `threadId`. So resume needs no `dynamicTools` |

## L1 (Security, before the switch is on): MCP resources and `write_stdin`

Same lab, scenarios `mcp` and `stdin` (`python3 -I s28-codex-folder-probe.py --only mcp`, `--only stdin`). The folder process has a fake local MCP server (stdio, 1 resource, no tools) in its `config.toml`; the fake model calls the built-in tools. 0 real model calls, outside hosts: none.

| # | Built-in tool | What the stream shows | Does G5 see it? |
|---|---|---|---|
| L1a | `list_mcp_resources` | `mcpToolCall` item (`server: "codex"`, `tool: "list_mcp_resources"`), started and completed; the resource list reached the model | **Yes**, `mcpToolCall` taints |
| L1b | `read_mcp_resource` (`demo://r1`) | `mcpToolCall` item (`server: "demo"`, `tool: "read_mcp_resource"`), started and completed; the resource text reached the model | **Yes**, `mcpToolCall` taints |
| L1c | `exec_command` (a tty command that waits for input) | `commandExecution` item, `source: "unifiedExecStartup"`, with a `processId` | **Yes**, `commandExecution` taints |
| L1d | `write_stdin` to that session | **no item of its own**; the text it types and the output come back only in the model's tool result (`GOT-MARKER-STDIN`). Without `tty:true` Codex refuses (`stdin is closed for this session`) | the call itself: no. But it can only reach a session that an `exec_command` of the same process started (L1e), and that start is a `commandExecution` item that already tainted the chat and its row |
| L1e | `write_stdin` as the first call, to a session no command of this process started | answer `Unknown process id`, no item, no output | nothing to see: it reaches nothing |

Result: every built-in way to bring outside text into a folder chat (MCP list/read, command start) puts an item on the stream that the own-item allowlist taints. `write_stdin` has no item, but it can only talk to a process whose start was a `commandExecution` (tainted before the call is answered, and sticky in the row), so no new taint rule is needed. The fallback ("a configured MCP server, or a turn that used `write_stdin`, taints from the start of the turn") is **not needed** for these; it could not be built for `write_stdin` anyway, because its use is not on the stream.

Result: no handshake change for folder processes; the fallback (Codex folder chats keep the old card) is not needed.

Not verified here (needs the 1 real Codex call in PR 4): that the real model accepts our specs in a folder chat and calls them, and what a signed-in account adds around `item/tool/call`.

Cleanup: every probe process was killed, the temp folders removed, the fake API closed.
