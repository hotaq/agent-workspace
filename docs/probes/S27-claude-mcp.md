# S27 probe: MCP servers in Claude folder chats

Probe only. No app code changed. Pinned CLI **2.1.309** (the one the app runs).

**How it was run.** `docs/probes/s27-claude-mcp-probe.py` runs the pinned CLI with a fake HOME, a fake config folder, a temporary work folder,
a tiny test MCP server written for the probe, and a **fake model API on loopback** (the CLI is pointed at it with `ANTHROPIC_BASE_URL`).
Real model requests: **0**. The owner's real `~/.claude`, `~/.claude.json` and `~/.codex` were not read or written. The CLI's probe profile denies reading `~/.claude` and `~/.claude.json` and denies writing anywhere in the home. The bridge test server is the probe's own code and runs unsandboxed.
Run one scenario: `python3 docs/probes/s27-claude-mcp-probe.py --cli <runtime>/claude --only <init|status|tool|scopes|secrets|echo|bridge|names|client|narrow>`.

## Short answer

| Question | Answer |
|---|---|
| Can `--mcp-config` servers run under the app's flags? | **No.** `--safe-mode` makes the CLI ignore them. Dropping `--safe-mode` makes them work. |
| Can Rust run each server itself and bridge it over SDK MCP (Security X1)? | **Yes.** Works under the app's own flags (`--safe-mode` kept). Same pipe as `thoth`. |
| Can the CLI start a server under a narrower profile than its own? | **No.** The CLI has no such option, and a nested `sandbox-exec` is refused by macOS. |
| Same ask/allow flow as `mcp__thoth__run_command`? | **Yes**, `can_use_tool`, with the server name attached. |
| Status mid-chat with no model call? | **Yes**, control request `mcp_status`. Careful: it echoes http `headers` including secret values. |

## Q1. Both servers in `system/init`? A server that fails to start?

- With the app's flags (`--safe-mode --setting-sources "" --strict-mcp-config --mcp-config <file>`): **`mcp_servers` is `[]`**, no `mcp__test__*` tool is offered to the model. The turn still runs.
  Evidence: scenario `init`.
- Without `--safe-mode` (everything else the same): init lists every server in the file with `"source":"dynamic"`:
  `test` connected, `badexit` (server exits at start) `failed`, `nocmd` (command does not exist) `failed`.
  Tools `mcp__test__x`, `mcp__test__y` are in init `tools` and offered to the model.
- **A failed server does not stop the turn.** The result is `success`; the model just has no tools of that server. `mcp_status` gives `"error":"Connection closed"`.
- The `system/init` entry only has `name`, `source`, `status`. No config, no secrets.
- Note: init always lists *all* servers the CLI knows. The init gate (`folder_init_ok`) must be changed from "exactly `thoth`" to "exactly the approved set".

## Q2. How the test server's tools reach the permission path

- Every call of `mcp__test__x` goes through the **same** `can_use_tool` control request as `mcp__thoth__run_command`. Shape (stdio server, no `--safe-mode`):

```json
{"subtype":"can_use_tool","tool_name":"mcp__test__x","tool_use_id":"toolu_…","input":{"text":"hello-s27"},
 "display_name":"X","mcp_server":{"name":"test","source":"dynamic"},"server_policy_ask_only":true,
 "permission_suggestions":[{"type":"addRules","behavior":"allow","destination":"localSettings","rules":[{"toolName":"mcp__test__x"}]}]}
```

- Answer `{"behavior":"allow"}` or `{"behavior":"deny","message":…}` works exactly as today. We keep **not** sending `updatedPermissions`, so "always allow" never reaches a settings file.
- `mcp_server.name` and `source` are given, so a card can say "server `test`" without parsing the tool name. `source` is `dynamic` (config file), `sdk` (bridge).
- Event order for one call (scenario `tool`): `control_response` (initialize) → `system/init` → `system/status` → `assistant` (`tool_use` `mcp__test__x`) → `control_request` (`can_use_tool`) → `user` (`tool_result`) → `system/status` → `assistant` (text) → `result`.
- Step cards come from the `tool_use` block (`name`, `input`) and the `tool_result` block (`content[]` as MCP text parts, `is_error`), matched by `tool_use_id`. Same as other tools.

