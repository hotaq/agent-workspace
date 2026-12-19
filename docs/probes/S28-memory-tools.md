# S28 probe: Codex dynamic tools for the 3 memory tools

Probe only. No app code changed. Codex CLI **0.169.0** (the version the app pins).

**How it was run.** `docs/probes/s28-codex-dynamic-tools-probe.py` starts the real `codex app-server` with the app's own safe args (same `--disable` list and
same `-c` settings as `codex/protocol.rs`) and a fake HOME and `CODEX_HOME` in a temp folder. The model is a **fake Responses API on loopback**
(`-c model_providers.fake=…`), scripted by the probe. A proxy sink (`HTTPS_PROXY`) only records which outside hosts Codex tries; it forwards nothing.
**Real model requests: 0. Outside hosts Codex tried: none** (every scenario prints it). The owner's real `~/.codex`, `~/.claude` and sign-in were not read or written.
Run one scenario: `python3 -I docs/probes/s28-codex-dynamic-tools-probe.py --only <gate|tools|call|resume|threads|args|side>`. Each takes about 1 s.

## Short answer

| Question | Answer |
|---|---|
| Can a Codex chat have our 3 tools as `dynamicTools`? | **Yes**, in `thread/start`. Only with `capabilities.experimentalApi: true` in `initialize`; without it Codex refuses: `thread/start.dynamicTools requires experimentalApi capability`. |
| Does the model get only our tools? | The model gets Codex's 6 built-in tool entries **plus** our 3. The 6 are there today without our tools (see Q3). |
| Does Thoth see each call, with a thread id? | **Yes.** Server request `item/tool/call` with `threadId`, `turnId`, `callId`, `namespace` (null), `tool`, `arguments`. |
| Does an undeclared tool name reach Thoth? | **No.** Codex answers the model itself (`unsupported call: <name>`). Only the 3 declared names can arrive. |
| Does our answer reach the model? | **Yes.** `contentItems[].text` becomes the `function_call_output`. `success:false` and a JSON-RPC error both work and the turn goes on. |
| Do the tools survive a restart and `thread/resume`? | **Yes.** `thread/resume` has no `dynamicTools` field and needs none: a new process resumes the thread with the same 3 tools. **Also when the new process did not opt in to experimentalApi**, and `item/tool/call` is still sent. New `developerInstructions` at resume are ignored (as S26 found). |
| Does Codex check the argument schema? | **Only that the arguments are JSON.** Extra keys (`scope`) and a 3000-byte text **reach Thoth as they are**: `additionalProperties:false` is not enforced. Rust must validate. |
| What else changes with experimentalApi on in a text-only chat? | One extra notification, `thread/readState/changed`. Reply keys, item keys and the other notifications are the same. The folder processes already run with it on (`workspace/config.rs`). |

## Q1. Is experimentalApi needed? (scenario `gate`)

- Without it: `thread/start` with `dynamicTools` fails, error `-32600`: `thread/start.dynamicTools requires experimentalApi capability`. With it: ok.
- `thread/start` **without** `dynamicTools` has the same result keys in both modes.
- `dynamicTools` and `DynamicToolCallParams` are only in the schema made with `generate-json-schema --experimental`. So the text-only process must send `capabilities: {experimentalApi: true}` in `initialize` (today `initialize_params()` has none; the folder process has it). **PR 3 must also change the text-only `initialize`.**

## Q2. Side effects of experimentalApi in a text-only chat (scenario `side`)

Same turn both ways, compared: `thread/start` reply keys, notification methods, item keys, turn keys. The only difference is the extra notification
`thread/readState/changed` (nothing in Thoth reads that name today, so it is ignored). The `initialize` reply is not compared (the probe does not keep it). PR 3 adds a test that the reader ignores it.

## Q3. What the model is given (scenario `tools`)

Tool entries in the request: `request_user_input`, `view_image`, `multi_agent_v1` (namespace: `spawn_agent`, `send_input`, `wait_agent`, `resume_agent`, `close_agent`),
`get_goal`, `create_goal`, `update_goal`, then ours: `memory_read`, `memory_search`, `memory_save` (type `function`, no namespace).
The same thread **without** our tools has the first six. So the six are not new in S28: they exist in today's text-only chats under the app's safe args.
They are out of S28's scope, but **Security may want a separate look** (`view_image` reads an image file by path; `multi_agent_v1` can start a sub-agent).
`developerInstructions` arrive as a `developer` message in `input` (the `instructions` field is not used), so the index text goes there like today.

