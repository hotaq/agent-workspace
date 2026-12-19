# Memory notes performance in a Thoth Claude chat

Measured on `main` (`28d49865`, macOS arm64) to close the open measurement gaps from [S11 retro](../retro/2026-12-05-s11-memory.md#open-follow-ups) and [S26](../stories/S26-claude-memory.md). **0 real Claude calls** were made (no prompt sent to any model).

## Summary of numbers

| Metric | 0 notes | 16 KiB notes (8 KiB global + 8 KiB folder) | Delta (16 KiB − 0) |
|---|---:|---:|---:|
| **New chat start (`new_claude_folder_chat` IPC, UI ready)**, median / p90 (`n=10`) | 4.39 ms / 4.94 ms | 7.06 ms / 7.57 ms | +2.67 ms / +2.63 ms |
| **CLI `initialize` handshake (`control_request` → `control_response`)**, median / p90 (`n=10`) | 144.33 ms / 167.14 ms | 141.03 ms / 172.22 ms | −3.30 ms / +5.09 ms |
| **Total until CLI initialized (IPC + `initialize`, 0 prompts)**, median / p90 (`n=10`) | 150.01 ms / 171.09 ms | 148.75 ms / 179.13 ms | −1.26 ms / +8.04 ms |
| **Thoth process RSS (after `initialize`)**, median / p90 (`n=10`) | 114.17 MiB / 114.17 MiB (116,912 KiB) | 113.17 MiB / 113.36 MiB (115,888 / 116,080 KiB) | −1.00 MiB (noise floor) |
| **Claude CLI child RSS (after `initialize`)**, median / p90 (`n=10`) | 210.67 MiB / 211.03 MiB (215,728 / 216,096 KiB) | 210.72 MiB / 211.11 MiB (215,776 / 216,176 KiB) | +0.05 MiB (+48 KiB) |
| **System-prompt file size (`--append-system-prompt-file`)** | 364 B (`suggest::INSTRUCTION` only) | 17,119 B (`+16,755 B` over 0 notes) | +16,755 B |
| **Token estimate (`tiktoken` `cl100k_base` / `o200k_base`, offline)** | 79 / 79 tokens | 4,686 / 3,136 tokens | +4,607 / +3,057 tokens |

Baseline Thoth RSS before starting any Claude chat was **112.66 MiB** (`115,360 KiB`), alongside the prewarmed `codex` app-server child at **87.48 MiB** (`89,584 KiB`).

## Rust micro-benchmark (16 KiB of notes, 500 iterations)

Measured inside the running debug binary after 20 warmup iterations (`Memory::perf_read_both`, `Memory::section_for`, `Chats::claude_instructions`, in-memory formatting, and `memory::prompt_file::write`):

| Operation | Median | p90 | Mean |
|---|---:|---:|---:|
| Memory store read (`hold` + read `global.json` & folder JSON + `clean()` check on 24 notes) | 1.935 ms | 2.127 ms | 1.977 ms |
| In-memory prompt assembly (`memory::section` + `memory::claude_text`) | 0.142 ms | 0.154 ms | 0.146 ms |
| Combined `Memory::section_for` | 2.087 ms | 2.306 ms | 2.143 ms |
| Full `Chats::claude_instructions` (store read + `claude_home` check + assembly) | 2.093 ms | 2.326 ms | 2.147 ms |
| Private prompt file write (`memory::prompt_file::write`, 0600 temp file, 17,119 B) | 0.057 ms | 0.086 ms | 0.068 ms |

## System-prompt file breakdown & token estimate

- **Sample notes composition (16 KiB cap = `2 × 8,192 B`):**
  - `All chats` scope: **8,192 B** total — 9 English notes (`4,096 B`, 8 × 500 B + 1 × 96 B) and 3 Thai notes (`4,096 B`, 450 + 450 + 465 Thai chars + 1 `.`).
  - `This folder` scope: **8,192 B** total — 9 English notes (`4,096 B`) and 3 Thai notes (`4,096 B`).
  - Total note payload: **16,384 B** (50.0% English, 50.0% Thai).
- **Prompt file on disk (`0600` in `<account-dir>/memory-prompt/`):**
  - **0 notes:** **364 B** (`suggest::INSTRUCTION` line only, since the store is enabled).
  - **16 KiB notes:** **17,119 B** = 364 B suggestion line + 225 B fixed `HEADER` + 49 B markdown headings/separators + 16,384 B note text + 48 B (`- ` prefixes) + 49 B newlines.
- **Token estimation method:** Anthropic does not ship an offline tokenizer (the SDK `count_tokens` method requires an API call), so counts were computed offline with `tiktoken` (`cl100k_base` and `o200k_base`) on the exact generated prompt files:
  - **English note lines (`8,245 B`, 18 lines):** **1,837 tokens** in both `cl100k_base` and `o200k_base` (~4.49 B/token; naive `bytes / 4` gives **2,061 tokens**).
  - **Thai note lines (`8,209 B`, 2,749 chars, 6 lines):** **2,706 tokens** in `cl100k_base` (~0.98 tokens/char, ~3.03 B/token) vs **1,156 tokens** in `o200k_base` (~0.42 tokens/char, ~7.10 B/token). Because each Thai scalar takes **3 UTF-8 bytes**, `bytes / 4` (~2,052 tokens) sits between the two BPE vocabularies, while tokenizers with small Thai merge tables approach ~1 token per Thai character.

## Method

1. **Isolated environment:** Built a disposable debug `agent-workspace` binary (`CARGO_INCREMENTAL=0`, separate bundle identifier) pointing to an isolated `<app-data>` directory, an empty sample `HOME`, an empty `THOTH_DEV_CLAUDE_HOME`, an empty `CODEX_HOME`, and a sample project folder (`<sample-project>`). The owner's real notes, app data, `~/.claude`, `~/.claude.json`, `~/.codex`, and `~/.claude/CLAUDE.md` were never read or modified.
2. **Pinned CLI & prewarm state:** Copied the pinned Claude CLI (`2.1.309`, `275,923,296 B`) into the isolated runtime directory. `prewarm()` populated the binary verification cache (`sha256` + `codesign`) and status cache at launch (a debug flag returned `Ready` after `auth status` ran against the empty account dir so no real credentials were needed). A 1-chat warmup ran before timed iterations.
3. **Timing & RSS (`n = 10` per case):** Each run called `Chats::new_claude_folder_chat` (`claude-haiku-5-5`), read the written prompt file size from `<account-dir>/memory-prompt/`, ran `control_request: initialize` until `control_response` (`ok: true`) with 0 prompts, sampled RSS via `/bin/ps -o rss= -p <pid>`, and closed the unsaved session before the next run.

## What was not measured and why

- **First real model turn (`system/init` and API prompt-cache / TTFT latency):** Skipped by the 0 real Claude calls rule; in Claude CLI stream-json mode, `system/init` and server tokenization happen only after sending a `user` message.
- **Release `.app` bundle & WebKit XPC helper RSS:** Measured the debug `agent-workspace` binary (with its live WebView window) without creating a `.app` bundle to avoid duplicate Spotlight/Launchpad entries and keep disk headroom above 25 GiB. macOS `com.apple.WebKit.*` content processes run under `launchd` rather than as direct child PIDs of Thoth, so `ps` on the Thoth PID captures the Tauri/Rust host process RSS (~113–114 MiB).
- **Cold binary verification (`sha256` + `codesign`) and uncached `auth status`:** Already profiled in S19 (`prewarm` runs them at app launch before chat creation).
- **Owner's `~/.claude/CLAUDE.md` (up to 32 KiB cap):** Excluded via empty `THOTH_DEV_CLAUDE_HOME`; when present, it appends up to 32 KiB (~8,000+ tokens) after the 16 KiB notes.
- **Official Anthropic server-side token count:** Unavailable offline (`anthropic` SDK token counting uses a remote endpoint).
