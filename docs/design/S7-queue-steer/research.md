# S7 research: how other apps queue or steer while the agent works

Searched 2026-12-03, public pages only, no sign-ins. Nothing copied into the repo. "(forum)" or "(third-party)" means the fact comes from a user post or a blog, not from the app's own docs: treat it as unverified. Behavior changes often between versions.

| App | Enter while working | Other way | Shows the waiting message | Edit / remove | How many | Source |
|---|---|---|---|---|---|---|
| ChatGPT (web) | Send is off; Stop takes its place | none | n/a | n/a | 0 (no queue) | [forum](https://community.openai.com/t/restore-chatgpts-stop-button-without-errors/1132068), S4 `research.md` |
| Claude Code (CLI) | **queues** (third-party; a bug report says the docs claimed Enter interrupts) | Esc stops | queued text in gray until Claude picks it up (third-party) | not built; open feature requests ask for view / delete / reorder | several | [MemoryLake](https://www.memorylake.ai/blogs/claude-code-queue-messages), [issue #36817](https://claudeissues.com/issue/36817-feature-tui-queue-management-for-messages-sent-during-active-task-view-delete-re), [issue #36326](https://claudeissues.com/issue/36326-bug-docs-say-enter-interrupts-mid-task-but-it-only-queues-the-message) |
| Codex CLI | **steers** (since about Feb 2026; queued before) (third-party) | **Tab queues** for the next turn | not stated | not stated | several, in order | [Daniel Vaughan](https://codex.danielvaughan.com/2026/03/29/codex-cli-mid-turn-steering/), [MemoryLake](https://www.memorylake.ai/en/blogs/codex-steer-vs-queue) |
| Codex app (desktop) | a setting: "Follow-up behavior" Queue or Steer | a one-message shortcut does the other (Cmd+Enter or Cmd+Shift+Enter; sources disagree) | not stated | not stated | not stated | [forum](https://community.openai.com/t/codex-follow-up-behavior-require-cmd-enter-settings-ignored/1378782), [MemoryLake](https://www.memorylake.ai/en/blogs/codex-steer-vs-queue) |
| Cursor agent | **queues** (setting "New Messages": Queue or Steer) | **Cmd+Enter** sends now (steer at the next tool call); "Send Now" on a queued item | queued item in the chat | Send Now; others not stated | several | [Cursor docs](https://cursor.com/docs/agent), [forum](https://forum.cursor.com/t/critical-regression-task-queues-no-longer-work-new-messages-cancel-previous-tasks/171529) |
| VS Code Copilot Chat | the Send default (setting: steer or queue; docs disagree on the default) | Send dropdown: **Add to Queue**, **Steer with Message**, **Stop and Send** | not stated | not stated | not stated | [VS Code chat docs](https://code.visualstudio.com/docs/copilot/chat/copilot-chat), [settings](https://code.visualstudio.com/docs/agents/reference/ai-settings) |
| Zed agent panel | queues | not stated | not stated | not stated | not stated | S4 `research.md` ([agent panel](https://zed.dev/docs/ai/agent-panel)) |

## What this tells us

- Two camps: **queue first** (Claude Code, Cursor default, Zed) and **steer first** (Codex CLI). Apps that offer both always give the other one a second key or a menu.
- Several apps changed their default and users complained both ways (Codex queue→steer, Cursor steer→queue reports). The safer default is the one that never changes the running answer by surprise: queue.
- Edit / remove of a waiting message is the most requested missing feature (Claude Code issues). Cursor's "Send Now" on a queued item is the clean way to turn a queued message into a steer.
- Tab to queue works in a terminal, but in our window Tab moves keyboard focus; taking it over would trap keyboard users in the text box.
