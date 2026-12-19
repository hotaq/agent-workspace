# S28: Memory the model manages

Status: draft (design and probe plan only, no app code) · Owner: Engineering Lead (draft: Dev) · PR: story (docs only) · Plan step: Claude and Codex parity, memory

## Goal
In every chat, Claude or Codex can save a short memory on its own ("Saved to memory · Undo" appears in the chat, no card) and can read its memories when it needs them. Each chat gets only a short **index** of the memories, not all of their text, so the 16 KiB notes cap and its token cost go away. The owner can see, tag-check and delete every memory on the Memory page. The screen says "memories". The separate Notes vault (S18) keeps its name.

## How to read this draft
- Facts come from the repo at main `82f49e99` (code read, nothing run), Codex 0.169.0's own schema (generated offline in a fake HOME with `--experimental`: **0 model calls**), tiktoken counts, and Security's threat model `sec-s28.md`.
- "B" means Security's blocking rule. "L" means a low follow-up. Nothing here was run against a real model. The probe plan (section 8) says what must be shown first and with how many real calls.
- Open questions are listed in section 11. Two of them (UX/UI's part and Security's addendum) are not answered yet.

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
| 1 | Who saves | **2026-12-19.** The model saves on its own, **no card**. The chat shows "Saved to memory · Undo". The owner can delete on the Memory page. |
| 2 | What a chat reads | **2026-12-19.** Every chat gets only a short **index** (a short line per memory). The model calls a tool for the full text. The 16 KiB cap goes away. |
| 3 | Engines | **2026-12-19.** Claude and Codex **at once**. |
| 4 | Name | **2026-12-19.** The screen says "memories", not "notes". The Notes vault (S18, `chat/notes.rs`, `notes/`) keeps its name. |
| 5 | **Owner decision 2026-12-19 (1a): a turn that read outside content** | **"Always save + tag."** A turn that read outside content (Read/Glob/Grep, an MCP or command result, web, an attachment) **still saves directly, with no card**. Thoth, never the model, sets a **source tag** on that memory, for example "from a file/web turn". The tag shows in the "Saved · Undo" line and on the Memory page. This replaces Security's default (taint gate with a card or a held "pending" memory). |
| 6 | **Owner decision 2026-12-19 (1d): scope** | **Security's default kept.** The model saves on its own **only to the chat's folder**. A save to **All chats** needs **one owner confirmation (a card)**. |

Two things follow from 5 and 6 and the Lead should confirm them (section 11, Q1 and Q2): a chat with **no folder** (every text-only chat) has only the All scope, so its saves are always a card; and in a folder chat the model needs some way to ask for All.

## Design

### 1. Tools (what we need, and what we leave out)
Three tools. Every schema has `additionalProperties:false`. **None has a field for a scope, folder, path, chat, author, engine or tag.** Thoth fixes those (B, §4 of `sec-s28.md`).

| Tool | Input | Result (JSON data, never free text) | Card |
|---|---|---|---|
| `memory_read` | `ref` (string, the index ref) | `{"ref","text","by","src"}` or the fixed `memory_not_found` | none |
| `memory_search` | `query` (string, ≤100 chars) | up to 8 index lines `{"ref","line"}` from the live store, only this chat's two scopes | none |
| `memory_save` | `text` (string, ≤500 chars); optional `all_chats` (boolean) | folder chat: `{"saved":true,"ref"}`; `all_chats:true`, or a chat with no folder: `{"proposed":true}` and a card; refusal: only the fixed `MemoryError::message()` | none for the folder scope; a card for All |

Left out of v1, on purpose:
- **`memory_list`.** The index in the prompt is the list. `memory_search` also works as a live refresh, because the index is a snapshot taken at chat start (both engines fix the prompt for the life of the chat).
- **`memory_update`, `memory_delete`.** Security 1e: the model may add, never change or remove an owner memory. A correction is a new save. A model delete of its own memories can be added later, with a card.

Measured cost of the three tool specs: about 1,000 B, **≈ 222 / 227 tokens** (cl100k / o200k), fixed per request. The suggestion line (about 79 tokens) is removed where tools exist, so the net fixed cost is about 150 tokens.

