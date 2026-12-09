# S15: Providers — Claude text chats first

Status: probe · Owner: Engineering Lead · Date: 2026-12-06

## Goal and owner decisions

Thoth can use Claude alongside Codex while keeping the chat, Stop, saved history and permission boundaries understandable. The owner chose:

- The CLI handles its own login. Thoth stores no API key. Separate accounts use separate config directories. The application must use its own config directory and invoke the CLI's login, as OpenBot does.
- Thoth downloads a pinned version of its Claude runtime and verifies its SHA-256 before running it; it does not use the installed program for the product.
- First ship Claude in text-only chats. Folder chats come later and need Security approval before release.
- Add another provider only when it can match Codex's steer, usage and approvals. ACP is not part of S15.

## Architecture and PR layers

An `Engine` trait will expose start/resume, send/steer/interrupt, chat history, models and capabilities, and typed events for text, usage, completion, errors and approvals. A Codex adapter wraps existing behavior; a Claude adapter translates the pinned CLI's stream-json and control protocol. A private app-owned index maps provider and native session id to the app's chat. The API and lifecycle, including failure and cancellation, need design and Security review before migration. Never change existing Codex sandbox, config and approval checks while refactoring.

1. **PR 0:** this story and probe, with Security review.
2. **PR 1:** Engine trait and Codex adapter; existing behavior unchanged, existing tests pass.
3. **PR 2:** app-owned provider/chat index and safe migration; no lost chats or concurrent-write regressions.
4. **PR 3:** pinned and SHA-256 verified runtime, account configuration and CLI login, with Security review.
5. **PR 4:** Claude text-only adapter and UI, only after the capabilities and text-only isolation are demonstrated. Cover streaming, Stop, queue/steer, resume, usage and model/effort. A capability not proven must be surfaced as unavailable, not simulated as supported.
6. **Later:** Claude folder chats only after Security verifies process confinement, path restrictions and approval parity. Other providers must meet the owner's feature floor; ACP is excluded.

## Probe, 2026-12-06

The owner approved using the machine's existing CLI login for **this probe**, because that login did not work in a fresh `CLAUDE_CONFIG_DIR`. This is not the app's account design. Claude Code 2.1.332, `claude-haiku-5-5`, low effort, an empty temporary cwd, empty user/project/local setting sources, `--safe-mode`, an empty strict MCP config, empty tools, permission prompts off and a $0.50 cap **per CLI process** were used. An OS sandbox denied writes to `~/.claude` and `~/.claude.json`, except the unique resume project's directory. The temporary resume project had not existed before; its one generated session file and directory were removed after the test. No credentials were read or copied. Seven short user inputs were sent in the exploratory and recorded runs. During a later offline-test attempt, the old script was accidentally launched without a guard and timed out after five seconds; it may have sent up to four additional inputs, so the total may have exceeded the limit of ten. No further live prompts were sent. Its empty temporary directory was removed; no probe process remained.

| Thoth capability | Evidence from this probe | Status |
|---|---|---|
| Streaming | `stream_event` observed and baseline replied `OK` | Observed |
| Stop | `interrupt` control request returned success; result was `error_during_execution` | Observed; map interruption distinctly from other errors |
| Mid-turn steer | A second input submitted after a stream event returned **after** the counting answer, as a second result | Queue observed; mid-turn steer **not demonstrated** |
| Resume | Separate saved test session remembered `ZEBRA` on `--resume`; generated project deleted | Observed on installed CLI, not the pinned runtime |
| Usage | `result.usage` was present on success and interrupted result | Presence observed; fields and context-ring semantics not verified |
| Model / effort | `--model haiku --effort low` accepted; init reported `claude-haiku-5-5` | Model observed; effective effort and dynamic model list not verified |
| Text-only tools / MCP | Each observed init reported `tools=[]`, `mcp_servers=[]` | Observed for this run; not a confinement proof |
| Approvals / folder sandbox | Not probed; owner deferred folder chats | Unknown; Security gate remains |

After the probe, the script was hardened to deny writes under HOME except the temporary cwd and unique resume project, resolve and include both path forms, and terminate the resume process group. These changes passed offline checks but were not run against Claude. The resume path still checks init after the process completes; checking it while streaming remains a follow-up.

