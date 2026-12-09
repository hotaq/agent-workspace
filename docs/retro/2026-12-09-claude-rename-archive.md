# Retro: Claude Rename, Archive, and Unarchive (2026-12-09)

## What shipped
- **Claude chat management ([PR #140](https://github.com/hotaq/agent-workspace/pull/140), merged at `c520ab3`):** Saved Claude chats now support Rename (`F2` and menu), Archive, Unarchive, and Archived listing with the same menu labels, keyboard shortcuts, focus restoration, and Delete confirmation wording as Codex.
- **App-owned metadata (`ChatIndex`):** Custom titles (`title: Option<String>`) and `archived` flags are stored atomically in `ChatIndex` (`0600`, `flock`-serialized) without modifying Claude session JSONL files. Existing index files without `title` remain readable, and `IndexFull` / `UnsafeFolder` fail closed without losing entries.
- **Signed-out & lazy operation:** Rename, Archive, Unarchive, and Archived listing work while signed out and without spawning a Claude process; archiving closes any live session and blocks reopen/send until unarchived.

## What went well
- **Single-round review:** Both Security and Tester passed PR #140 in Round 1 with 0 blockers and 0 follow-ups ([CI #48341246877](https://github.com/hotaq/agent-workspace/actions/runs/48341246877) 3/3 green).
- **Clean parallel work with S16 (#141):** Changes stayed focused on chat management (`ManageChat.tsx`, `Chats.tsx`, `store`, `chat/claude.rs`), avoiding conflicts with UX/UI and Dev 2's engine switch work.
- **Reused validation and UI logic:** Shared `valid_title` / `is_unsafe_title_char` helpers on Rust and existing row-action menus on Web kept the bundle change negligible (`index.js` `407.18 kB`, `-0.04 kB` gzip; `index.css` `40.19 kB`, `0 B` diff).

## What caught us before review
- **Ignored benchmark signature (`63a61d3`):** Adding the `archived` argument to `claude_list_rows` broke compilation of the `#[ignore]` benchmark test in `claude_tests.rs`. → Compile test targets immediately after changing helper signatures used by `#[ignore]` tests.
- **Colliding synthetic test ID (`63a61d3`):** Reusing `id(2)` in `claude_title_and_archive_persist_atomically_and_fail_closed` collided with entries created by `nearly_full(0, &long)`. → Pick a disjoint ID range (such as `id(900_000)`) when combining explicit entries with helper-generated index fillers.

## Numbers
| Measure | PR #140 (`63a61d3`) |
|---|---|
| CI Rust (`check, test`) | 386 passed, 1 ignored (+2) |
| CI Web (`vitest`) | 531 passed (+2) |
| CI E2E (`WebKit`) | 85 layout + 4 motion (+2) |
| CI JS / CSS bundle | `407.18 kB` (`125.80 kB` gzip, `-0.04 kB`) / `40.19 kB` (`0 B` diff) |
| macOS local tests | `store::` 18/18, `claude` 48/48 (2 ign.), `chat::tests::manage` 6/6, E2E 16/16 |

## Not checked yet
- **Live Anthropic account round-trip:** Automated Rust, Vitest, and WebKit E2E checks passed and the owner approved from screenshots; live Claude sign-in and `--resume` after archive/unarchive were not run against an external account during PR #140.