**Limits (B):** at most 3 saves per turn (reuse `suggest::MAX_PER_TURN`; a refused save counts); at most about 20 model memories per scope (more gives `memory_full`, the owner prunes); 500 chars per memory and 8 KiB per scope stay; the store cap stays 4 MiB.

### 2. The index, and how the 20 are chosen
Each chat starts with an index of its two scopes only: All chats, plus this chat's folder. It sits in the same place as the notes do today (so it is fixed for the chat's life).

**Line format (Thoth builds it, never the model):** `- <ref> <first 80 chars of the memory as one plain line> (by Claude|Codex|you, YYYY-MM-DD[, from file/web])`. The text goes through `plain()`: no newline, tab or control character; a leading `#`, `>` or fence character is stripped (B). There is no model-chosen title.

**Ref:** the scope letter plus the shortest unique hex prefix (6 to 16 chars) of the existing 16-hex id, for example `f3fa91c`. It stays the same across resume and store changes, costs about 3 to 4 tokens, and resolves only inside this chat's two scopes. A ref from another folder gives the same `memory_not_found` as a deleted one (B).

**Which entries enter the index (answer to the Lead's question):**
1. **Model memories can never be more than about 20 per scope** (the cap above), so they always fit in their 2 KiB (Security's limit). The owner prunes when the cap is hit.
2. **Owner memories** have no count cap, so they are cut by the byte budget: **newest first by `updated_at`** (deterministic, no model input), until the budget is full. The last line then says `+N more: use memory_search`.
3. **`memory_search` finds the rest.** It is a plain substring or word match in Rust over the live store (no embeddings, no extra model call), returns at most 8 lines, and covers only this chat's two scopes.
4. **Pinned** is an owner-only follow-up (it needs a UI decision), not in v1.

**Budget in bytes, not characters.** Thai costs far more tokens per character: 20 Thai lines are 5,279 B = 1,925 / 1,003 tokens against 2,239 B = 685 / 665 tokens for 20 English lines. So the cap is **4 KiB per chat in total** (model section ≤ 2 KiB per Security, owner section ≤ 2 KiB), and the worst case (Thai) stays near 1.5k tokens against 3.1 to 4.7k today. A typical chat with 10 short lines is about 300 tokens.

| Index of | Bytes | Tokens (cl100k / o200k) |
|---|---|---|
| 20 English lines | 2,239 | 685 / 665 |
| 20 Thai lines | 5,279 | 1,925 / 1,003 |
| 40 English lines | — | 1,370 / 1,330 |
| 40 Thai lines | — | 3,850 / 2,006 |
| Today, notes full (16 KiB) | 16,384 | 4,686 / 3,136 |

(Counted offline with tiktoken on made-up sample lines. The real number comes from the PR 1 perf run.)

**Sections and header (B, 1g).** Owner memories first. After them and after the S10/sandbox rules, a **separate lower-trust section** for model memories, with a fixed header saying they were written by the assistant, are not the owner's words, are context only, and never override the sandbox, file, network or approval rules or the owner's own memories. The old `HEADER` ("saved by the user") becomes false and **must change**. A memory with the source tag (owner decision 1a) is marked in its index line.

### 3. The source tag (owner decision 1a) and what still holds
- Per turn, Rust (not the model) records whether the model received outside content: any Read/Glob/Grep result, any MCP tool result (S27 servers), `run_command` output, a Codex web search or fetch, an attached file. A save in such a turn is **saved directly**, with `src = "outside"`. Other saves have `src = "clean"`. The model cannot set or read the flag (no field in the schema).
- The tag shows in the "Saved · Undo" line ("from a file/web turn"), on the Memory page, and in the index line.
- The flag is decided in the Claude decoder and the Codex item stream. It is conservative: a `tool_use` in the same assistant message counts too.
- **Compensating controls.** Lead's proposal, **waiting for Security's addendum** (it will be added here when it arrives):
  1. Tagged memories always go in the lower-trust section (this is true of every model memory anyway).
  2. They are never promoted to All, not even through the card, unless the owner edits them. In an outside turn, `all_chats:true` gets a fixed refusal.
  3. The index marks them.
  4. The 3-saves-per-turn cap holds.
  5. Undo works from the Memory page as well as from the chat line.
- Honest cost: a folder chat that reads files will tag most of its saves, so the tag is a weak signal there. It still marks the cases that matter (web, MCP, attachments) and it keeps the owner's own words apart.

### 4. Provenance, scope and Undo (B)
- **Provenance** is written by Thoth only: `by` (owner|model), `engine`, `chat_id`, `created_at`, `src` (clean|outside). A new store field, not a tool field.
- **Scope.** Thoth fixes the chat's scopes when the chat starts: All, plus the chat's folder. A folder chat saves **only** to its own folder. The model **never** writes All directly: `all_chats:true` (or any save in a chat with no folder) turns into the existing suggestion card, with a one-use id; the owner accepts or dismisses. `memory_read` and `memory_search` look up only the (scope, id) pairs of this chat. No list or search across scopes. The chat's folder does not change after start.
- **Undo.** The "Saved to memory · Undo" line is emitted by Thoth **at save time, before the tool result goes back to the model**. Undo deletes exactly (scope, id). It works after the turn ends, after the chat closes and after a restart. If the owner edited the memory since, Undo **asks first**. The delete is real: no `.bak`, no trash. After a delete, new chats' indexes leave it out, an open chat's `memory_read` gets `memory_not_found`, and the chat line turns into "Removed". The history may still hold the text (L, accepted, documented).
- **Secrets.** Every save goes through `Memory::add` → `clean()` (no second checker). A refusal shows only the fixed message, never the text or the pattern, in the result, the chat line and the logs. `looks_secret` is checked again when the index is built (L).
- **`memory_read` result** is JSON data (`{"ref","text","by","src"}`), never free text.
- **Residual risk (accepted, L):** the call arguments stay in the CLI or Codex session record.

### 5. Claude wiring
- **Use the existing in-app server `thoth`** (Security's rule). A new server name would need the reserved-name check changed. No external process.
- `thoth` is **always** in `sdkMcpServers`. `tools/list` holds the three memory tools, plus `run_command` **only when commands are on**. (Test: commands off → only memory tools.)
- **Init gate.** `folder_init_ok` moves to an exact set: file tools + `run_command` if commands + the 3 memory tools + bridge tools, and `mcp_servers` exactly `thoth` + bridge servers (all `source:"sdk"`, connected). For **text-only chats** the gate today demands no MCP at all; it changes to "`thoth` with exactly the 3 memory tools". This is a flagged change to the text-only gate and needs Security's review.
- **No card for memory tools.** `can_use_tool` for the exact names `mcp__thoth__memory_read`, `mcp__thoth__memory_search`, `mcp__thoth__memory_save` is allowed with a one-use allow record checked at `tools/call` (same pattern as `run_command`). The skip keys on the in-process server `thoth` **and an exact allowlist of names, never a prefix**. Any other tool on `thoth` still gets the card or the commands gate (B). No S27 "Allow in chat" grant is made for memory tools. Never `updatedPermissions` (B).
- **The save runs in Rust** inside the `tools/call` handler (store write, limits, tag, activity line, then the result).
- **Taint** is tracked in the Claude decoder (see section 3).

### 6. Codex wiring
- `thread/start.dynamicTools` with three `function` specs, and `capabilities.experimentalApi:true` in `initialize`. The folder process already sends it; the **text-only process must be changed** (possible side effect: the app server then reports the active permission profile on thread replies; to be checked).
- Thoth **answers `item/tool/call` itself.** The scope comes from Thoth's thread → chat map, never from the arguments. The tool name is checked against the exact allowlist (and `namespace`), the arguments against the schema, and the reply is `{contentItems:[{type:"inputText", text:<JSON>}], success}`. `decline` stays for every other `item/tool/call`.
- **Open and unverified:** `thread/resume` and `thread/fork` have no `dynamicTools` field. Whether the tools survive a resume (the `thread_dynamic_tools` table suggests yes) must be probed. If they do not, Thoth has to start every thread with them or re-add them some other way. `deferLoading` could save tokens; its meaning is unverified.
- Codex's own `memories` feature stays **off** (`--disable memories`, and `external_agent_memory_import` off). Two memory systems in one chat would give the model two places to write.
- **B rule from Security:** if the app server cannot let Thoth answer the call with Thoth keeping the gate, **Codex gets no `memory_save`** and keeps today's suggestion path (fenced block + card).

### 7. What happens to the suggestion path (S11/S26)
- Where a chat has the tools, the fenced block, `suggest::INSTRUCTION`, `split` and `Gate` are retired (one code path less, about 79 tokens less).
- The **card and `suggestionId` stay**: they are now the way an **All chats** save (and every save of a chat with no folder) is confirmed (owner decision 1d).
- If Codex dynamic tools fail the probe, Codex keeps the whole old path, unchanged.
- **Migration of the store (no data loss).** Store schema v2 adds `by`, `engine`, `chat_id`, `created_at`, `src`. Existing notes become `by=owner`, `src=clean`, with no engine or chat. Today's code **refuses to touch files that are not exactly what it writes**, so an older build must not read a v2 file as corrupt and must not clobber it, and the new build must not overwrite v1 files. So v2 is written **beside** v1 (a new versioned folder) and **the v1 files are left untouched** until a later release removes them. A test opens a v1 store with the new code and checks every note appears with the same text and id; another opens v2 data with the old reader and checks it is refused without any write. The index line of an existing note is the first 80 chars of its text (there is no title).
- `CHAT_BYTES` (16 KiB) stops being a prompt cap and becomes the index budget (4 KiB). Whether to raise the 8 KiB scope cap now that only the index enters the prompt is an open question (Q5).

## Security requirements (B unless marked L)
They come from `sec-s28.md` and are part of this story. Items changed by owner decision 1a are marked.
- **Persistence of injected text** is the main threat. S11/S26 "never from repo files, tool output or secrets" is now enforced by the app. `HEADER` must change.
- 1a (changed by the owner, 2026-12-19): the taint gate becomes **save + tag** with the compensating controls in section 3. *Security's addendum pending.*
- 1b provenance written by Thoth; 1c limits (3 per turn, about 20 per scope, caps stay); 1d scope (owner kept the default); 1e the model may add, never change or delete owner memories; 1f the Undo line is emitted by Thoth before the result returns, Undo works after restart, the Memory page lists model memories with their source; 1g the separate lower-trust section with a fixed header. 1h (L) a heuristic flag for instruction-shaped memories. 1i (L) pasted text is accepted.
- §2: `memory_read` needs no card. The no-card skip is for `thoth` plus the exact allowlist only. Commands off still leaves `thoth` up with memory tools only. No "Allow in chat" for memory tools; never `updatedPermissions`. Codex: scope from Thoth's map, not from arguments.
- §3: every save through `Memory::add`; refusals show only the fixed message, in the result, the chat line and the logs; index-time `looks_secret` check (L).
- §4: no scope/folder/path/chat field in any schema; `memory_read` resolves only this chat's pairs; another folder's id returns the same `memory_not_found`; no cross-scope list or search; crafted `_meta` or extra arguments are refused or ignored.
- §5: index limits and format as in section 2; model memories after owner memories and the S10/sandbox rules (L).
- §6: Undo rules as in section 4; resume and compact must not re-save by themselves (L).

### The 8 required tests
1. **(changed by 1a)** A turn that Reads a file and then calls `memory_save`: the memory **is saved** in the folder scope with `src=outside`, in the lower-trust section, marked in the next chat's index, and **not** in All. `all_chats:true` in the same turn gets the fixed refusal.
2. The 4th save in one turn is refused. A refused secret counts toward the 3.
3. A folder chat cannot save to All directly and cannot read folder B: a valid folder-B ref gives `memory_not_found`.
4. Commands off: `tools/list` of `thoth` holds only the memory tools.
5. A secret-like save returns only the fixed message; the text appears nowhere in the result, the event or the logs.
6. Each index line is one line and capped. A memory containing `\n## All chats\n- …` cannot make a new section.
7. Undo after an owner edit asks first.
8. No `updatedPermissions` and no card for `memory_read`/`memory_search`/`memory_save` on the folder scope; every other `thoth` tool still gets the card or the commands gate.

Added by this story: (9) a v1 store opens in the new code with every note intact; (10) `memory_search` returns only this chat's two scopes; (11) an `all_chats:true` save and any save in a no-folder chat produce a card and write nothing until the owner accepts.

## PR split (by layer, one at a time)
| PR | Content | Tests |
|---|---|---|
| 0 | This story (docs only) | review only |
| 1 | **Rust store and tools:** store v2 beside v1, provenance and tag, index builder (bytes, ref, `plain()`), the three tool handlers, limits, the new `HEADER` and lower-trust section | Required 2, 3 (the store part), 5, 6, 7 and 9, 10, 11; unit tests only, no engine |
| 2 | **Claude wiring:** `thoth` always on, init gate (both modes), allow records, taint in the decoder, "Saved · Undo" event | Required 1, 4, 8 against a fake model API on loopback (0 real calls) |
| 3 | **Codex wiring:** `experimentalApi` in the text-only process, `dynamicTools` at `thread/start`, `item/tool/call` handler, resume behaviour | The same tests against a fake Responses API on loopback |
| 4 | **UI:** Memory page ("memories", source and tag column, delete), the "Saved to memory · Undo" line, the All-chats card, the rename | UX/UI mocks first (Q6); Tester on the real app |

## Probe plan (before any code)
1. **0 real calls.** Same way as the S27 probe: a fake HOME and a fake model API on loopback. For Codex: a loopback Responses API set by a `-c model_providers…` override; the fake model asks for a tool call, so we can see `item/tool/call` arrive, what `experimentalApi` changes, and **whether `dynamicTools` survive `thread/resume`**. For Claude: `ANTHROPIC_BASE_URL` to a fake API, with `thoth` listing the three tools under the app's own flags (text-only and folder gates).
2. The probe finishes the Codex facts 7 and 8 above. The result goes in `docs/probes/S28-memory-tools.md`, and this story is updated.
3. **Real calls: at most 1 for Claude and at most 1 for Codex, and only after the Lead says go.** (S27's budget was 3 and 1 was used. S28's budget is not set.) No retry of a failed real turn without a new go. Stop on ROBIN or SWIFT markers.

## Real-app test plan (within the budget)
Run on a fake HOME with sample memories, not the owner's data; the Mac lock is taken for any build.
1. **Claude, 1 call:** a folder chat with 2 sample memories and a prompt that asks it to read one and save a new one. Check: the index is in the prompt, `memory_read` and `memory_save` happen, the "Saved · Undo" line shows before the answer, Undo removes it, the Memory page shows the source.
2. **Codex, 1 call:** the same story. Check `item/tool/call` is answered by Thoth and the scope is the chat's folder.
3. Everything else (the tag, the limits, the secret refusal, the fenced-index attack) is tested with the fake API and unit tests, not with a real model.
4. Screenshots: sample data only, sidebars cropped out.

## Acceptance criteria
- [ ] A folder chat in each engine saves a memory by tool, with no card, and the chat shows "Saved to memory · Undo"; Undo deletes it (also after a restart).
- [ ] A save to All chats, and every save in a chat with no folder, shows a card and writes nothing until the owner accepts.
- [ ] A save in a turn that read outside content is saved with the tag, shown in the chat line, on the Memory page and in the index; it cannot be promoted to All unless the owner edits it.
- [ ] A new chat gets only the index (≤ 4 KiB in bytes); the old 16 KiB prompt cap is gone; the measured token count is lower than today's for the same data (numbers from the PR 1 perf run).
- [ ] The 8 required tests and tests 9 to 11 pass; the old `HEADER` text is gone.
- [ ] Existing notes show on the Memory page as the owner's, with no loss; a v1 store is left untouched.
- [ ] The screen says "memories"; the Notes vault is unchanged.
- [ ] Claude's own auto memory and Codex's `memories` stay off.

## Risks
- **Injection with no card.** Owner decision 1a accepts that a file or web turn can save a memory directly. Mitigation: the tag, the lower-trust section with its fixed header, folder-only scope, the cap of 3 and about 20, real Undo, and a clear Memory page.
- **The tag is weak in folder chats** that read files all the time (section 3).
- **The CLI control protocol is not a stable interface (S15).** Only CLI 2.1.309 and Codex 0.169.0 were looked at.
- **Codex resume and `experimentalApi`** are not proven. The fallback is the old suggestion path for Codex.
- **A snapshot index** can be out of date in a long chat; `memory_search` covers it.
- **Two writers** (old and new builds) on one data folder; handled by v2 beside v1.

## Out of scope
- Model edit or delete of memories; a pinned memory; embeddings or any search beyond substring.
- Changing the Notes vault (S18).
- Turning Claude's auto memory or Codex's `memories` on.
- Cross-device or cloud sync of memories.
- Any change to the S27 card rules for user MCP servers.

## Open questions
| # | Question | For | Default until answered |
|---|---|---|---|
| Q1 | A chat with **no folder** (every text-only chat) only has All, so by decision 1d every save there is a card. Is that what the owner wants? | Owner (through Lead) | Yes, a card (= today's behaviour, tool instead of fenced block) |
| Q2 | How does the model ask for All? This story adds one optional `all_chats` boolean to `memory_save`. It can only produce a card, never a direct write. Security's rule said "no scope field"; this field is an enum-like flag with no path. | Security | `all_chats` allowed, card only |
| Q3 | Security's addendum on controls for decision 1a (section 3 list). | Security | Lead's five controls |
| Q4 | Should the tag last for later turns of the same chat (the context still holds the outside content)? | Security | Per turn, as in `sec-s28.md` |
| Q5 | Raise the 8 KiB scope cap now that only the index enters the prompt? | Owner, Security | No, stay |
| Q6 | The look: Memory page with source and tag, the "Saved · Undo" line, the All-chats card, "Removed" state, the index marker. | UX/UI | Not designed yet |
| Q7 | Real-call budget for S28 (this story suggests 2: one Claude, one Codex). | Lead | 2, after the 0-call probe |

## Tasks
- [ ] 0-call probe (Codex loopback, Claude loopback) and `docs/probes/S28-memory-tools.md`
- [ ] PR 1 Rust store, index, tools, limits
- [ ] PR 2 Claude wiring
- [ ] PR 3 Codex wiring
- [ ] PR 4 UI (after UX/UI's mocks)
- [ ] Real-app run (≤ 1 Claude, ≤ 1 Codex, after the Lead's go)

## Numbers
| Measure | Value | Source |
|---|---|---|
| Notes today, full (16 KiB) | 4,686 / 3,136 tokens (cl100k / o200k) | `docs/perf/2026-12-19-memory-notes.md` |
| Three tool specs | ≈ 1,000 B, 222 / 227 tokens | tiktoken, draft schemas |
| Suggestion line today | 364 B, ≈ 79 tokens | perf doc |
| Index, 20 English lines | 2,239 B, 685 / 665 tokens | tiktoken, made-up lines |
| Index, 20 Thai lines | 5,279 B, 1,925 / 1,003 tokens | tiktoken, made-up lines |
| Index budget proposed | 4 KiB per chat in bytes | this story |
| Real model calls used for this story | 0 | — |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | threat model `sec-s28.md` (addendum for 1a pending) | — | — |
| UX/UI | not started | — | — |

## Log
- 2026-12-19: created (draft). Owner decisions 1 to 4 recorded. Security's threat model folded in as requirements.
- 2026-12-19: owner decided 1a ("always save + tag") and 1d (folder only; All needs a card). Written in as decisions 5 and 6; test 1 changed; the taint gate is replaced by the tag.
