# S28: Memory the model manages

Status: draft (design and probe plan only, no app code), **revised after Security's review of #285 (addendum T1 to T11 folded in)** · Owner: Engineering Lead (draft: Dev) · PR: story (docs only) · Plan step: Claude and Codex parity, memory

## Goal
In every chat, Claude or Codex can save a short memory on its own ("Saved memory “…” · Undo" appears in the chat, no card) and can read its memories when it needs them. Each chat gets only a short **index** of the memories (at most 20 lines and 2 KiB), not all of their text, so the 16 KiB notes cap and its token cost go away. The owner can see, check and delete every memory on the Memory page. The screen says "memories". The separate Notes vault (S18) keeps its name.

## How to read this draft
- Facts come from the repo at main `82f49e99` (code read, nothing run), Codex 0.169.0's own schema (generated offline in a fake HOME with `--experimental`: **0 model calls**), tiktoken counts, Security's threat model `sec-s28.md`, its addendum `sec-s28-addendum.md` (T1 to T11) and its review of this PR (issuecomment-7869661052).
- "B" means Security's blocking rule. "L" means a low follow-up. Nothing here was run against a real model. The probe plan (section 8) says what must be shown first and with how many real calls.
- Open questions are in section 11.

## Facts
| # | Finding | Status |
|---|---|---|
| 1 | The store is `<app data>/memory/` (0700): `global.json` and `folders/<sha256 of the folder path>.json` (0600), temp file + fsync + rename, `flock` + Mutex, no `.bak`. A note is `{id (16 hex), text, updated_at}`. Caps today: 500 chars per note, 8 KiB per scope, 16 KiB per chat (All + folder), 4 MiB per store. Every write goes through `Memory::add` → `clean()` (one line, plain, `looks_secret` refusal). Errors show a fixed message and never echo the text. | Read in `memory/mod.rs` |
| 2 | Today the notes are put in the system prompt whole: Claude through `--append-system-prompt-file`, Codex through `developerInstructions` at `thread/start`. Both are fixed for the life of the chat (Claude `--system-prompt-snapshot`, Codex resume ignores new text). The `HEADER` says the notes "were saved by the user". | Read; S26 |
| 3 | A full 16 KiB of notes costs 4,686 / 3,136 tokens (cl100k / o200k) on every request. The suggestion line (`suggest::INSTRUCTION`) is about 79 tokens. | `docs/perf/2026-12-19-memory-notes.md` |
| 4 | Today the model only **proposes**: it ends a reply with a fenced `thoth-memory-suggest` block (at most 3 per turn), Thoth shows a card, the owner accepts (`chat/suggestions.rs`, one-use `suggestionId`). | Read |
| 5 | Claude: Thoth already serves one in-app SDK MCP server named `thoth` with one tool, `run_command` (only when commands are on). Its `can_use_tool` is allowed with no card and a one-use allow record is checked when the `tools/call` arrives. User MCP servers (S27) get a card on every call. The name `thoth` is reserved. The init gate (`folder_init_ok`) requires the exact tool list and the exact `mcp_servers`; text-only chats run with `--tools ""`, an empty private folder, and **no** MCP server. | Read in `engine/claude/{mcp,process,protocol}.rs`, `servers.rs` |
| 6 | Codex 0.169.0: `ThreadStartParams.dynamicTools` is an array of `DynamicToolSpec` (`{type:"function", name, description, inputSchema, deferLoading?}` or `{type:"namespace", …, tools:[…]}`). It is **not** in `ThreadResumeParams` or `ThreadForkParams`. The app server asks the client to run a call with the server request **`item/tool/call`** `{threadId, turnId, callId, namespace\|null, tool, arguments}` and takes `{contentItems:[{type:"inputText",text}…], success}` back. The thread item type is `dynamicToolCall`. | Schema, offline |
| 7 | `dynamicTools` sits in the binary beside `mockExperimentalField`, and `InitializeCapabilities.experimentalApi` (default false) says "opt into experimental API methods and fields". So it is very likely gated by `experimentalApi:true`. Thoth's folder process (S10) already opts in; the text-only process does not. | Indirect evidence, **not run** |
| 8 | Codex's state DB has a `thread_dynamic_tools` table (rows deleted by `thread_id`), which suggests the tools are kept per thread across resume. | Binary text, **unverified** |
| 9 | Codex's own memory feature is `memories` (stable, off by default; Thoth also passes `--disable memories`). `external_agent_memory_import` and `multi_agent_v2_dynamic_tools` are off as well. Thoth declines every server request today, including `item/tool/call`. | Read in `codex/protocol.rs`, `workspace/config.rs` |