## Q3. Where Claude keeps the owner's MCP servers; does `--setting-sources ""` plus strict block them?

| Where | File | Loaded when |
|---|---|---|
| user scope | `~/.claude.json` (`mcpServers`), or **`$CLAUDE_CONFIG_DIR/.claude.json` when that variable is set** | default sources |
| local scope | same file, `projects["<folder>"].mcpServers` | default sources |
| project | `<folder>/.mcp.json` | default sources |
| command line | `--mcp-config` | always, except under `--safe-mode` |
| managed | `managed-mcp.json` (enterprise) | refuses `--strict-mcp-config` when present (binary string) |

Probe matrix (fake files in each place, differently named servers; scenario `scopes`):

- App today (`--safe-mode`, sources `""`, strict, `{}`), and the same without `--safe-mode`: **no server and no folder file (CLAUDE.md, rules) reaches the model.**
- Sources `""` alone (no strict, no safe mode) already blocks user, local and project servers, and CLAUDE.md and rules. `--mcp-config` servers still load.
- `--restricted` with sources `""`: same. `--mcp-config` servers still load.
- **Default sources (no safe mode, no strict): user, local and project servers all load. The project `.mcp.json` server shows `connected` with no approval prompt in `-p` mode**, so a folder with a hostile `.mcp.json` gets code execution. This is why strict plus sources `""` must stay (Security X3).
- With `CLAUDE_CONFIG_DIR` set (the app sets it to the account folder), the CLI reads user and local scope from **that** folder's `.claude.json`. It never looks at the owner's `~/.claude.json`.
  So the app's CLI does not see the owner's servers today. Getting them (source A) means **Rust reads the owner's `~/.claude.json`**, which is currently read-denied and which Security's rules cover.
- claude.ai connectors: the binary has switches `disableClaudeAiConnectors` (the app already sets it), `ENABLE_CLAUDEAI_MCP_SERVERS`, and the log line `[claudeai-mcp] Disabled in safe mode`. Binary strings do **not** list `--strict-mcp-config` as a reason that disables them.
  Not testable offline (needs a login). So: keep `disableClaudeAiConnectors:true` and let the init gate refuse any server outside the approved set.

## Q4. Env and headers without a secret in a file we write

Scenarios `secrets` and `echo`. Server env/headers can be set like this:

1. **Secret only in the CLI's env, the server inherits it.** Works (`secret_in_server_env=True`). Config file has no secret. Downside: every server and the CLI itself see it.
2. **`${VAR}` in config `env` or `headers`.** The CLI expands from its own env. Works for stdio env and for http headers (server received the real value). File holds only `${NAME}`, the value lives in the CLI env only. Downside: secret is in the CLI process env (visible to same-user `ps eww`, and to the folder profile).
3. **`--mcp-config` as an inline JSON argument.** Works, but the secret is in argv. **Do not.**
4. **SDK bridge (the bridge section below).** Rust spawns the server and passes env itself. The CLI never sees the secret. **Best option.**
5. `headersHelper` exists in the binary (a command that prints headers). It would run inside the CLI profile. Not tested, not recommended.
6. `mcp_set_servers` (control request) is for remote sessions: binary strings say a pushed server must be an http server on the session's MCP proxy route. Not usable for stdio.

**Echo risk (scenario `echo`): `mcp_status` returns each server's `config`.** For stdio the `env` is **left out** (only `command`, `args`, `type`). For http, **`headers` are returned with the real, expanded values.** `system/init` never carries config.
If `mcp_status` is used, Rust must not log or forward that response to the UI, or must not use http headers for secrets.

## Q5. Status mid-chat without a model call

