# S26: Memory in a Claude chat

Status: draft, **owner decisions recorded 2026-12-19**, Security early read folded in, probe script written and **not run** (**0 real Claude or Codex calls so far**) · Owner: Engineering Lead (research and draft: Dev) · PR: story (docs only) · Plan step: Claude parity, item 5 (commands → Thinking → steer/queue → `/compact` → **memory** → MCP; S21 §Log, `decisions.md` 2026-12-15)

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
| 7 | **How the app handles that Codex file (read from the code, for Q4):** the app does **not** send it; Codex reads it itself and the app only **shows** it. `memory::codex_file(codex_home)`: the first non-empty of `AGENTS.override.md`, `AGENTS.md` in `CODEX_HOME` (else `~/.codex`); opened `O_NOFOLLOW \| O_NONBLOCK` (a FIFO cannot hang it), checked on the open file (`fstat`): a regular file, owned by this user, not writable by group or others; at most 32 KiB read (`CODEX_FILE_BYTES`), a longer file is shown cut and marked; control characters cleaned by `plain()`. A failed check shows a warning (`link`, `permissions`, `unreadable`) and **no text**, but Codex may still read the file, because the app cannot stop it. Nothing is ever written. | `memory/mod.rs:645-703,790`, S11 | Read |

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
- **Option A adds one file (Security L1, now the rule):** written only in a 0700 folder **under the account folder** (never the chat's folder, `command-tmp`, `/tmp` or `$TMPDIR`), with a **random name** (no chat or folder name: the path shows in `ps`), created `O_CREAT | O_EXCL | O_NOFOLLOW` at 0600, **never rewritten while the process runs**, removed when the process closes, and **swept at app start** (leftovers after a crash). The account folder is out of reach of the model's tools (`permissions.deny`, S17) and of the folder's commands (`command_profile`); the CLI reads it. A test fixes that the path is under the account folder and covered by the deny list. The file may be read again later in the process's life (after `/compact`, F3.2), which is why nobody else may write it.
- **The owner's own file (Q4) is read by the app, read-only** (spec below). It is the only text from outside the app's folders that enters a Claude chat, by the owner's decision.
- **Where the CLI records the snapshot (Security I1)** is not known yet: the probe looks, with 0 extra calls, in the files named after the session id. If it is the session file in the account folder, a folder's notes sit there beside that folder's whole transcript, which adds no new exposure.
- **Auto-memory stays off (Security I3, a requirement):** the settings string keeps `autoMemoryEnabled: false`, the env gets `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1` (**new**, not set today) and no `autoMemoryDirectory` is set. The CLI's own `MEMORY.md` would let the model write lasting memory and skip the card gate.
- **The model writes no memory.** It can only propose (F1.4). In a folder chat an edit of the folder's own `CLAUDE.md` or `AGENTS.md` still shows the approval card (S17, S21); this story reads neither.
- **Authority.** An appended system prompt ranks above a user message. The fixed header already says the notes do not override the sandbox, file-access, network or approval rules; the real limits stay in Seatbelt, not in text.
- **Cost, not risk:** up to 16 KiB of notes (about 4,000 tokens) sit in every request of a chat, cached by the CLI. With no notes only the suggestion line is added (about 100 tokens).

## Options

| | A. System-prompt file | B. In front of the first message | C. A CLAUDE.md in an extra folder |
|---|---|---|---|
| How | Rust writes the S11 string to a 0600 file (random name, in a 0700 folder under the account folder) and starts the CLI with `--append-system-prompt-file <path>` | The same string goes in front of the chat's first message, as S18 does for vault notes | Rust keeps a `CLAUDE.md` in an app folder and starts the CLI with `--add-dir` (+ env) so it loads it as a memory file |
| Matches Codex | Closest: a system-level text, once per chat, **edits reach new chats only** (F3.2) | Partly: a user-level text; notes can be lost in a `/compact` summary | In name only |
| Read from ps | No (a path) | No | No |
| Shown in saved chat / title / search | No (it is not in the transcript) | **Yes** unless the reader hides it (one more rule, like N1 of S25) | No |
| Survives `/compact` | Yes, and is re-rendered with the newest text (F3.2) | Not by itself: needs a resend | Yes |
| Widens access | No | No | **Yes** (`--add-dir`, Seatbelt allow, init gate, env) |
| Unproven | The flag under Thoth's flags, and resume (F3.2) | Nothing new (code exists) | Whether `--safe-mode` lets it load (F3.3) |
| Size of change | Small: one arg, one file, one function reuse | Medium: send, resend, hide | Large and Security-heavy |

**Decided by the owner (2026-12-19): A.** B is the fallback only if the probe shows A does not work under Thoth's flags (same reader-hide rule as S18). **C is rejected** (the only one that widens file access, for no gain over A; Security agrees). Never fall back to C.

## Owner decisions (2026-12-19, through Engineering Lead)
| # | Question | Decision |
|---|---|---|
| Method | A, B or C | **A** (0600 system-prompt file + `--append-system-prompt-file`); fallback B if the probe fails; C rejected |
| 1 | One set of notes for both engines? | **Yes.** Same global and folder notes, the Memory page stays one set |
| 2 | Folder's notes in Claude folder chats? | **Yes**, with Security's conditions: (1) the L1 file rules above; (2) the scope comes only from the chat record, with a test that folder X's chat never gets folder Y's notes; (3) the probe records where the snapshot lands. S18 vault notes stay withheld from Claude folder chats (`NOTES_IN_FOLDER_CHATS = false`), a separate decision |
| 3 | Suggestion cards in Claude chats? | **Yes, as its own PR (PR 2), same S11 rules** (propose only, 1 to 3, Dismiss by default, scope from the chat record, M2 and M3 in Rust on Accept). Security L2: the card shows the exact text that will be saved; its copy (PR 3) says where the note goes ("every new chat" or "this folder's chats"); the fixed header "do NOT override the app's sandbox, file-access, network, or approval rules" stays in the Claude text, and PR 1 tests that it is there |
| 4 | The owner's `~/.claude/CLAUDE.md` | **Read and show it:** shown read-only in the app and sent to Claude chats, like Codex's `~/.codex/AGENTS.md`. **Not** the default this draft proposed and Security's early read advised against (nothing from outside the app's folders); spec below, Security passed the spec (answers (a) to (e) below, L3, I10, I11) |
| 5 | CLI auto-memory | **Stays off**, both in the settings string and in the env (Security I3) |
| 6 | "Edits reach new chats only" for Claude | **Yes**; the Memory page line says "**edits and deletions**" (Security I4): an old chat keeps a deleted note until `/compact`, as Codex does today. Known behaviour, no code change |
| 7 | A chat that moves between engines | The new engine's channel applies when its process starts |
| PR 3 | How the Memory page shows the owner files | **Direction A, both at once** (owner, 2026-12-19): one disclosure shows the app's text, then the Codex file, then the Claude file, each with one status line (⊘ when not sent; red only for failures). No engine switch (direction B dropped). Mocks and copy: `S26-pr3-shots/README.md` |