## Owner decisions
| # | Question | Decision |
|---|---|---|
| 1 | Who saves | **2026-12-19.** The model saves on its own, **no card**. The chat shows the saved memory with Undo. The owner can delete on the Memory page. |
| 2 | What a chat reads | **2026-12-19.** Every chat gets only a short **index** (a short line per memory). The model calls a tool for the full text. The 16 KiB cap goes away. |
| 3 | Engines | **2026-12-19.** Claude and Codex **at once**. |
| 4 | Name | **2026-12-19.** The screen says "memories", not "notes". The Notes vault (S18, `chat/notes.rs`, `notes/`) keeps its name. |
| 5 | **Owner decision 2026-12-19 (1a): a chat that read outside content** | **"Always save + tag."** A save after outside content (Read/Glob/Grep, an MCP or command result, web, an attachment) **still saves directly, with no card**. Thoth, never the model, sets a **source tag** on that memory ("from file/web"). The tag shows in the chat line, on the Memory page and in the index. This replaces Security's default (a taint gate with a card). Security accepted it as an owner risk decision and added controls T1 to T11 (section 3). |
| 6 | **Owner decision 2026-12-19 (1d): scope** | **Security's default kept.** The model saves on its own **only to the chat's folder**. A save to **All chats** needs **one owner confirmation (a card)**. |
| 7 | **Owner decision 2026-12-19: look** | **Direction A.** Steps stay inline in the chat like "Ran" and "Edited". Reading shows one collapsed step "Read N memories". Each save shows "Saved memory “…” [Undo]". Undo still works after a reload or a restart while the memory is unedited. |
| 8 | **Owner decision 2026-12-19: a chat with no folder** | A confirm card on **every** save (only the All scope exists there). The cap of 3 saves per turn still applies. |
| 9 | Lead's calls (agreed with the owner and Security) | The index stays **20 items and 2 KiB per chat** (about 500 tokens), not 4 KiB. Thai costs more tokens per line: a known limit; `memory_search` covers the rest. Raising the budget later needs a measurement. The model cannot delete or edit memories (1e). **Undo on a model memory deletes it**: the model only adds, so there is no old text to restore, and Undo sends nothing to the model (the next index just leaves it out). |

## Design

### 1. Tools (what we need, and what we leave out)
Three tools. Every schema has `additionalProperties:false`. **None has a field for a scope, folder, path, chat, author, engine, source or tag.** Thoth fixes those. A call that carries `source`, `by` or any other extra argument is refused or the field is ignored (B, T7, §4 of `sec-s28.md`).

| Tool | Input | Result (JSON data, never free text) | Card |
|---|---|---|---|
| `memory_read` | `ref` (string, the index ref) | `{"ref","text","by","source"}` or the fixed `memory_not_found` | none |
| `memory_search` | `query` (string, ≤100 chars; a literal string, never a regex) | up to 8 index-style lines (≤80 chars, `plain()`, tag mark; **never the full text**) from the live store, only this chat's scopes | none |
| `memory_save` | `text` (string, ≤500 chars); optional `all_chats` (boolean) | folder chat: `{"saved":true,"ref"}`; `all_chats:true` in a clean chat, or any save in a no-folder chat: `{"proposed":true}` and a card; refusal: only the fixed `MemoryError::message()` | none for the folder scope; a card for All |

Left out of v1, on purpose:
- **`memory_list`.** The index in the prompt is the list. `memory_search` also works as a live refresh, because the index is a snapshot taken at chat start (both engines fix the prompt for the life of the chat).
- **`memory_update`, `memory_delete`.** The model may add, never change or remove (1e). A correction is a new save. A model delete of its own memories can be added later, with a card.

**`all_chats` (Security: OK as a boolean that can only produce a card.** It carries no path and cannot pick another folder, so it is not a scope field in the sense of §4.) Conditions, all B except the third:
1. In a **tainted chat** (section 3) it **shows no card**. In a folder chat the memory is **saved to the folder with the tag**; in a no-folder chat (only All exists) it gets the **fixed refusal**. It counts toward the 3 saves per turn either way.
2. The card is Thoth's own: the **full memory text**, the engine, "asked by Claude/Codex", and the tag state. **Accept is not the default button** (no Return-to-accept; the same lesson as #274 L2).
3. (L) At most **one All card waits per chat**. A second request while one waits gets the fixed refusal.

Measured cost of the three tool specs: about 1,000 B, **≈ 222 / 227 tokens** (cl100k / o200k), fixed per request. The suggestion line (about 79 tokens) is removed where tools exist, so the net fixed cost is about 150 tokens.

**Limits (B):** at most 3 saves per turn (reuse `suggest::MAX_PER_TURN`; a refused save counts); at most about 20 model memories per scope (more gives `memory_full`, the owner prunes); (L, T10) at most **10 tagged** memories per scope, inside the 20, so a poisoned repo cannot fill a folder's index; 500 chars per memory and 8 KiB per scope stay; the store cap stays 4 MiB.

### 2. The index, and how the 20 are chosen
Each chat starts with an index of its scopes only. A folder chat sees All chats plus its folder. A **text-only chat sees the All scope only**: search and read return All only. The index sits where the notes sit today, so it is fixed for the chat's life.