Yes. Send `{"type":"control_request","request_id":"…","request":{"subtype":"mcp_status"}}`. Answer arrives at once, **0 model requests** (fake API counter).
Per server: `name`, `status` (`connected`/`failed`), `error`, `source`, `scope`, `transport`, `serverInfo`, `tools[]`, `config` (see echo risk).

- Under `--safe-mode` with config servers: `mcpServers: []`.
- With SDK servers (bridge, safe mode on): both listed, `source:"sdk"`, `transport:"sdk"`, `status:"connected"`, with their tools.
- Also in the binary, not tested: `mcp_reconnect` (`serverName`), `mcp_toggle` (`serverName`, `enabled`).

## Lead's two questions

### (a) Can Rust run the servers and bridge them over SDK MCP? **Yes.** (scenario `bridge`)

Under the app's own flags (`--safe-mode --setting-sources "" --strict-mcp-config --mcp-config '{"mcpServers":{}}'`), `initialize` with `"sdkMcpServers":["thoth","test"]`:

- init `mcp_servers` = `[{"name":"thoth","source":"sdk","status":"connected"},{"name":"test","source":"sdk","status":"connected"}]`, tools `mcp__test__x`, `mcp__test__y` appear.
- The CLI sends `control_request` `mcp_message` (`server_name`, `message` = JSON-RPC) for each server: `initialize`, `notifications/initialized`, `tools/list`, later `tools/call`. The host answers `{"mcp_response": <JSON-RPC>}`, same as `thoth` today. In the probe the host relayed to a server process it started itself, **outside the CLI**.
- A call of `mcp__test__x` then asks `can_use_tool` (with `mcp_server:{name:"test",source:"sdk"}`), then `tools/call` arrives at the host, then `tool_result`. Full chain works.
- **The server never runs inside the CLI profile.** Rust chooses its profile, its env (secrets stay in Rust) and its binary path. This also fixes the profile problem: stdio servers cannot start at all inside the folder profile except system binaries (below).
- The CLI's own `initialize` to a bridged server has `capabilities: {}`, so a polite server will not ask for sampling, elicitation or roots.
- Not covered by this transport (observed by reading the protocol, not by a test): a server-to-client request or notification (sampling, elicitation, `tools/list_changed`) has no way through the request/response `mcp_message` channel. Rust answers them itself and never forwards them to the CLI or the screen: `elicitation/create` → `{"action":"decline"}`, `sampling/createMessage` and `roots/list` → JSON-RPC error `-32601`. Notifications (`tools/list_changed`) are dropped.
- Caller work: build the tool list once at session start (the CLI lists tools at start; see `list_changed` below). Extend the init gate to the approved name set, `source:"sdk"`.
- Rust also checks the tool names that each server returns in `tools/list`. Rust refuses a bridged tool whose name does not match `^[A-Za-z0-9_-]{1,64}$`, or whose `mcp__<server>__<tool>` name repeats another. `can_use_tool` for a tool not in the list from the start of the session → deny. The card shows the server and tool from Rust's approved list, not the `display_name` that the server sends.

### (b) Can the CLI start a stdio server under a narrower profile? **No.** (scenario `narrow`)

Probe profile = outline of the folder profile (reads deny-default, system paths, CLI binary, account and work folder; loopback-only network, since the probe must stay offline; the real profile has the network open).

| Server started by the CLI | Result |
|---|---|
| `python3` (what a user would configure) | `failed`. Only system binaries and the stub PATH are readable. `npx`/`node`/`uvx` servers cannot start in the folder profile either. |
| `/usr/bin/perl` test server | `connected`. Tool result: `account_file_readable=yes loopback_connect=yes`. **The child inherits the CLI profile**: it reads the (fake) account credentials file. |
| `/usr/bin/sandbox-exec -p <narrower profile> /usr/bin/perl …` as the server command | `failed`. Direct check: `sandbox-exec: sandbox_apply: Operation not permitted`. macOS refuses to apply a sandbox from inside a sandbox. |

