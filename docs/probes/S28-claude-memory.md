# S28 PR 2: Claude memory tools, 0-call probe

Script: `docs/probes/s28-claude-memory-probe.py`. A fake Messages API on loopback plays the model, so **no real model call** is made.
Run: `python3 -I docs/probes/s28-claude-memory-probe.py --cli <claude> --only <name>`. CLI 2.1.332 on the dev Mac (the app pins 2.1.309; the app's own gate decides at run time).

## What the CLI does

| Fact | Result |
|---|---|
| `initialize` with `sdkMcpServers:["thoth"]` | init `tools` is exactly the three `mcp__thoth__memory_*` names, `mcp_servers` is `[{"name":"thoth","source":"sdk","status":"connected"}]`, `permissionMode:"default"` |
| Today's text-only flags (`--permission-prompts none`) | the memory tool is **denied** before the host sees it |
| Text-only chat with memory | `--permission-mode default --permission-prompts host --permission-prompt-tool stdio`; `--tools ""`, `--strict-mcp-config` and the empty MCP config stay |
| Flow of one save | `mcp_message initialize` → `notifications/initialized` → `tools/list` → `control_request can_use_tool` (`tool_name` = `mcp__thoth__memory_save`, `tool_use_id`, `permission_suggestions` present) → host allows `{"behavior":"allow"}` → `mcp_message tools/call` (`params.name` is the bare `memory_save`) → `user` record with the `tool_result` → assistant text → `result` |
| `permission_suggestions` | present, so the host never sends `updatedPermissions` (that would be an "Allow in chat") |

## What Thoth does about it

- The allow is a one-use record keyed by `tool_use_id`, tool name and arguments; the `tools/call` runs only against it. The skip of the card is keyed on server `thoth` and the exact three names, never a prefix.
- The save runs in Rust, in the `tools/call` handler; the chat line "Saved memory …" is emitted before the result goes back.
- The init gate of a text-only chat is exact (three tools, one connected SDK server, mode `default`, no plugins/agents/skills); anything else ends the chat start.
- The chat's taint (any tool that is not a memory tool, seen in the stream or in an assistant message) is written to the chat's record before a save in the same message is handled.
