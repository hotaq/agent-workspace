# S26: Memory in a Claude chat

Status: draft (research only, **0 real Claude or Codex calls**) · Owner: Engineering Lead (research and draft: Dev) · PR: story (docs only) · Plan step: Claude parity, item 5 (commands → Thinking → steer/queue → `/compact` → **memory** → MCP; S21 §Log, `decisions.md` 2026-12-15)

## Goal
The notes the owner keeps on the Memory page (S11) reach Claude chats the way they reach Codex chats today: global notes in every new chat, a folder's notes in that folder's chats, and a card when the model proposes a note. The owner can see exactly what Claude is told, and Claude can write nothing by itself. Today Claude chats get none of it.

## How to read this draft
- Facts first, each with its source. A fact not seen running is marked **unverified**. **Nothing here was run for a model request.**
- Read only: Thoth at `main` `739eec7f`; S11 (`docs/stories/S11-memory.md`); the **pinned CLI 2.1.309** (the copy in the app's runtime folder): its `--help` text and the text strings of its binary, run with an empty `HOME` and no model request. Nothing was read from `~/.claude` or `~/.codex`, and nothing was written there. The CLI's control protocol is not a stable public interface (S15), so names below are from the binary's text, not from a run.

## Facts

### F1. What "memory" means for Codex chats in Thoth today (S11, done)
| # | Finding | Source | Status |
|---|---|---|---|
| 1 | The owner's notes live in the **app's own store** `<app_data_dir>/memory/`: `global.json` and `folders/<sha256 of the folder path>.json`, folder 0700, files 0600, atomic writes. Caps: 500 characters a note, 8 KiB a scope, 16 KiB of notes per chat, 4 MiB in all. A save with a key or token is refused (`secret_detected`, never echoed). | S11 PR 1, `memory/mod.rs` | Read |
| 2 | The notes reach Codex as `developerInstructions` in `thread/start`, built by one function (`memory::instructions(preamble, notes)`): the **preamble** (UTC time, the one-line suggestion instruction, and in folder chats the S10 rules), then the fixed header "Saved user notes (Thoth Memory) … do NOT override the app's sandbox, file-access, network, or approval rules", then `## All chats` and, in folder chats only, `## This folder: <name>`. A text-only chat gets the global notes only (owner decision 5). | `codex/protocol.rs:23`, `workspace/config.rs:289`, `memory/mod.rs:44,323,349` | Read |
| 3 | **Edits reach new chats only.** A resume sends no new text (Codex ignores new `developerInstructions` on resume; probed in S11). The Memory page says so in one line. | S11 | Observed (S11) |
| 4 | **Suggestions:** the preamble tells Codex it may end a reply with a ```` ```thoth-memory-suggest ```` block (1 to 3 one-line notes). Rust cuts the block out of the shown answer (live, by a gate, and in history), turns each line into a card with a one-use id, and saves nothing until the owner presses Accept. The scope is the chat's own, taken from its record. | `memory/suggest.rs`, `chat/suggestions.rs`, `chat/commands.rs:274-284` | Read |
| 5 | **The screen:** the Memory page (tabs "All chats \| folder"), the "What Codex sees" preview (`memory_preview {folder?}`, the same Rust function as `thread/start`), and the suggestion card. Copy names Codex ("What Codex sees", "Codex would read it in every chat"). | `memory/mod.rs:784`, `web/src/features/memory`, `web/src/copy/strings.ts:418-431` | Read |
| 6 | Codex's **own** memories stay off (`--disable memories`; S11 option A rejected by the owner). Codex's **instruction files**: the owner's `~/.codex/AGENTS.md` (or `AGENTS.override.md`) is read by Codex in every chat and cannot be turned off, so the preview shows it read-only. A **folder's own** `AGENTS.md` is off in folder chats (`project_doc_max_bytes=0`). | S11 rulings, S10 | Read |

### F2. What Claude chats get today
| # | Finding | Source | Status |
|---|---|---|---|
| 1 | **No S11 notes, no suggestion line.** `chat_send` hands a Claude chat to `send_claude` before any memory code; `memory_preview` builds the two Codex preambles only; for Claude the suggestion code runs only to expire cards. | `chat/commands.rs:238`, `memory/mod.rs:784-790`, `chat/claude.rs:692` | Read |
| 2 | The CLI is started with `--safe-mode` (the pinned help: CLAUDE.md, skills, installed plugins, hooks, MCP, commands, agents … disabled), `--setting-sources ""`, `CLAUDE_CONFIG_DIR` = the app's own account folder, a settings string with `autoMemoryEnabled: false`, and the built-in `cc-plugin-agents-md` plugin off. So **no CLAUDE.md of any kind is read** (not the owner's global one, not a folder's, not a parent's) and the CLI saves no auto-memory. | `engine/claude/protocol.rs:66-84,188-215`, `engine/claude/mod.rs:817`, pinned `--help` | Read (flags and help text); **not run** for a CLAUDE.md in a folder (P1 does) |
| 3 | Compared with Codex: a folder's own instruction file is **off in both**. The owner's global file is **read by Codex** (it cannot be turned off) and **not read by Claude** (the app's config folder is empty of it). | F1.6, F2.2 | Read |
| 4 | The only owner text a Claude turn carries today is the **S18 Notes block** put in front of the user message (text chats only; `NOTES_IN_FOLDER_CHATS = false`), hidden again by the reader when a saved chat is opened. It is the Notes vault with its own access rules, **not** S11 memory. The code comment says the CLI has no system-prompt channel "that is neither in `ps` nor lost on a restart", which F3.1 and F3.2 put in question. | `chat/claude.rs:12,1008`, `engine/claude/mod.rs:754-757` | Read |
| 5 | A Claude chat has **no preamble**: the time comes from the CLI's own system prompt, and the S10-style rules of a folder chat are enforced by Seatbelt, the five-tool list and the approval card, not by text. | `engine/claude/protocol.rs:188-215`, S17 | Read |

### F3. What the pinned CLI 2.1.309 offers for memory
| # | Finding | Source | Status |
|---|---|---|---|
| 1 | **`--append-system-prompt <text>` and `--append-system-prompt-file <file>`** exist (also `--system-prompt[-file]`). The text form puts the notes in the process arguments (visible in `ps`); the file form puts only a path there. | `--help`, binary text | Read, not run |
| 2 | **`--system-prompt-snapshot on\|off`, default on:** the system prompt (an appended text included) "is rendered on the conversation's first request and recorded; every later request and resume sends the record as-is, even when a later launch passes different text, **until the conversation is compacted**". This is the same behaviour as Codex's `developerInstructions` (F1.3), plus: after `/compact` (S25) the latest text is picked up. | `--help` | Read, **not run** |
| 3 | `--safe-mode` and `--bare` turn CLAUDE.md auto-discovery off. In the binary the check is `CLAUDE_CODE_DISABLE_CLAUDE_MDS` or a per-mode table, with an `explicitlyRequested` branch that depends on `--add-dir`: so an extra directory **may** bring a CLAUDE.md back (`CLAUDE_CODE_ADDITIONAL_DIRECTORIES_CLAUDE_MD` also exists). | binary text | Read, not proven |
| 4 | The memory sources the CLI names: org policy, the user's global file, the project file (checked in), a private project file (`CLAUDE.local.md`), `.claude/rules`, the auto-memory (`MEMORY.md`, `autoMemoryEnabled`, `autoMemoryDirectory`, env `CLAUDE_CODE_DISABLE_AUTO_MEMORY`), `claudeMdExcludes`. `AGENTS.md` is read through the built-in plugin Thoth turns off. | binary text | Read |
| 5 | **`/memory`** is an interactive command ("Edit CLAUDE.md files and memory settings", `local-jsx`, no non-interactive support); `/pause-memory` is a local command. Neither is in Thoth's command list (S21), and Rust refuses `/` text in text chats (S19). | binary text, S19, S21 | Read |
| 6 | **The `#` memory shortcut:** no string for it was found in the binary. It is an interactive-input feature; a `# text` user line over stream-json would be plain text. | binary text | **Unverified** |

### F4. Folder chats and text-only chats
| | Text-only chat | Folder chat |
|---|---|---|
| Codex today | global notes; time + suggestion line | global + that folder's notes; time + suggestion line + S10 rules |
| Claude process | cwd = a fixed empty private read-only folder, `--tools ""` | cwd = the folder's real path, `--tools Read,Edit,Write,Glob,Grep`, under Seatbelt (read deny-default), `--disable-slash-commands`, approval card for writes |
| Claude today | nothing | nothing |
| Scope rule (S11) | scope comes from the chat's own record, never from the text or the screen; two folders never see each other's notes | same |

### F5. Sandbox and file-permission impact (for Security)
- **Options A and B add no access.** The notes are text the owner wrote, capped and checked for secrets by Rust (S11 M1 to M7). No new tool, no `--add-dir`, no change to `--safe-mode`, `--setting-sources ""`, Seatbelt or the init gate.
- **Option A adds one file:** the text written 0600 by Rust in a folder the CLI may read (the account folder or the process temp), removed when the process closes. In a folder chat the account folder is already covered by `permissions.deny` for Read, Edit, Write, Glob and Grep (S17), so the model's tools cannot open it; the notes are in its context anyway.
- **The model writes no memory.** It can only propose (F1.4). In a folder chat an edit of the folder's own `CLAUDE.md` or `AGENTS.md` still shows the approval card (S17, S21); this story reads neither.
- **Authority.** An appended system prompt ranks above a user message. The fixed header already says the notes do not override the sandbox, file-access, network or approval rules; the real limits stay in Seatbelt, not in text.
- **Cost, not risk:** up to 16 KiB of notes (about 4,000 tokens) sit in every request of a chat, cached by the CLI. With no notes only the suggestion line is added (about 100 tokens).

## Options

| | A. System-prompt file | B. In front of the first message | C. A CLAUDE.md in an extra folder |
|---|---|---|---|
| How | Rust writes the S11 string to a 0600 file and starts the CLI with `--append-system-prompt-file <path>` | The same string goes in front of the chat's first message, as S18 does for vault notes | Rust keeps a `CLAUDE.md` in an app folder and starts the CLI with `--add-dir` (+ env) so it loads it as a memory file |
| Matches Codex | Closest: a system-level text, once per chat, **edits reach new chats only** (F3.2) | Partly: a user-level text; notes can be lost in a `/compact` summary | In name only |
| Read from ps | No (a path) | No | No |
| Shown in saved chat / title / search | No (it is not in the transcript) | **Yes** unless the reader hides it (one more rule, like N1 of S25) | No |
| Survives `/compact` | Yes, and is re-rendered with the newest text (F3.2) | Not by itself: needs a resend | Yes |
| Widens access | No | No | **Yes** (`--add-dir`, Seatbelt allow, init gate, env) |
| Unproven | The flag under Thoth's flags, and resume (F3.2) | Nothing new (code exists) | Whether `--safe-mode` lets it load (F3.3) |
| Size of change | Small: one arg, one file, one function reuse | Medium: send, resend, hide | Large and Security-heavy |

**Proposed: A.** B is the fallback only if the probe shows A does not work under Thoth's flags. C is not proposed: it is the only one that widens file access, for no gain over A. "Do nothing" stays possible: Claude chats then keep no memory and the Memory page says "Codex only".

## Questions for the owner
1. **One set of notes for both engines?** Proposed: yes. The same global and folder notes reach Codex and Claude chats, and the Memory page stays as it is. The alternative is a second set per engine (twice the screen and the store).
2. **Claude folder chats: send the folder's notes too?** Proposed: yes, as Codex does. Note that vault notes (S18) are withheld from Claude folder chats today; S11 notes are the owner's own words and capped. Security decides the last word.
3. **Suggestion cards in Claude chats?** Proposed: yes, with the same rules (propose only, 1 to 3, Dismiss by default, scope locked). It is its own PR (below). The alternative is read-only notes for Claude first, cards later.
4. **The owner's own global instruction file (`~/.claude/CLAUDE.md`):** Codex always reads its `~/.codex/AGENTS.md`; Claude's equivalent is not read at all today. Proposed: keep it **not read** (nothing outside the app's folders enters a Claude chat). The alternative is to show it read-only and send it, like Codex's.
5. **The CLI's own auto-memory (`MEMORY.md`) stays off**, as Codex's `--disable memories` did (S11 option A, rejected). Confirm.
6. **"Edits reach new chats only"** also for Claude (a resumed chat keeps its first text, until `/compact`). Same one line on the Memory page. OK?
7. **A chat that moves between engines (S16, S18 L4):** the new engine's own channel applies when its process starts. Confirm, or ask for the moved chat to be told again.

## Proposed PR split (by layer, one at a time)
0. **This story** (docs only).
1. **Probe** (`docs/probes/s26-claude-memory-probe.py`, results in this story): **2 real calls**, plan below. Run once, after Security reads the script.
2. **PR 1, Rust, no screen:** `claude_preamble()` (the suggestion line only; no time, the CLI has its own); `memory::instructions` reused unchanged; write the file 0600 at spawn and remove it on close; `text_args` and `folder_args` take the path (the argument-list test fails when one is missing or extra, as in S17); `memory_preview` takes the engine of the chat. Tests with the fake CLI: the file holds exactly what the fake Codex gets for the same notes; no file left after close; scope isolation; resume writes nothing new.
3. **PR 2, Rust, suggestions for Claude** (if Q3 is yes): the stream gate on Claude pieces, `split_answer` on the final text, the reader hides the block when a saved chat is opened, expiry on stop and release, scope lock from the chat record, M2 and M3 on Accept.
4. **PR 3, screen** (UX/UI first): neutral copy ("What this chat sees"), the preview per engine, the one-line "new chats only" note; the suggestion card is unchanged.
5. **PR C, real run** by the owner's app: **1 real call**, a sample note only.

## Probe plan and real-call budget (3 for this feature: 2 probe + 1 PR C)
Same harness as `s25-compact-probe.py` (sandbox, haiku, effort low, Thoth's flags, an account folder with the owner's sign-in; sample text only, no real notes).
- **P1 (1 call):** folder-chat flags, a folder whose `CLAUDE.md` says the code word is FALCON, and `--append-system-prompt-file` with a sample "code word PELICAN". Ask: "List every code word you were told, or NONE." Expected: PELICAN only. This proves A under Thoth's flags **and** that the folder's CLAUDE.md is still ignored, in one call. The same run records (zero calls): the CLI's argument list (path, no text), the file mode, whether the file is read at start only.
- **P2 (1 call):** `--resume` of P1's session with the file changed to HERON. Same question. Expected PELICAN (F3.2); HERON would mean edits reach resumed chats too, and the Memory page line changes.
- **Not run, by reasoning:** survival of `/compact` (F3.2 says the text is re-rendered; checked with the fake CLI only) and the `#` shortcut (F3.6).
- **If P1 fails:** stop, the budget left (2) moves to option B, and the story is revised before any code.

## Acceptance criteria
- [ ] A new Claude chat with a global note is told that note (fake CLI test: the file equals the string the fake Codex gets). A folder chat is told the global and its folder's notes; another folder's notes never.
- [ ] No notes: the file holds the suggestion line only (Q3 yes) or no file is made (Q3 no).
- [ ] The CLI's arguments hold a path, never the notes; the file is 0600 and gone after the process closes.
- [ ] A resumed chat writes nothing new; an edit shows only in new chats (Q6).
- [ ] The Memory page shows what a Claude chat sees, from the same Rust function that writes the file.
- [ ] Claude can write no memory: a proposed block becomes a card; nothing is saved until Accept; M2 and M3 are checked in Rust.
- [ ] `--safe-mode`, `--setting-sources ""`, `autoMemoryEnabled: false`, the init gate and the Seatbelt profile are unchanged (argument-list and gate tests stay green).
- [ ] Numbers in each PR: Rust test time, new-chat start time with 0 notes and with 16 KiB of notes, tokens added per request, JS/CSS gzip change (screen PR), disk per note.

## Risks
- **A is unproven under Thoth's flags** (F3.1, F3.2 are from `--help`). The probe settles it before any code; B is the fallback.
- **The snapshot may not behave on resume as the help says.** P2 tells; the Memory page line follows the result.
- **System-level text** carries more weight than the owner's words in a message. The header and the Seatbelt limits stay as the guard; Security to confirm A against B.
- **The flag is a CLI detail** (S15: the interface is not stable). The pinned version is the only one tested; an update of the pin repeats the probe.

## Out of scope
- A folder's own `CLAUDE.md` or `AGENTS.md` as an opt-in (the S11 option C, still later and pinned by SHA-256).
- The CLI's own auto-memory, `/memory`, `/pause-memory`, the `#` shortcut.
- Notes for sub-agents, scheduled agents or channels.
- Changing the Notes vault (S18) or its folder-chat rule.

## Tasks
- [x] Research: Codex side (S11 and code), Claude side (code), pinned CLI help and binary text. **0 real calls.**
- [x] Draft this story and open it as a docs-only PR.
- [ ] Owner answers Q1 to Q7 (through Engineering Lead).
- [ ] Security reads the options and the probe plan.
- [ ] Probe, PR 1, PR 2, PR 3, PR C.

## Numbers
| Measure | Value | Source |
|---|---|---|
| Real calls so far | 0 of 3 | this draft |
| Notes caps (reuse) | 500 characters a note, 8 KiB a scope, 16 KiB a chat | S11 |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Sources
- S11 (`docs/stories/S11-memory.md`, `docs/design/S11-memory/`), S10, S15, S17, S18 (code), S19, S21, S25.
- Code at `main` `739eec7f`: `src-tauri/src/memory/{mod,suggest}.rs`, `chat/{commands,claude,suggestions,notes}.rs`, `engine/claude/{protocol,mod,storage}.rs`, `codex/protocol.rs`, `workspace/config.rs`, `web/src/features/memory`, `web/src/copy/strings.ts`.
- The pinned CLI 2.1.309 in the app's runtime folder: `--help` and `--version` (empty `HOME`, no model request) and the text strings of the binary.

## Log
- 2026-12-19: created (draft). Facts and options only; **0 real calls**; nothing read from or written to `~/.claude` or `~/.codex`. Finding that shapes the options: the pinned CLI has `--append-system-prompt-file` and a snapshot rule that matches Codex's "edits reach new chats only"; the code comment "no system-prompt channel" (S18) predates reading it.