There is no per-server profile option in the CLI. Only way to narrow: **start the server from Rust** (not sandboxed itself) with `sandbox-exec -p <narrow profile>` and bridge it (answer a). That is an untested design step; the Rust side already does the same for the CLI.

## Security's questions

- **claude.ai connectors under `--strict-mcp-config`?** See Q3: not testable offline. Strings show they are disabled in safe mode and by `disableClaudeAiConnectors`; strict is not named. Keep both settings and the init gate.
- **`can_use_tool` for an MCP tool:** see Q2 (`tool_name` = `mcp__<server>__<tool>`, `input` = tool arguments, plus `mcp_server`, `display_name`, `tool_use_id`).
- **Sampling, elicitation, roots (stdio server, scenario `client`):** the CLI sends **no control request to the host**. It answers by itself: `roots/list` → the work folder; `elicitation/create` → `{"action":"cancel"}`; `sampling/createMessage` → JSON-RPC error `-32601 Method not found`. Its `initialize` advertises `elicitation: {form:{}, url:{}}` and `roots: {listChanged:true}`, no sampling. Over the SDK bridge: `capabilities: {}`.
- **`tools/list_changed`:** the server sent the notification after the first call. The next model request still had only `x`,`y`; the CLI did not re-list in the probe window. Treat the tool list as fixed per session.
- **Does the CLI change server names?** (scenario `names`) Not in `mcp_servers` (`my.server`, `a__b`, `Thoth`, `has space` come back as given, status connected). **Tool names are changed:** `.` and space become `_`, case kept, `a__b` stays: `mcp__a__b__x` (cannot be told from server `a`, tool `b__x`). Nothing is refused. So Thoth must enforce `^[A-Za-z0-9-]{1,64}$`, no `__`, and `thoth` reserved itself (X4). Same for SDK names.
- **X2 (secrets):** only option 4 (bridge) meets X2. Options 1-3 put the secret in the CLI's env or argv and are out.
- **X3:** `.mcp.json`, local scope and connectors stay refused. Strict plus sources `""` does that; project `.mcp.json` auto-starts without approval otherwise.

## What this means for the design

Two ways to use the CLI for servers:

```text
A. config file, CLI starts the server    needs: drop --safe-mode, init gate for the approved set
                                         server inherits the folder profile (account dir readable, network open), no secrets-safe env,
                                         only system binaries start. Not recommended.
B. SDK bridge, Rust starts the server    works with --safe-mode kept, narrow profile and env chosen by Rust,
                                         thoth and others go through one code path (mcp_message).
```

Recommendation: **B**. Changes in the app, when approved: `initialize` `sdkMcpServers` = `thoth` + approved names; `mcp.rs` multiplexes by `server_name` and relays to a Rust-owned child; init gate = approved set with `source:"sdk"`; one card per `can_use_tool`/`tool_use`.

## Owner decisions (2026-12-19, through Engineering Lead)

1. **Source: C.** Thoth keeps its own server list, set in Thoth's settings. Thoth never reads `~/.claude.json` or Codex config servers.
2. **Asking:** a card for every MCP call, with an "Allow in chat" button that matches the exact (server, tool, raw arguments), timeout 300 s. Never send `updatedPermissions`. (Security: a card for every call is required, the owner cannot turn it off.)
3. **node / uvx: allowed.** A bridged server may read the installed node/uvx runtime inside the narrow profile Rust chooses. It never reads the account folder.
4. **One real call** for the full chain (one turn calling a bridged tool, probe's own server, fake HOME) comes from the S27 budget (3 in total), at the real app run (last PR), not now.

## Not tested

- Real model behaviour with MCP tools (fake API only).
- claude.ai connectors (needs login).
- `mcp_reconnect`, `mcp_toggle`, `headersHelper`, `mcp_set_servers` (strings only).
- Server-to-client messages over the SDK bridge, and two config servers whose names normalise to the same tool prefix.
- The `agents` list in init (built-ins in this harness) differed from what the app's gate expects; only relative differences between flag sets were compared.