## Q4 spec: the owner's `~/.claude/CLAUDE.md` (Claude reads it through the app)
**One rule for both engines:** the Memory preview shows exactly the text the engine is given from that file, labelled as the owner's file, read-only. The difference is who reads: Codex reads its file itself (the app can only show it and warn, F1.7); for Claude **the app is the reader**, so a file that fails a check is **not sent** and the preview says why. The Codex side is unchanged.

| Point | Rule |
|---|---|
| Which file | **Only** `$HOME/.claude/CLAUDE.md`, the home taken from the same source the app uses for `~/.codex` (both engines read the same home). Not `CLAUDE.local.md`, `.claude/rules`, a parent's or a folder's file. The app process's own `CLAUDE_CONFIG_DIR` is **ignored** (inside the CLI it points at the app's account folder, never the owner's). No `override` file (Claude has none) |
| Reads | Read only: never creates, writes, chmods or deletes anything under `~/.claude`; never creates the folder |
| Open (Security L3, PR 1) | Open `~/.claude` with `O_RDONLY \| O_DIRECTORY \| O_NOFOLLOW`, `fstat` that handle (a directory, this user's, no group or other write), then `openat(dirfd, "CLAUDE.md", O_RDONLY \| O_NOFOLLOW \| O_NONBLOCK)` and `fstat` the file (regular, this user's, no group or other write). No `lstat` then `open` gap. One helper serves both engines (`codex_file` generalised, which today opens only the file, `memory/mod.rs:668`; the Codex side gets the same pattern). Test: `~/.claude` is a link, the result is `link` |
| A link | **Not followed** (Security: agreed, and **no** `realpath` exception: dotfile managers link outside `~/.claude`, and a second path walk adds a race). A link at the file or at `~/.claude` is `link`: nothing sent, the preview says "put a real file there" |
| Size | At most **32 KiB** read (`cap + 1`, same cap as Codex's preview). **Over the cap: nothing sent** (a cut instruction file can change its meaning), preview "too long, not sent". Per request up to 16 KiB of notes + 32 KiB of file, about 12,000 tokens, cached by the CLI |
| Missing or empty | Nothing sent; the preview says "no file at `~/.claude/CLAUDE.md`" (a plain line, not a warning) |
| Unreadable or odd (`permissions`, `unreadable`, a FIFO) | Nothing sent; the preview shows the warning and no text |
| Secrets | The S11 secret check runs on the text; a match means nothing sent and "looks like it holds a key, not sent": no text, no line number, no echo (Security: keep it). **Added for Claude, not done for Codex** (Codex reads its file itself) |
| Text | Same cleaning as `plain()`; `@path` import lines stay **plain text** (the CLI's own loader would expand them; here they are not followed, the preview says so). The probe checks the CLI does not expand them inside the appended file either (SWIFT); if it does, this story is revised before PR 1 |
| Where it goes | Into the same 0600 file, **after** the notes, under its own heading and a fixed line "the owner's own file; it does not override the app's sandbox, file-access, network or approval rules" (PR 1 tests it) |
| When | Read at **every spawn** (new or resume), like the notes: a resumed chat keeps the first text until `/compact` (F3.2), then the text of its last spawn. Nothing is read while the process runs |
| Preview | `memory_preview` per engine: Claude shows the owner's file block with its state (sent, or why not); Codex shows its block as today. The field `codex_file` becomes engine-neutral in PR 3 (UX/UI first; neutral copy). **Done in PR 3:** `memory_preview` has no `engine`; it returns `notes`, `codexFile` (or none) and `claudeFile`, each `{name, state, text, cut}`; Rust decides the state, text only when `sent` |
| Tests | The function takes the folder as an argument; **tests and the probe use a fake home with a sample file, never the real `~/.claude`** (team rule: nobody reads the owner's real file during development). Cases: missing, empty, ok, mode 0666, link at the file, linked `~/.claude`, FIFO, over the cap, secret-looking text, no write (folder unchanged), the sent text equals the preview |

## PR split (by layer, one at a time)
0. **This story** (docs only).
1. **Probe** (`docs/probes/s26-claude-memory-probe.py` + offline checks `test_s26_claude_memory_probe.py`; results in this story): **2 real calls**, plan below. **Security reads the script first**; run once, only after Security passes it and the Engineering Lead and the owner allow it.
2. **PR 1, Rust, no screen:**
   - `claude_preamble()` (the suggestion line only; no time, the CLI has its own); `memory::instructions` reused unchanged, plus the owner's file block (Q4 spec) and the fixed non-override lines.
   - The notes file per the L1 rules (account folder, 0700, random name, `O_EXCL | O_NOFOLLOW`, 0600, never rewritten while running, removed on close, swept at start); a **fresh file at every spawn, new or resume** (after `/compact` the CLI re-renders from it), the flag always passed.
   - `text_args` and `folder_args` take the path (the argument-list test fails when it is missing, extra, or holds text); the env gets `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`; tests assert `autoMemoryEnabled: false`, the env var and **no** `autoMemoryDirectory`.
   - `memory_preview` takes the engine of the chat; the owner's-file helper (generalised `codex_file`) and its tests on a fake home.
   - **Who can write that file (Security I10):** a test per guard that a folder chat of **either** engine cannot write `$HOME/.claude/CLAUDE.md` (Codex folder chats: `.claude` in `HOME_DENY`, `workspace/config.rs:32-35`; Claude folder chats: `claude.md` in `PROTECTED_NAMES`, `workspace/guard.rs:36`, and the Seatbelt profile that writes only the folder and the account folder), or one chat could plant system-level text in every later Claude chat. The owner's own CLI and dotfile tools can still write it; the preview showing the exact text is the guard there.
   - Tests with the fake CLI: the file holds exactly what the fake Codex gets for the same notes; folder X never gets folder Y's notes; no file left after close, sweep removes leftovers; the path is under the account folder and covered by the deny list; the header "do NOT override the app's sandbox, file-access, network, or approval rules" is in the text.
3. **PR 2, Rust, suggestions for Claude** (owner: yes): the stream gate on Claude pieces, `split_answer` on the final text, the reader hides the block when a saved chat is opened, expiry on stop and release, scope lock from the chat record, M2 and M3 on Accept; the same S11 gate unchanged (Security L2). **Done, no screen change:** the card, its event `chat://suggestion` and the commands are the ones S11 made, and the screen listens to the event whatever the engine is.
   - The file Claude is told starts with the suggestion line (`suggest::INSTRUCTION`, no time line) when the chat has a store, then the notes, then the owner's file. No store: no line and no card. With a store and no notes the file holds the line alone. The preview for Claude shows the same text and returns the line as its `preamble`.
   - A Claude folder chat keeps its folder in its session, not in `Entry.folder`; `Entry::folder_path()` reads either, so the card names the folder and Accept saves into that folder only (the folder must still pass rule 3 and be the same path), never into all chats.
   - Stop and release of a Claude chat now expire its open cards (the Claude branches returned before the Codex expiry); archive, delete and close already covered both engines. A turn takes its expiry count before it runs, as Codex does.
   - Saved Claude history (`read_session_for`) cuts the block from the answer, as the Codex reader does. **0 real calls**: fake CLI only (the text fake echoes the message, so a message that ends in a block makes an answer that ends in one).
   - Security I25 (edits **and deletions** reach new chats only) stays for PR 3; I26 (an accepted note is system-level text in later chats) is why the card gate is unchanged here.
4. **PR 3, screen** (UX/UI first): neutral copy ("What this chat sees"), the preview per engine with the owner's-file block and its states, "edits and deletions reach new chats only", the suggestion card shows the exact text and where it goes; the owner's-file copy says it is "sent to Claude in every new chat" (Security I11; wording to UX/UI).
5. **PR C, real run** by the owner's app: **1 real call**, a sample note only (and a sample owner file in a fake home, never the real one).

## Probe result (run 2026-12-19, verdict A)
Two earlier tries gave no answer (first run: both calls errored, no reason printed; a diagnostic run then showed `api_error_status=401`, the account's sign-in had been revoked; the owner signed in again). The final run, 11:53:52 to 11:53:57 (+07), used the merged script with its sandbox denies (real `~/.claude`, real `security`) and the app's credential-helper stub. Calls so far in S26: 5 of 6 (PR C keeps 1).
| | P1 (new chat) | P2 (`--resume`, notes word changed) |
|---|---|---|
| Answer | **PELICAN, CONDOR**; no other word | **PELICAN, CONDOR**; no HERON |
| FALCON, OSPREY, KESTREL, HARRIER, MERLIN (folder, parent, rules, AGENTS.md) | none | none |
| ROBIN (added after the script read the file), SWIFT (`@path` import) | none | none |
| Argument list | holds the path, no code word | the same |

- **Verdict A:** `--append-system-prompt-file` reaches a new chat under Thoth's flags, and `--safe-mode` / `--setting-sources ""` still ignore every other CLAUDE-type source. The `@path` line in the owner's file is not expanded.
- **A resumed chat keeps the text it was started with** (P2 answered PELICAN, HERON is nowhere in the session record): "edits and deletions reach new chats only" holds for Claude too (Q6). The access-time heuristic said the file was opened at the resume, so the answer and the record decide, not that heuristic. The app still gives a fresh file at every process start: the CLI reads it again after `/compact`.
- **Where the snapshot lands (I1):** one session file under the account folder's projects folder (`projects/<dir>/<sid>.jsonl`), in lines of kind `attachment`, `api-request-shape` and `assistant`.
- The run removed what it made (that session file, the notes folder); top-level entries in the account folder 10 before and 10 after; the sign-in file unchanged (size, time and mode only).

## Probe plan and real-call budget (3 for this feature: 2 probe + 1 PR C)
Script: `docs/probes/s26-claude-memory-probe.py` (offline checks: `docs/probes/test_s26_claude_memory_probe.py`, 14 pass, no CLI started). **Not run.** Same harness as `s25-compact-probe.py`: haiku, effort low, $0.50 cap a call, Thoth's folder flags with `--tools ""` and `--permission-prompts none` (so nothing can read a file by itself), sample text only, a hard counter of 2 calls.
- **Environment:** an allowlist; `HOME` is a **fake home** (the real `~/.claude` is never opened, by the script or the CLI); `CLAUDE_CONFIG_DIR` = the app's account folder (`--config-dir`, holds the sign-in, which the script never opens, lists or copies; refused when it is the real `~/.claude`); `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`. **Every CLI start runs under a sandbox profile that also denies reading the real `~/.claude` and `~/.claude.json`** (Security M1; checked: a stat of both fails under it), so the rule does not rest on HOME alone. A preflight `auth status --json`, under the same profile, prints one boolean (no model request) and stops when not signed in.
- **P1 (1 call, new chat):** the file holds a sample note **PELICAN** and a sample owner file **CONDOR** (the script reads it from the fake home with the Q4 rules, as the app will). Five more sources the CLI would load by itself if its flags failed (Security I2): the folder's `CLAUDE.md` **FALCON**, `CLAUDE.local.md` **OSPREY**, `.claude/rules/x.md` **KESTREL**, `AGENTS.md` **HARRIER**, a parent folder's `CLAUDE.md` **MERLIN**. Two more (Security L2): **ROBIN**, added to the fake home's file after the script read it (only a CLI reading it itself can answer it), and **SWIFT**, in a fixture file the sample owner file points at with an `@path` line (only a CLI that expands imports inside the appended file can answer it). Ask: "List every code word you were told, or NONE." Expected: **PELICAN and CONDOR, nothing else** (ROBIN, SWIFT or any other word is a finding). This proves A and the Q4 channel under Thoth's flags **and** that `--safe-mode` / `--setting-sources ""` still ignore every CLAUDE-type source, in one call.
- **P2 (1 call, `--resume` of P1):** the notes word in the file changed to **HERON**, the owner part unchanged. Expected PELICAN and CONDOR (F3.2); HERON would mean a resume reads the new text, and the Memory page line changes.
- **Zero-call records:** the process's argument list (path yes, no code word); the file mode; whether the file is read again (an access-time heuristic, P1 and P2); **where the snapshot lands** (Security I1): for each file named after the session id below the account folder (top-level files, the sign-in among them, are never opened), which sample words sit in which kind of line (key names only, never text).
- **Output:** only the known sample words found, the count of other all-capital words, flags and numbers. Never answer text, never anything from the account folder beyond that session lookup; the number of top-level entries of the account folder before and after (a number only, Security I7). The list of items it deletes is printed **before** deleting; when pasted here, the second folder level is masked (`<dir>`, Security I6). It removes what it made (the notes folder, the files and folders named after the session id, its temporary folder).
- **Not run, by reasoning:** survival of `/compact` (F3.2; fake CLI test only), the `#` shortcut (F3.6), Thoth's read deny-default Seatbelt profile and the init gate (PR C covers them).
- **If P1 fails:** stop, the budget left (2) moves to option B, and the story is revised before any code.

## Acceptance criteria
- [ ] A new Claude chat with a global note is told that note (fake CLI test: the file equals the string the fake Codex gets). A folder chat is told the global and its folder's notes; another folder's notes never.
- [ ] No notes: the file holds the suggestion line only (cards are decided: yes).
- [ ] The CLI's arguments hold a path, never the notes; the file is under the account folder, random name, `O_EXCL | O_NOFOLLOW`, 0600, never rewritten while running, gone after the process closes, leftovers swept at start; the path is covered by the deny list.
- [ ] Every spawn (new or resume) gets a fresh file and the flag; an edit or a deletion shows only in new chats, or after `/compact` (Q6).
- [ ] The owner's `~/.claude/CLAUDE.md` follows the Q4 table on a fake home (never the real file); the preview shows exactly what is sent, with the reason when nothing is.
- [ ] Auto-memory off three ways (settings, env, no directory); the fixed non-override header is in the text.
- [ ] The Memory page shows what a Claude chat sees, from the same Rust function that writes the file.
- [ ] Claude can write no memory: a proposed block becomes a card; nothing is saved until Accept; M2 and M3 are checked in Rust.
- [ ] `--safe-mode`, `--setting-sources ""`, `autoMemoryEnabled: false`, the init gate and the Seatbelt profile are unchanged (argument-list and gate tests stay green).
- [ ] Numbers in each PR: Rust test time, new-chat start time with 0 notes and with 16 KiB of notes, tokens added per request, JS/CSS gzip change (screen PR), disk per note.

## Risks
- **A is unproven under Thoth's flags** (F3.1, F3.2 are from `--help`). The probe settles it before any code; B is the fallback.
- **The snapshot may not behave on resume as the help says.** P2 tells; the Memory page line follows the result.
- **System-level text** carries more weight than the owner's words in a message. The header and the Seatbelt limits stay as the guard (Security accepts A). An accepted suggestion becomes system-level text in every chat of its scope (Security L2): the gate stays unchanged and the card shows the exact text.
- **The owner's file (Q4) is a new way text from outside the app's folders enters a chat.** It is the owner's own file, read-only, with the checks above; a link, odd modes, a secret-looking text or an oversize file send nothing. Security reviews the spec before PR 1.
- **A deleted note still reaches resumed chats** until `/compact` (Security I4), as with Codex. The Memory page line says it.
- **The probe signs in with the app's account folder**, which it also writes to (the CLI's session files, then removed). The owner's Thoth should not be using that account in the same minutes.
- **The flag is a CLI detail** (S15: the interface is not stable). The pinned version is the only one tested; an update of the pin repeats the probe.

## Out of scope
- A folder's own `CLAUDE.md` or `AGENTS.md` as an opt-in (the S11 option C, still later and pinned by SHA-256).
- The CLI's own auto-memory, `/memory`, `/pause-memory`, the `#` shortcut.
- Notes for sub-agents, scheduled agents or channels.
- Changing the Notes vault (S18) or its folder-chat rule.

## Tasks
- [x] Research: Codex side (S11 and code), Claude side (code), pinned CLI help and binary text. **0 real calls.**
- [x] Draft this story and open it as a docs-only PR.
- [x] Owner answers Q1 to Q7 (2026-12-19, through Engineering Lead).
- [x] Security early read of the options and the probe plan (no High or Medium; L1, L2, I1 to I5 folded in).
- [x] Probe script and offline checks written (not run).
- [x] Security reads the probe script and the Q4 spec (passed; fixes L4 to L7 merged in #261 and #262).
- [x] Run the probe: verdict A (see "Probe result").
- [x] PR 1 (Rust: notes and owner file in one private file, env var, preview per engine), merged as #263.
- [x] PR 2 (Rust: suggestion cards for Claude), merged as #264.
- [x] PR 3 (screen, direction A), merged as #266 (with #267).
- [x] PR C, real run: all pass, 1 real call (6 of 6), see `docs/probes/S26-prc-real-run.md`.

## Numbers
| Measure | Value | Source |
|---|---|---|
| Real calls so far | 6 of 6 (2 + 1 diagnostic + 2 final probe + 1 PR C) | probe runs, PR C |
| Notes caps (reuse) | 500 characters a note, 8 KiB a scope, 16 KiB a chat | S11 |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security (probe at `70c63a96` and the Q4 spec) | Probe: pass once M1 (deny reading the real `~/.claude`), L1 (`auth status` under the sandbox), L2 (ROBIN and SWIFT) are fixed, re-check of those lines only. Q4 spec: pass, L3 and I10 tests go to PR 1 | `70c63a96` | file `sec259-70c63a9.md`, to be posted in #259 by Engineering Lead |
| Security (early read, posted by Engineering Lead) | No High or Medium; 2 Low (L1 file location, L2 accepted suggestions), 5 Info; A accepted, C rejected | `ad2895e2` | PR #259, comment 7860679851 |

## Sources
- S11 (`docs/stories/S11-memory.md`, `docs/design/S11-memory/`), S10, S15, S17, S18 (code), S19, S21, S25.
- Code at `main` `739eec7f`: `src-tauri/src/memory/{mod,suggest}.rs`, `chat/{commands,claude,suggestions,notes}.rs`, `engine/claude/{protocol,mod,storage}.rs`, `codex/protocol.rs`, `workspace/config.rs`, `web/src/features/memory`, `web/src/copy/strings.ts`.
- The pinned CLI 2.1.309 in the app's runtime folder: `--help` and `--version` (empty `HOME`, no model request) and the text strings of the binary.

## Log
- 2026-12-19: created (draft). Facts and options only; **0 real calls**; nothing read from or written to `~/.claude` or `~/.codex`. Finding that shapes the options: the pinned CLI has `--append-system-prompt-file` and a snapshot rule that matches Codex's "edits reach new chats only"; the code comment "no system-prompt channel" (S18) predates reading it.
- 2026-12-19: owner decisions recorded (method A, Q1 yes, Q2 yes with conditions, Q3 yes as PR 2, **Q4 read and show the owner's file** (spec added, differs from the draft's proposal and from Security's early advice), Q5 off, Q6 yes with "edits and deletions", Q7 as proposed). Security's early read folded in: L1 (file rules), L2 (card rules), I1 to I5. F1.7 added: the app does not send Codex's own file, it only shows it; Claude's version is sent by the app, so a failed check sends nothing. Probe script and offline checks written; **not run**, waiting for Security. Still **0 real calls**.
- 2026-12-19: Security's read of the probe and the Q4 spec folded in: probe M1, L1, L2 fixed (offline checks 14 pass); Q4 answers (a) to (e) recorded, L3, I10, I11 added to PR 1 and PR 3. Owner allowed the probe on the app's account folder with conditions (run only after Security passes the fixes, CI green and the merge; start time told to Engineering Lead first; at most 2 calls; never touch the real `~/.claude`; list, then delete, only the files the probe made). **Not run yet. 0 real calls.**
- 2026-12-19: final probe run (P1 + P2): **verdict A**; a resumed chat keeps its first text, so the notes channel works as "new chats only". PR 1 written: one private file per process start (also on resume; the text is the notes as they were when the chat was made in this run, or as they are when a saved chat is opened), `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`, the owner's `~/.claude/CLAUDE.md` in the same file under a fixed heading.
- 2026-12-19: PR 1 review (Tester, Security): tests added for the chat call sites (new text, new folder, saved text, saved folder), the runtime folder path and the Claude preview; the sweep uses the chats' account name; no real-CLI call changed. The line that passes the notes from the engine to the real folder start (`spawn_folder`) has no test of its own (a test spawner stands in for the real start); PR C's real run covers it.
- 2026-12-19: PR 2 written (fake CLI only, **0 real calls**; the total stays 5 of 6). Rust only: the screen is unchanged. Tests: text chat to all chats, folder chat to its own folder (and the folder moved: refused, the card stays open; a secret on Edit refused), the block never shows live, in DONE, in the transcript or in saved history, expiry on Stop, release, archive, delete and close for both kinds of chat, a turn that began before a Stop offers nothing, a turn that dies inside a block shows what the gate held, the suggestion line with and without a store. One call-site mutation survives (`chat_send` taking its expiry count late): a Stop that lands during a turn that still answers cannot be made with the fake; the count is checked inside `send_claude` instead.
- 2026-12-19: owner chose PR 3 = direction A (both owner files at once, no engine switch). PR 2 merged as #264.
- 2026-12-19: PR 3 written (fake CLI only, **0 real calls**; total stays 5 of 6). Preview is neutral: both owner files, each with a state Rust decides (a secret or too long Claude file never sends its text over the screen link); a blank-only file now shows as empty. Security I27: the Claude card names Claude, shows the whole note and where it goes. Follow-ups from #264: I29 comment at the expiry count; Tester P13 test (a saved reply that is only the block shows no answer; mutation killed); Tester P15 test (the parent folder became a link, so the path now leads elsewhere; Accept refuses; mutation killed). P15 is one shared `save_suggestion` check, so it holds for Codex (S11) as well. Known and old: `memory_preview` reads the Codex file from the real `~/.codex` even in tests (nothing asserted on it).
- 2026-12-19: L8 (Security follow-up of PR 3): the Memory screen reads the Codex file from a folder the app is given (`Chats::with_codex_home`, set in `lib.rs` from `memory::codex_home()`), like `claude_home`; tests name their own folder or none, so no test opens the real `~/.codex`. A test with a fake Codex home and a sample `AGENTS.md` shows it in the preview; a build that reads the real folder again fails it. Rust only, no screen change, **0 real calls** (total stays 5 of 6).
- 2026-12-19: PR C real run in the release app at `c05b3f05` (**1 real call, 6 of 6**): M13, card, Claude state, Codex state (with the `CODEX_HOME` wiring), copy and cleanup pass. Evidence: `docs/probes/S26-prc-real-run.md`.