## Q4. The call (scenario `call`)

- `item/tool/call` params keys: `arguments`, `callId`, `namespace`, `threadId`, `tool`, `turnId`. `arguments` is a JSON **object** (already parsed).
- Items on the stream: `dynamicToolCall` (`inProgress`, then `completed` with `success:true`, or `failed` with `success:false`), with `arguments`, `contentItems`, `durationMs`, `tool`, `namespace`.
- Our reply `{"contentItems":[{"type":"inputText","text":"…"}],"success":true}` → the next model request has `function_call_output` with that text.
  `success:false` → the text is passed on too (the item shows `failed`). A JSON-RPC **error** reply → the model gets the fixed text `dynamic tool request failed` (our text is not shown to it).
- A model call to `memory_delete` or `shell` (not declared): Codex answers `unsupported call: <name>` itself; **no server request reaches Thoth**. The turn goes on.
- A call whose `arguments` are not JSON never reaches Thoth: the model gets `failed to parse function arguments: …`.

## Q5. Resume (scenario `resume`)

A thread started with the 3 tools, the process killed, a new process, `thread/resume {threadId}` (no `dynamicTools`), then a turn where the model calls `memory_search`:

| New process | tools in the request | `item/tool/call` reaches Thoth | answer reaches the model |
|---|---|---|---|
| experimentalApi on | the same 9 | yes (`threadId` = the thread) | yes |
| experimentalApi **off** | the same 9 | yes | yes |

So the tool list is kept with the thread (Codex's rollout), and **cannot be changed or checked at resume**. Thoth's checks are therefore the answer side: every call is checked by `threadId` → a live chat,
tool name from the 3, arguments validated in Rust, `turnId` = the running turn. A resumed old chat started before S28 (no tools) simply has none.
Unverified: whether a tool list stored by an older Thoth build, with a changed spec, keeps the old spec (a stored spec is what the model sees; the answer side still only accepts the 3 names).

## Q6. Many threads in one process (scenario `threads`)

A second thread in the same app-server started without tools has no memory tools in its request. A call from thread A carries thread A's `threadId`. Thoth maps `threadId` to the chat and refuses an unknown or finished one.

## Q7. Arguments (scenario `args`)

The model sent `{"text":"a","scope":"all"}`: arrives as an object with keys `scope`, `text` (**extra key not removed**). A 3000-char `text`: arrives whole (3012 bytes).
Non-JSON text: never arrives (Codex refuses it itself). So Rust keeps the allow-list of keys and the `NOTE_CHARS`/query limits, as built in PR 1.

## What this means for the stories

- PR 3 (Codex wiring) is **go**: `dynamicTools` in `thread/start`, `experimentalApi:true` in the text-only `initialize`, Thoth answers `item/tool/call`. The fallback (Codex keeps the old suggestion path) stays only for a gate that cannot hold.
- Gate to build (fail closed): the call's `threadId` is a live chat of this engine, `turnId` is its running turn, `tool` ∈ the 3, `namespace` null, `arguments` an object with only the allowed keys. Anything else gets a JSON-RPC error. Codex does not enforce `callId` uniqueness (the id is the model's own), so Thoth refuses a reused `callId` within the thread (story line 134, Security item 17); the 3-per-turn limit counts every call.
- Security's gate conditions for PR 3 (G1 to G7): the thread must be a live chat started with the memory tools by this build; `turnId` is the running turn and no call after Stop or close; the 3 exact names with `namespace` null, checked in Rust; PR 1 `arguments()` check; **any tool item in the Codex stream that is not our own `memory_*` call taints the chat** (`view_image`, `multi_agent` results, `request_user_input`, goal tools); a gate failure gets a JSON-RPC error and a store refusal gets `success:false` with the fixed message only; a `callId` set per thread (a reused id is refused).
- Keep `--disable memories`; add no config for the tools.

## Not verified here (needs the 1 real Codex call, after the owner's go)

- That the real OpenAI model accepts our function tool specs and calls them (the fake model calls by script).
- Whether the real app-server, with a signed-in account, sends anything more around `item/tool/call` (the fake provider uses no account).

## Cleanup

All probe processes were killed (process group), the temp folder removed, the proxy sink and fake API closed.
