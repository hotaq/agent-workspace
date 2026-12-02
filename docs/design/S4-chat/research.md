# S4 round 2 research: how shipped chat apps handle the parts we need

Why: the owner turned down round 1 (A, B, C) with "ไม่ชอบสักอันลองไปดูของเจ้าอื่นๆแล้วเอามาปรับ" ("didn't like any of them, go look at what others do and adapt it"). Round 2 is built from patterns that real apps ship, adapted to our scope.

How:
- Public pages only (official docs, help centers, release notes), opened on 2026-12-02. No sign-ins.
- Nothing from these apps is copied into the repo, including images. Follow the links to see them.
- Each cell says only what the linked page states. "not stated" means the page does not say.
- Anything marked **(memory)** comes from general knowledge of the app, not from a page opened for this file. Treat it as unverified.

## Findings

| App | Answer streaming | Stop | Waiting / working | Errors | Text box | Source |
|---|---|---|---|---|---|---|
| Claude desktop | not stated | stop button; **Esc** stops the response | not stated | one plain sentence plus what to do ("…unable to respond… Please try again soon.") | Enter sends | [desktop docs](https://code.claude.com/docs/en/desktop), [error messages](https://support.claude.com/en/articles/12466728-understand-claude-error-messages) |
| ChatGPT macOS | streams (release note on streaming performance) | **Cmd+.** stops streaming | not stated | not stated | "chat bar" at the bottom | [macOS release notes](https://help.openai.com/en/articles/9703738) |
| OpenAI Codex (CLI, app-server) | text arrives as `agentMessage` deltas | `turn/interrupt` ends the turn as "interrupted" | footer hint "? for shortcuts" | turn ends "failed" with a typed reason (`unauthorized`, `usageLimitExceeded`, …); `willRetry` keeps the turn alive | long prompts can open in `$EDITOR` | [README](https://github.com/openai/codex/blob/main/README.md), [CLI](https://learn.chatgpt.com/docs/codex/cli), [app-server](https://learn.chatgpt.com/docs/app-server) |
| Zed agent panel | streams, with indicators for the tool in use | stop button | "generating" state; messages sent meanwhile are queued | no retry; suggests exporting the thread for a bug report | Enter submits | [agent panel](https://zed.dev/docs/ai/agent-panel), [external agents](https://zed.dev/docs/ai/external-agents) |
| Raycast AI Chat | "streams the response back" | sending an empty input cancels a run | "Summarizing chat…" during summaries | rate limits: follow the retry info in the message; ⌘R regenerates | **Enter sends, Shift+Enter new line**; ↑ in an empty box edits the last message | [AI Chat manual](https://manual.raycast.com/ai/ai-chat.md), [shortcuts](https://manual.raycast.com/keyboard-shortcuts.md) |
| Warp agent | "streams into the transcript below your prompt" | Ctrl+C stops (CLI); a second Esc within about 2 s exits ("Press again to exit") | "Warping" indicator; collapsible "Thinking…" that becomes "Thought for …" | not stated | not stated | [agent conversations](https://docs.warp.dev/agents/cli/agent-conversations.md), [interacting with agents](https://docs.warp.dev/agents/local-agents/interacting-with-agents/) |
| GitHub Copilot Chat (VS Code) | not stated | while running, Send turns into "Stop and Send" or "Steer with Message" | optional progress animation; elapsed time on hovering a timestamp | not stated | Enter or the Send button; **sticky prompts** keep your question pinned while you scroll its answer | [Copilot Chat docs](https://code.visualstudio.com/docs/copilot/chat/copilot-chat) |

Layout (memory, unverified): ChatGPT and Claude show your message as a soft block on the right and the answer as plain full-width text in a centered column, and the Stop square takes Send's place inside the text box. Warp and Zed are left-aligned transcripts, with the prompt set apart as its own block.

Not covered: Cursor's public docs redirected to another product's page, and Perplexity had only third-party write-ups. Neither is used.

## What we take

| Pattern | Seen in | Why it fits S4 |
|---|---|---|
| Stop takes Send's place, same spot | ChatGPT, Claude (memory); Copilot changes Send while running | S3 allows one turn at a time, so the button can never be both |
| Esc stops | Claude desktop | one key, already the macOS "cancel" key |
| Enter sends, Shift+Enter new line | Raycast | what the S4 story asks for |
| Text streams into the place where the answer will stay | Warp, Codex deltas | `chat://piece` events, no jumping layout |
| A working line with elapsed time | Warp's "Thought for …", Copilot elapsed time | the first answer takes about 7.7 s (S3); seconds show that Codex is still alive |
| Errors as one plain sentence plus one next step | Claude error messages, Raycast retry info | S3 gives typed errors; we never show Codex's own text |
| Your question pinned while you read its answer | Copilot sticky prompts | long answers scroll away from their question |
| Key names shown on the buttons | Raycast shortcut hints, Codex "? for shortcuts" | nobody has to guess that Esc stops |

## What we leave out (and why)

| Pattern | Seen in | Why not |
|---|---|---|
| Model pickers and reasoning controls in the window | Raycast, ChatGPT | one model (Codex); settings are out of S4 scope |
| Queue of messages while working, "Send Now", "Steer" | Zed, Copilot | S3 returns `busy` and has no queue; one Stop button is clearer |
| Several verbosity modes | Claude, Warp, Copilot | nothing to collapse yet (no tool calls in S4) |
| Tips under the working indicator | Warp | noise while waiting |
| Sparkle or orb "thinking" animations | common in AI apps | the generic AI look the owner rejected |
| Double-press Esc | Warp (for exit) | stopping is harmless (the text stays), so one press is enough |
