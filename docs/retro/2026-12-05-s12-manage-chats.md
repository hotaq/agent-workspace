# Retro: S12 manage chats (2026-12-05)

## What happened

- **Saved text and folder chats can be renamed, archived, restored or permanently deleted.** The owner chose a row menu and a right-click menu, an Archived list, and a Delete confirmation under the row with Cancel focused. The Rust commands check that the app owns each thread. A probe with isolated threads on Codex 0.169.0 showed that deletion from a second process fails when the thread's writer is still open. The app uses the owning process for open chats. [Story (#82)](https://github.com/hotaq/agent-workspace/pull/82) · [Rust and probe (#83)](https://github.com/hotaq/agent-workspace/pull/83) · [Screen (#85)](https://github.com/hotaq/agent-workspace/pull/85)
- **The MCP chip stays visible while it refreshes after a replacement process starts during Send.** The refresh is scoped to the affected folder chat and can complete while the turn is running. [MCP restart (#84)](https://github.com/hotaq/agent-workspace/pull/84)
- **The story PR (#82) used CI only.** The Rust PR (#83) took two rounds. The second round covered stale archive records, failed commands that left an unusable connection, and text chats whose ownership could still be verified after a folder record failed. The MCP PR (#84) passed in one round. The screen PR (#85) reached the FLOW 6 cap after two rounds. The Lead ruled on the 512-byte title at the 480 px window minimum, then Tester verified that specific correction. The focus follow-up (#88) passed in two rounds. [#82](https://github.com/hotaq/agent-workspace/pull/82) · [#83 QA](https://github.com/hotaq/agent-workspace/pull/83#issuecomment-7439018755) · [#84 QA](https://github.com/hotaq/agent-workspace/pull/84#issuecomment-7438848664) · [#85 cap and fix](https://github.com/hotaq/agent-workspace/pull/85#issuecomment-7439091231) · [#88 QA](https://github.com/hotaq/agent-workspace/pull/88#issuecomment-7439295715)
- **The last-row check missed the combination of a maximum title and minimum height.** A short title fit after the group could scroll the confirmation into view. A 512-byte title still pushed both buttons below the bottom bar at 420×480 and 1200×480. The final fix displays the title on at most two lines and keeps the full accessible name. [Round 2 block](https://github.com/hotaq/agent-workspace/pull/85#issuecomment-7439010767) · [Targeted verification](https://github.com/hotaq/agent-workspace/pull/85#issuecomment-7439091231)
- **The first confirmation test used keyboard dismissal.** After #85 shipped, the owner saw a persistent white ring when a mouse click on Cancel moved focus back to the row in the native app. #88 reused the existing deferred-ring helper and distinguished pointer dismissal from keyboard dismissal. Its first round covered Cancel and the ⋯ button and missed clicks on a group heading, where focus fell to the page body. Round 2 restored focus only when the click left it on the body. Clicks on Search and the composer retained focus in those fields. [Focus fix (#88)](https://github.com/hotaq/agent-workspace/pull/88) · [Outside-click repro](https://github.com/hotaq/agent-workspace/pull/88#issuecomment-7439222633) · [Retest](https://github.com/hotaq/agent-workspace/pull/88#issuecomment-7439295715)

## Numbers

| Measure | Before | After |
|---|---|---|
| CI JavaScript bundle | 357.77 kB (111.20 kB gzip) | 368.65 kB (114.26 kB gzip) |
| CI CSS bundle | 28.36 kB (6.42 kB gzip) | 31.20 kB (6.83 kB gzip) |
| CI Vitest | 382 passed | 389 passed |
| CI Rust | 200 passed, 1 ignored | 207 passed, 1 ignored |
| CI WebKit | 23 layout + 4 motion | 29 layout + 4 motion |

CI compares the last main build before S12 (`7506305`) with the final S12 PR head (`b89c61c`). [Base CI](https://github.com/hotaq/agent-workspace/actions/runs/47516009253) · [Final CI](https://github.com/hotaq/agent-workspace/actions/runs/47528248980)

## Lessons

1. **Combine the longest allowed value with the smallest window.** For a list dialog, put that value on the last row and check that its buttons fit above the sticky bar at both layout widths.
2. **Use the shared focus helper when the app restores focus.** Check mouse and keyboard dismissal separately. Include a click on blank space and a click on a control that takes focus. In WebKit, assert both the focused element and its visible outline before and after the first key.

## Open follow-ups

- Reopening a folder chat does not restore a live Blocked line. Codex keeps no history item for that refusal. [S10 notes](../stories/S10-work-folder.md#open-follow-ups)
- The reported first start of about 60 seconds after reboot has yet to be measured. [S10 notes](../stories/S10-work-folder.md#open-follow-ups)
- Send again after a timeout opens through `chat_start` and hides the MCP chip while its status reloads. [MCP QA](https://github.com/hotaq/agent-workspace/pull/84#issuecomment-7438848664)
- Add the first-key assertion after clicking a group heading to the permanent WebKit test. Tester verified it with a temporary test at both widths. [Focus QA](https://github.com/hotaq/agent-workspace/pull/88#issuecomment-7439295715)
