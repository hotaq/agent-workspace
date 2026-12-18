# S25 PR C: `/compact` in a Claude chat, real-app run

Real shots of the app built from `main` `c4128d1a` (PR 3 merged). Own test copy of the app with its own data folder, plain chat, sample prompts only. **3 real Claude calls** (Haiku 5.5, Medium). With the 2 calls of the probe that is 5 of the owner's 5 (D4). The shots were taken with the window 1200 px wide (eight shots) and 420 px wide (one shot), and the files are scaled (1366×912 and 716×1366), so their size is not the window width.

No test in this PR writes the owner's real HOME or Library: the run used its own app identifier and data folder, and the PR only adds docs.

## Calls

| # | What was sent | Result |
|---|---|---|
| 1 | "Remember the word pylon. Reply OK." | "OK" |
| 2 | `/compact` (Rust writes the fixed line) | Pending line, then the divider. CLI record: manual, 2504 tokens before, 712 after, 2877 ms. About 2.7 s from Enter to the divider on screen. |
| 3 | "What word did I ask you to remember?" | "The word was pylon." The chat continues after a compaction. |

## Shots

| File | What it shows |
|---|---|
| `1200-empty-chat.png` | `/compact` on an empty Claude chat: "Nothing to compact yet. Send a message first." (0 calls) |
| `1200-compact-args.png` | `/compact keep x`: "Type /compact on its own. Instructions after it aren't supported yet. Nothing was sent." (0 calls) |
| `1200-after-turn1.png` | After call 1: reply "OK" and the ring beside the model name |
| `1200-pending.png` | Taken in the same step as Enter: spinner and "Compacting the context…" under the reply's "…" |
| `1200-divider-no-ring-yet.png` | The divider "Context compacted" right after it appears: the ring is not drawn yet |
| `1200-divider-ring.png` | A few seconds later: the ring is back ("Context 1% used · 3k of 1.0M tokens") |
| `1200-continues.png` | After call 3: the divider stays, the answer names the word |
| `1200-reopen-after-relaunch.png` | App closed and opened again, chat opened from the sidebar: the two real exchanges only, no divider (D3), no summary text, no command text |
| `420-continues.png` | Same state as `1200-continues.png` at 420 px (the ring is hidden at this width) |

## What the run settled

- **R3 (summary and command lines):** the CLI's session file for the chat holds one `compact_boundary` record (trigger `manual`) and one `isCompactSummary` user record, plus wrapped command lines. Thoth's own transcript file for the same chat holds the 4 real lines and none of those. A reopened chat shows only real messages.
- **D3:** the divider is live only; after a restart it is gone, as designed.
- **Ring:** it comes back by itself after the compaction. The ring's "3k" (from `get_context_usage`) is larger than the CLI's `post_tokens` 712, as F5 found: `post_tokens` is not the new size.
- **N1:** no summary or command text appeared in the reopened chat.
- **N2:** the compaction events were decoded as expected (divider drawn, no error, no stuck pending line). CLI 2.1.309 in every record.
- **Pending line:** caught on the first try, in the same step as Enter.

## Not done, and why

- Folder-chat row ("Not available in folder chats yet") in the real app: the native folder picker could not be driven in the background. The 1200/420 e2e covers it with a mock.
- `get_context_usage` reply size (Security I1 to I3): the app does not log it, so **unverified** here.
- N3 (ring updating once before an error): no error happened, not forced.
- A 420 px shot of the pending line: only one try was allowed for it at 1200.

## Setup note

A first try with a copy of the app and a link to the smoke data folder showed "Claude · not set up yet": Claude's sign-in seems to belong to the data folder's path, not to its content (inferred, not proven). The run then used a build of the same commit with the smoke folder's own identifier (only a build setting, no code change), signed with an ad-hoc signature.