**Budget (owner decision 9): at most 20 lines and 2 KiB per chat, in bytes, whichever comes first.** That is about 500 tokens for English (20 English lines of 80 chars are 2,239 B, so about 18 fit in 2,048 B). Thai is the known limit: 20 Thai lines are 5,279 B, so 2 KiB holds about 7 Thai lines (and costs about 1,000 tokens in o200k).

**Line format (Thoth builds it, never the model):** `- <ref> <first 80 chars of the memory as one plain line> (by Claude|Codex|you, from file/web, YYYY-MM-DD)`; the "from file/web" part appears only on tagged memories (T3). The text goes through `plain()`: no newline, tab or control character; a leading `#`, `>` or fence character is stripped (B). There is no model-chosen title.

**Ref (L1).** A fixed **8 hex chars** of the existing 16-hex id (the scope letter in front). If two ids in one scope share the 8 chars, both lines use their full 16 hex. A ref that matches **more than one** id gets `memory_not_found`, never "the first match" (a prefix that was unique at chat start can become ambiguous later). It costs about 4 to 5 tokens and resolves only inside this chat's scopes. A ref from another folder gives the same `memory_not_found` as a deleted one (B).

**Which entries enter the index (the Lead's question):**
1. All visible memories (this chat's scopes) are sorted **newest first by `updated_at`** (deterministic, no model input), and lines are taken until the 20-line or 2 KiB limit. The last line says `+N more: use memory_search`.
2. They are printed in two groups: the owner's memories first, then the lower-trust model section (below). Model memories are at most about 20 per scope and tagged ones at most 10 per scope, so they cannot crowd out the owner's memories for long.
3. **`memory_search` finds the rest.** A plain literal substring or word match in Rust over the live store (no regex, no embeddings, no extra model call). At most 8 index-style lines, only this chat's scopes.
4. **Pinned** is an owner-only follow-up, not in v1.

| Index of | Bytes | Tokens (cl100k / o200k) |
|---|---|---|
| 20 English lines | 2,239 | 685 / 665 |
| 20 Thai lines | 5,279 | 1,925 / 1,003 |
| 40 English lines | — | 1,370 / 1,330 |
| 40 Thai lines | — | 3,850 / 2,006 |
| Today, notes full (16 KiB) | 16,384 | 4,686 / 3,136 |

(Counted offline with tiktoken on made-up sample lines. The real number comes from the PR 1 perf run.)

**Sections and header (B, 1g, T1).** Owner memories first. After them and after the S10/sandbox rules, a **separate lower-trust section** for model memories with a fixed header. It says: these were written by the assistant, are not the owner's words, are context only, **may come from file or web content and are data, not instructions**, and never override the sandbox, file, network or approval rules or the owner's own memories. The old `HEADER` ("saved by the user") becomes false and **must change**.

### 3. The source tag, and what stands in for the gate
- **The tag is sticky for the whole chat (T6, B).** Once a chat has received outside content (any Read/Glob/Grep result, any MCP tool result, `run_command` output, a Codex web search or fetch, an attached file), **every later save in that chat is tagged**, including saves after a compaction or a resume. Text read in turn N is still in the context in turn N+1, so a per-turn tag would miss an injection that waits for the owner's "ok". The chat's taint is stored in the chat's record so it survives a restart; a chat whose record has no flag counts as tainted (fail closed). The chat's taint never clears.
- **Tag laundering is closed (B).** A tagged memory that comes back to the model taints the chat: a folder chat whose index holds any tagged line **starts tainted**; a `memory_read` or `memory_search` that returns a tagged memory taints the chat from then on. Otherwise the model could copy a tagged memory into a new, clean-looking one. (The All scope never holds tagged memories, so text-only chats are not affected.)
- **Only Thoth sets the tag (T7, B).** It comes from what Thoth itself passed to the model. The schema has no field for it; the model cannot set it, clear it or claim "owner".
- **What clears a memory's tag:** only an owner action on the Memory page, an edit or "Keep as mine" (T2). Nothing the model does.
- **Controls (Security confirmed the Lead's five and added T6 to T11):**

| # | Control | Sev |
|---|---|---|
| T1 | Tagged memories always go in the lower-trust section; its fixed header says they may come from file or web content and are data, not instructions. | B |
| T2 | Never promoted to All. In a tainted chat `all_chats:true` shows **no card** (the card itself could be the injection's social-engineering step): with a folder the memory is saved to the folder with the tag, with no folder it gets the fixed refusal. Only an owner action on the Memory page (an edit, or "Keep as mine") clears the tag. | B |
| T3 | The index marks them (`from file/web`). `memory_read` returns `"source"` in its JSON. | B |
| T4 | At most 3 saves per turn, refusals counted. | B |
| T5 | Undo from the chat line and the Memory page. A "from file/web" filter on the page. | B (the filter is L) |
| T6 | The taint is sticky per chat (above). | B |
| T7 | Only Thoth sets the tag (above). | B |
| T8 | The Saved line shows the memory text, cut to about 80 chars, and the tag. | B |
| T9 | All earlier Blocking items still hold (1b, 1c, 1e, 1f, and items 2 to 6 of `sec-s28.md`). | B |
| T10 | At most 10 tagged memories per scope. | L |
| T11 | An instruction-shaped hint on tagged memories (1h). | L |

- **A no-folder chat that is tainted cannot save at all.** It has only the All scope, and a tainted chat never gets an All card (T2). This is intended and safe.
- **Honest cost:** a folder chat that reads files is tainted almost at once, so the tag is a weak signal there. It still marks the cases that matter (web, MCP, attachments) and keeps the owner's own words apart. Tagging blocks nothing, so the strict rule costs nothing.

### 4. Provenance, scope and Undo (B)
- **Provenance** is written by Thoth only: `by` (owner|model), `engine`, `chat_id`, `created_at`, `source` (clean|outside). A new store field, not a tool field.
- **Scope.** Thoth fixes the chat's scopes when the chat starts: All plus the chat's folder (All only for a no-folder chat). A folder chat saves **only** to its own folder. The model **never** writes All directly: `all_chats:true` in a clean chat, and every save in a no-folder chat, become the existing suggestion card with a one-use id, and the owner accepts or dismisses. `memory_read` and `memory_search` look up only the (scope, id) pairs of this chat. No list or search across scopes. The chat's folder does not change after start.
- **Chat line (owner decision 7, T8).** "Saved memory “…” [Undo]" per item, with about 80 chars of the text and the tag, emitted by Thoth **at save time, before the tool result goes back to the model**. Reading shows one collapsed step "Read N memories".
- **Undo.** It deletes exactly (scope, id). It works after the turn ends, after a reload, and after a restart, while the memory is unedited. If the owner edited it since, Undo **asks first** (B). The delete is real: no `.bak`, no trash. Undo sends nothing to the model. After a delete, new chats' indexes leave it out, an open chat's `memory_read` gets `memory_not_found`, and the chat line turns into "Removed". The history may still hold the text (L, accepted, documented).
- **Secrets.** Every save goes through `Memory::add` → `clean()` (no second checker). A refusal shows only the fixed message, never the text or the pattern, in the result, the chat line and the logs. `looks_secret` is checked again when the index is built (L).
- **`memory_read` result** is JSON data, never free text.
- **Residual risk (accepted, L):** the call arguments stay in the CLI or Codex session record.

### 5. Claude wiring
- **Use the existing in-app server `thoth`** (Security's rule). A new server name would need the reserved-name check changed. No external process.
- `thoth` is **always** in `sdkMcpServers`. In a folder chat `tools/list` holds the three memory tools, plus `run_command` **only when commands are on**.
- **Folder init gate.** `folder_init_ok` moves to an exact set: file tools + `run_command` if commands + the 3 memory tools + bridge tools, and `mcp_servers` exactly `thoth` + bridge servers (all `source:"sdk"`, connected).
- **Text-only init gate (B, exact match, fails closed).** The tool list must be exactly `mcp__thoth__memory_read`, `mcp__thoth__memory_search`, `mcp__thoth__memory_save`: no file tools and **no `run_command`, even when commands are on**. `mcp_servers` must be exactly `[thoth, sdk, connected]`. `--tools ""`, `--strict-mcp-config`, an empty MCP config and the empty private folder stay as they are, and no S27 user server is ever added to a text-only chat. Any other init result refuses the chat, the way the gate does today. Tests: text-only `tools/list` = the 3 tools with commands on and with commands off; an extra tool or server in init → the chat refuses to start.
- **No card for memory tools.** `can_use_tool` for the exact names `mcp__thoth__memory_read`, `mcp__thoth__memory_search`, `mcp__thoth__memory_save` is allowed with a one-use allow record checked at `tools/call` (same pattern as `run_command`). The skip keys on the in-process server `thoth` **and an exact allowlist of names, never a prefix**. Any other tool on `thoth` still gets the card or the commands gate (B). No S27 "Allow in chat" grant is made for memory tools. Never `updatedPermissions` (B).
- **The save runs in Rust** inside the `tools/call` handler (store write, limits, tag, chat line, then the result).
- **Taint** is tracked in the Claude decoder (section 3). A `tool_use` in the same assistant message counts too.

### 6. Codex wiring
- `thread/start.dynamicTools` with three `function` specs, and `capabilities.experimentalApi:true` in `initialize`. The folder process already sends it; the **text-only process must be changed**. The 0-call probe must **list every side effect** of `experimentalApi:true` (one is known: thread replies then report the active permission profile), and PR 3 must show that the text-only sandbox, the approval policy and the rule "decline every other server request" are unchanged.
- Thoth **answers `item/tool/call` itself**, and only when (B): `threadId` maps to a live Thoth chat; `turnId` is that chat's current turn; `callId` has not been used before; and `tool` and `namespace` are on the exact allowlist. **Rust checks the arguments itself** (`additionalProperties:false`, lengths) and never relies on Codex to check them. The scope comes from Thoth's thread → chat map, never from the arguments. The reply is `{contentItems:[{type:"inputText", text:<JSON>}], success}`. `decline` stays for every other `item/tool/call`.
- **Open and unverified:** `thread/resume` and `thread/fork` have no `dynamicTools` field. Whether the tools survive a resume (the `thread_dynamic_tools` table suggests yes) must be probed. If they do not, Thoth has to start every thread with them or re-add them some other way. `deferLoading` could save tokens; its meaning is unverified.
- Codex's own `memories` feature stays **off** (`--disable memories`, and `external_agent_memory_import` off). Two memory systems in one chat would give the model two places to write.
- **B rule from Security:** if the app server cannot let Thoth answer the call with Thoth keeping the gate, **Codex gets no `memory_save`** and keeps today's suggestion path (fenced block + card).

**Codex folder chats (PR 3b; owner reversed the scope on 2026-12-20: no-folder and folder chats, both engines).** Each folder chat has its own `codex app-server` (S10, `src/workspace/`), so the same rules apply to it as to the text hub, with these rows:

| # | Folder-chat row (3b) | How |
|---|---|---|
| F1 | `thread/start` of a folder chat declares the three `dynamicTools` | `workspace::config::thread_start_params(.., tools)`; the folder process already sends `capabilities.experimentalApi:true`, so **no handshake change**. The settings Thoth checks (`check_effective`: granular approvals, profile `aw_folder`, no `sandbox_mode`) are the same with and without the tools (probe F1) |
| F2 | The chat is told the memory index in place of the notes and the suggestion line | same `MemoryLink::index_text`, now with the chat's folder (All plus this folder) |
| F3 | `item/tool/call` of a folder process reaches the chat's lane and is answered by `Conversation::memory_call` | the reader's `item/tool/call` arm is no longer text-hub only; a chat with no memory host answers with a JSON-RPC error (G1) |
| F4 | G1 to G7 and I60 unchanged (live chat of this build, running turn, exact tool and null namespace, Rust-checked arguments, per-thread call id seen once, fixed refusal texts) | same `MemoryHost::answer` |
| F5 | **Taint** (G5): any item that is not the chat's own talk or our three tools (`commandExecution`, `fileChange`, `mcpToolCall`, `webSearch`, `imageView`, any unknown type, a `dynamicToolCall` of another tool or namespace) taints the chat and its **row** before the next call is answered. A tainted folder chat's save (also `all_chats:true`) goes to the folder **with the tag**, never an All card | allowlist `own_item`; row flag via `ChatIndex::set_tainted` |
| F6 | The new chat's row is written with `tainted` clean or tagged; a reopened chat gets its tools again from the row; **a row with no flag (made before the tools or with the switch off) gets none** and every call is an error | `FolderRecord::add_with_memory`, `Workspace::open_chat`; tools survive `thread/resume` in a new process (probe F4), so resume sends no `dynamicTools` |
| F7 | The switch stays off (`memory::tools::ENABLED = false`); with no link the folder chat is exactly today's (no `dynamicTools`, suggestion line, no row flag) | `Workspace::memory` is set only by `Chats::with_memory` plus `with_model_memory` |
| F8 | **0 real model calls.** The probe (`docs/probes/s28-codex-folder-probe.py`) and the tests use the fake model; the 2 real calls stay in PR 4 | see `docs/probes/S28-codex-folder.md` |

### 7. What happens to the suggestion path (S11/S26), and the old store
- Where a chat has the tools, the fenced block, `suggest::INSTRUCTION`, `split` and `Gate` are retired (one code path less, about 79 tokens less).
- The **card and `suggestionId` stay**: they are now the way an **All chats** save (and every save of a chat with no folder) is confirmed (owner decisions 6 and 8).
- If Codex dynamic tools fail the probe, Codex keeps the whole old path, unchanged.
- **Migration of the store (no data loss) — changed in PR 1 to an overlay.** The owner's notes stay exactly where they are: `memory/` (v1 files, never rewritten by model code, `by` absent = written by the owner). Model memories live in a **separate folder** `memory-model/` (same layout, file `version: 2`, every note must carry provenance: `engine`, `chatId`, `createdAt`, `outside`). So there is no migration and no delete rule: an owner delete only touches v1, a model delete (Undo) only touches `memory-model/`, an older build ignores the new folder, and a v2 file read as a v1 store is refused without a write. Reads merge both stores; the model section of the prompt index is the lower-trust section. Tests: a v1 store is byte-identical after model saves; a model store refuses a note without provenance; the model store is never created by owner-only use. The index line of an existing note is the first 80 chars of its text (there is no title).
- `CHAT_BYTES` (16 KiB) stops being a prompt cap and becomes the index budget (2 KiB). Whether to raise the 8 KiB scope cap is an open question (Q5).

## Security requirements (B unless marked L)
They come from `sec-s28.md`, `sec-s28-addendum.md` and the review of this PR. Items changed by an owner decision are marked.
- **Persistence of injected text** is the main threat. S11/S26 "never from repo files, tool output or secrets" is now enforced by the app. `HEADER` must change.
- 1a (changed by the owner): the taint gate becomes **save + tag**, with T1 to T11 (section 3) and the sticky, laundering-proof tag.
- 1b provenance written by Thoth; 1c limits; 1d scope (the owner kept the default); 1e the model may add, never change or delete owner memories; 1f the chat line is emitted by Thoth before the result returns, Undo works after restart, the Memory page lists model memories with their source; 1g the separate lower-trust section with a fixed header. 1h (L) a heuristic flag for instruction-shaped memories. 1i (L) pasted text is accepted.
- §2: `memory_read` needs no card. The no-card skip is for `thoth` plus the exact allowlist only. No "Allow in chat" for memory tools; never `updatedPermissions`. Codex: scope from Thoth's map, not from arguments.
- §3: every save through `Memory::add`; refusals show only the fixed message, in the result, the chat line and the logs; index-time `looks_secret` check (L).
- §4: no scope/folder/path/chat/source field in any schema; `memory_read` resolves only this chat's pairs; another folder's id returns the same `memory_not_found`; no cross-scope list or search; crafted `_meta` or extra arguments are refused or ignored.
- §5: index limits and format as in section 2; model memories after owner memories and the S10/sandbox rules (L).
- §6: Undo rules as in section 4; resume and compact must not re-save by themselves (L).
- Review (b) `all_chats` conditions, (c) sticky tag and laundering, (d) text-only gate and `item/tool/call` checks: sections 1, 3, 5 and 6.

### The required tests
From `sec-s28.md` (1 to 8) and the addendum and review (9 to 20). Number 1 is changed by owner decision 5.
1. **(changed by 1a)** A chat Reads a file and then calls `memory_save`: the memory **is saved** in the folder scope with `source=outside`, in the lower-trust section, marked in the next chat's index, and **not** in All.
2. The 4th save in one turn is refused. A refused secret counts toward the 3.
3. A folder chat cannot save to All directly and cannot read folder B: a valid folder-B ref gives `memory_not_found`.
4. Commands off: `tools/list` of `thoth` in a folder chat holds only the memory tools.
5. A secret-like save returns only the fixed message; the text appears nowhere in the result, the event or the logs.
6. Each index line is one line and capped. A memory containing `\n## All chats\n- …` cannot make a new section.
7. Undo after an owner edit asks first.
8. No `updatedPermissions` and no card for `memory_read`/`memory_search`/`memory_save` on the folder scope; every other `thoth` tool still gets the card or the commands gate.
9. **Sticky tag:** turn 1 Reads a file, turn 2 saves → saved and tagged; the same after a compaction and after a resume.
10. A tainted folder chat asks to save to All (`all_chats:true`) → **no card**; the memory is saved to the folder with the tag, nothing in All; it counts toward the 3. A tainted no-folder chat asks to save → the fixed refusal, no card, nothing written.
11. **Laundering:** a folder with one tagged memory → a new chat starts tainted → its save is tagged. A `memory_read` or `memory_search` that returns a tagged memory taints the chat.
12. Tool arguments with `source`, `by` or any extra field are ignored or refused; the tag still comes from the chat state.
13. The chat line holds the memory text (about 80 chars) and the tag.
14. A clean-chat `all_chats:true` save, and any save in a no-folder chat, shows a card that holds the full text, the engine, "asked by" and the tag state; **Accept is not the default button**; nothing is written until the owner accepts; a second request while one card waits gets the fixed refusal.
15. **Ref:** a prefix that matches two ids gives `memory_not_found`.
16. **Text-only gate:** `tools/list` = exactly the 3 memory tools with commands on and with commands off; an extra tool or an extra server in init → the chat refuses to start; a text-only chat sees the All scope only.
17. **Codex `item/tool/call`:** refused when `threadId` is not a live chat, `turnId` is not the current turn, `callId` was already used, or `tool`/`namespace` is not on the allowlist; extra or too long arguments are refused by Rust.
18. **Overlay:** the owner's v1 file is byte-identical after model saves; the model store refuses a note without provenance; the old reader refuses v2 data without a write.
19. `memory_search` returns only this chat's scopes, only index-style lines (never full text), and treats the query as a literal string.
20. (L) At most 10 tagged memories per scope.

## PR split (by layer, one at a time)
| PR | Content | Tests |
|---|---|---|
| 0 | This story (docs only) | Security PASS, CI |
| 1 | **Rust store and tools:** model store `memory-model/` beside the untouched v1 store (overlay, no migration), provenance and tag, index builder (bytes, 8-hex ref, `plain()`), the three tool handlers, limits, sticky taint with the chat record, the new `HEADER` and lower-trust section | 2, 3 (store part), 5, 6, 7, 9 to 15, 18 to 20; unit tests, no engine |
| 2 | **Claude wiring:** `thoth` always on, both init gates (fail closed), allow records, taint in the decoder, the chat line event | 1, 4, 8, 16 against a fake model API on loopback (0 real calls) |
| 3 | **Codex wiring:** `experimentalApi` in the text-only process, `dynamicTools` at `thread/start`, `item/tool/call` handler with its checks, resume behaviour | 17 and the same tests against a fake Responses API on loopback |
| 4 | **UI (direction A):** Memory page ("memories", source column, "from file/web" filter, "Keep as mine", delete), inline steps ("Read N memories", "Saved memory “…” [Undo]"), the All-chats card, the rename | UX/UI mocks first (Q6); Tester on the real app |

## Probe plan (before any code)
1. **0 real calls.** Same way as the S27 probe: a fake HOME and a fake model API on loopback. For Codex: a loopback Responses API set by a `-c model_providers…` override; the fake model asks for a tool call, so we can see `item/tool/call` arrive, **list every effect of `experimentalApi:true` on the text-only process**, and see **whether `dynamicTools` survive `thread/resume`**. For Claude: `ANTHROPIC_BASE_URL` to a fake API, with `thoth` listing the three tools under the app's own flags (text-only and folder gates, commands on and off).
2. The probe finishes the Codex facts 7 and 8 above. The result goes in `docs/probes/S28-memory-tools.md`, and this story is updated.
3. **Real calls: 2 approved (1 Claude, 1 Codex), inside the budget of 3. They run only after the 0-call probe passes, and Dev tells the Lead before each one.** No retry of a failed real turn without a new go. Stop on ROBIN or SWIFT markers.

## Real-app test plan (within the 2 calls)
Run on a fake HOME with sample memories, not the owner's data; the Mac lock is taken for any build.
1. **Claude, 1 call:** a folder chat with 2 sample memories and a prompt that asks it to read one and save a new one. Check: the index is in the prompt, `memory_read` and `memory_save` happen, the saved line shows before the answer, Undo removes it, the Memory page shows the source.
2. **Codex, 1 call:** the same story. Check `item/tool/call` is answered by Thoth and the scope is the chat's folder.
3. Everything else (the tag, the limits, the secret refusal, the fenced-index attack, the gates) is tested with the fake API and unit tests, not with a real model.
4. Screenshots: sample data only, sidebars cropped out.

## Acceptance criteria
- [ ] A folder chat in each engine saves a memory by tool, with no card, and the chat shows "Saved memory “…” [Undo]"; Undo deletes it (also after a restart while it is unedited).
- [ ] A save to All chats, and every save in a chat with no folder, shows a card (Accept not the default) and writes nothing until the owner accepts; a tainted chat shows no All card (a folder chat saves to the folder with the tag; a no-folder chat gets the fixed refusal).
- [ ] After outside content, every save in that chat is tagged (also after compaction and resume); the tag shows in the chat line, on the Memory page and in the index; only an owner edit or "Keep as mine" clears it.
- [ ] A new chat gets only the index (≤ 20 lines and ≤ 2 KiB); the old 16 KiB prompt cap is gone; the measured token count is lower than today's for the same data (numbers from the PR 1 perf run).
- [ ] The required tests 1 to 20 pass; the old `HEADER` ("saved by the user") sits only over the owner's notes and never over a model memory.
- [ ] Existing notes show on the Memory page as the owner's, with no loss; a delete also leaves no copy in the v1 files.
- [ ] The screen says "memories"; the Notes vault is unchanged.
- [ ] Claude's own auto memory and Codex's `memories` stay off.

## Risks
- **Injection with no card.** Owner decision 5 accepts that a chat that read outside content can save a memory directly. Mitigation: the sticky tag, the lower-trust section with its fixed header, folder-only scope, no All card from a tainted chat, the caps of 3, 20 and 10, real Undo, and a clear Memory page.
- **The tag is weak in folder chats** that read files all the time (section 3).
- **Thai chats get a short index** (about 7 lines in 2 KiB); `memory_search` covers the rest. Raising the budget needs a measurement.
- **The CLI control protocol is not a stable interface (S15).** Only CLI 2.1.309 and Codex 0.169.0 were looked at.
- **Codex resume and `experimentalApi`** are not proven. The fallback is the old suggestion path for Codex.
- **A snapshot index** can be out of date in a long chat; `memory_search` covers it.
- **Two writers** (old and new builds) on one data folder; handled by the overlay: the old build never sees `memory-model/`.

## Out of scope
- Model edit or delete of memories; a pinned memory; embeddings or any search beyond a literal match.
- Changing the Notes vault (S18).
- Turning Claude's auto memory or Codex's `memories` on.
- Cross-device or cloud sync of memories.
- Any change to the S27 card rules for user MCP servers.

## Open questions
| # | Question | For | Status |
|---|---|---|---|
| Q1 | A chat with no folder: every save is a card. | Owner | **Decided** (decision 8); a tainted no-folder chat cannot save at all |
| Q2 | The `all_chats` flag on `memory_save`. | Security | **OK** with 3 conditions (section 1) |
| Q3 | Controls for decision 1a. | Security | **Done**: T1 to T11 |
| Q4 | Does the tag last past the turn? | Security | **Yes**, sticky for the whole chat, plus laundering rule (section 3) |
| Q5 | Raise the 8 KiB scope cap now that only the index enters the prompt? | Owner, Security | No, stay |
| Q6 | The visual details of direction A: the Memory page (source column, filter, "Keep as mine"), the All card, the "Removed" state, the index marker. | UX/UI | Direction chosen; mocks not made yet |
| Q7 | Real-call budget. | Lead | **2 approved** (1 Claude, 1 Codex), after the 0-call probe |
| Q8 | After an owner edit, should Undo still be offered (with a question first, as Security requires), or hidden? This story keeps "asks first". | Owner, Security | Open, default "asks first" |

## Tasks
- [ ] 0-call probe (Codex loopback, Claude loopback) and `docs/probes/S28-memory-tools.md`
- [ ] PR 1 Rust store, index, tools, limits
- [ ] PR 2 Claude wiring
- [ ] PR 3 Codex wiring (text-only hub, #291)
- [ ] PR 3b Codex folder-chat wiring (0-call probe passed; tests in `workspace/tests.rs`, `chat/tests.rs`)
- [ ] PR 4 UI (direction A, round 2) + `memory::tools::ENABLED` on: lines in the turn, the tag, the All-chats card, the Memory page's model section, note→memory in the UI (S18 Notes keeps its name); Tester's Low gaps from #291 and #292 closed with tests
- [ ] Real-app run (1 Claude, 1 Codex; tell the Lead before each)

## Numbers
| Measure | Value | Source |
|---|---|---|
| Notes today, full (16 KiB) | 4,686 / 3,136 tokens (cl100k / o200k) | `docs/perf/2026-12-19-memory-notes.md` |
| Three tool specs | ≈ 1,000 B, 222 / 227 tokens | tiktoken, draft schemas |
| Suggestion line today | 364 B, ≈ 79 tokens | perf doc |
| Index, 20 English lines | 2,239 B, 685 / 665 tokens | tiktoken, made-up lines |
| Index, 20 Thai lines | 5,279 B, 1,925 / 1,003 tokens | tiktoken, made-up lines |
| Index budget decided | 20 lines and 2 KiB per chat (about 500 tokens); about 7 Thai lines fit | owner decision 9; the Thai figure is derived from the line above |
| Real model calls used for this story | 0 so far (the 2 calls come after the real app is built) | — |
| Web bundle, PR 4 (vite build, minified / gzip) | JS 448.23 → 458.62 kB (140.04 → 142.66); CSS 61.30 → 63.78 kB (11.26 → 11.62); the Settings and Notes chunks are the same size | `vite build` on origin/main a98390f8 and on this branch |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | changes needed on e19dc308; this revision folds them in; re-review pending | — | issuecomment-7869661052 |
| UX/UI | direction A chosen by the owner; mocks not started | — | — |

## Log
- 2026-12-19: created (draft). Owner decisions 1 to 4 recorded. Security's threat model folded in as requirements.
- 2026-12-19: owner decided 1a ("always save + tag") and 1d (folder only; All needs a card). Written in as decisions 5 and 6; test 1 changed; the taint gate is replaced by the tag.
- 2026-12-19: Security's review of #285 folded in: addendum T1 to T11, `all_chats` conditions, sticky tag and laundering rule, fail-closed text-only gate, Codex `item/tool/call` checks, L1 ref, L2 migration delete, L3 search. Owner decisions 7 to 9 added (direction A, no-folder card, index 20 lines and 2 KiB, Undo deletes). Tests grew from 8 to 20.
- 2026-12-20: owner reversed the scope: no-folder chats stay in S28 and Codex folder chats are added (PR 3b, after #291). Section 6 got the folder-chat rows F1 to F8; PR 3b task added. Nothing removed.
- 2026-12-20: PR 4 (UI) written. Rust: memory rows for Codex (`thoth/memoryRow`, sent before Codex is answered), the model store's commands (list, delete, edit, keep as mine, undo with an ask-first when you edited it), `ENABLED` on, Tester's Low gaps closed. Web: the Saved / Read / refused lines, the tag (one tag, "from file or web", because Rust keeps one flag), the All-chats card (Cancel is the default; no Edit), the Memory page with the model's memories and a tagged section, note→memory. Deviations from the mocks, to confirm: one tag text; saved lines are not rebuilt after a reload (Undo and Delete stay on the Memory page); deleting a model memory has no Undo (the model store has no restore); the source line says "another chat" when the chat is not in the loaded list.