The initial `initialize` control request succeeded with `--setting-sources ''`; the observed CLI accepted that argument. `--safe-mode` does not disable administrator-managed policy and managed-plugin hooks, per the CLI's own help; their absence was not independently proven. `--tools ''` and empty strict MCP do not by themselves prove process-wide denial of file reads. The CLI control protocol is not a stable public interface. The resume command uses one-shot text input; stream-json resume and the exact script's combined resume path still require verification. See `docs/probes/s15-claude-probe.py`; the original research is in `Shared/team/agent-workspace/S15-providers-research.md` (outside this repo).

## Acceptance criteria and risks

- [ ] Verify real mid-turn steering or explicitly keep queue behavior and obtain an owner decision before release; do not claim feature parity.
- [ ] Confirm usage fields, context limits, supported model/effort options and the pinned runtime's behavior using bounded probes.
- [ ] Security reviews credential isolation, managed settings/hooks, tools and MCP, session cleanup, index permissions, atomic writes and process shutdown. Before PR 3–4 ships, require HTTPS download and SHA-256 verification before chmod/exec, a minimal environment allowlist, and an OS sandbox protecting HOME_DENY, app data and other accounts.
- [ ] Preserve existing Codex chats and approvals through the adapter/index changes. Unknown control requests fail closed; interrupted messages cannot be lost.
- [ ] Folder access remains disabled for Claude until its sandbox and approval checks meet Security's rules; CLI Bash sandbox alone does not confine built-in file tools.
- [ ] Review applicable Anthropic terms for the intended CLI-login integration before shipping; the probe is not a policy determination.

## Saved Claude chats & current limits (2026-12-09)

- **Persistence & resume:** Saved Claude text chats rely on the pinned CLI's session JSONL (`--session-id` on new chats, `--resume` on saved chats, never `--fork-session`) stored under a fixed, private (`0700`), empty, Seatbelt write-denied `cwd` (`<account>/cwd`) with child-only `umask(0o077)` and `cleanupPeriodDays: 36500` in `TEXT_SETTINGS`. The chat is added to `ChatIndex` (identity metadata, archived state, and optional custom title) immediately before its first message is sent.
- **Lazy open & pool:** `chat_open` reads bounded user/assistant text history directly from the FD-verified JSONL without starting a process (works signed out) and accepts only the 3 pinned models (`claude-opus-5-5`, `claude-sonnet-5-5`, `claude-haiku-5-5`). The first `chat_send` (and sends after 60-minute idle close, `chat_release`, or LRU eviction) resumes via `--resume`. Up to 3 processes run concurrently; a 4th chat evicts the longest-idle non-answering session and refuses (`claude_max_chats`) only when all 3 are answering.
- **Rename, archive & delete:** Because the Claude CLI has no rename/archive command, custom titles and `archived` flags are stored atomically in `ChatIndex` (`0600`, lock-serialized) without modifying session JSONL files. Rename, Archive, Unarchive, and Archived listing (`chat_list { archived: true }`) all work signed out and without starting a Claude process; archiving an open Claude chat closes any live session and blocks reopen/send until unarchived. Delete stops/reaps any running session, unlinks only `<session_id>.jsonl` and exact `<session_id>.*` regular sidecars via verified dirfd (`unlinkat`, no symlinks, no `remove_dir_all`), and removes the index entry for either active or archived chats (missing files do not block deleting; non-`NotFound` failures keep the index entry).
- **Model of an empty chat:** A Claude chat with no message yet can take another Claude model in the same pane: `chat_new { engine: "claude", model, replace: <old chat> }` makes the new chat first and then lets the empty one go, under the same turn claim as the way back to Codex (`Turns::claim_empty`). A send that comes meanwhile is `busy` and writes nothing; if the new chat cannot start, the old one stays as it was. At three Claude sessions answering, the swap is refused (`claude_max_chats`) like any new chat.
- **Current limits:** Folder chats, mid-turn steering, context ring/usage parity, and changing the model of a Claude chat that already has a message remain unavailable for Claude in this version. Non-macOS hosts remain unsupported for spawning the pinned Claude runtime.
