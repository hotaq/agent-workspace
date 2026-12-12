# S18 L4: switch a chat to another engine, and "Show what it got"

Owner picked direction A on 2026-12-12: switch at once from the model menu. No confirm step, no undo bar.
Mockup only (WebKit on the built app with the fake Tauri bridge, sample data). No app code changed. The 2c build follows this look, and the owner checks real-app shots before merge.

## Behaviour

| State | What the user sees |
|---|---|
| Menu, text chat | Claude tab is live. Picking a Claude model switches at once. Note: "This chat moves to Claude from your next message. Claude gets a summary of the talk above and the same notes." |
| Folder chat | Claude tab stays disabled. Note: "This chat works in a folder, so it stays on Codex. Folder chats can’t switch." |
| Note not allowed for Claude (B11) | Claude tab disabled, shown before the tap. Note: "Claude can’t join this chat: it used the note “{note}”, which only Codex may see. Allow it for Claude in Notes, or start a new chat." |
| Reply still streaming | Pick is allowed; the switch waits. Note: "Codex is still answering. Claude takes over when the reply ends." |
| After the switch | Header "Claude · Ready", placeholder "Ask Claude", picker shows Claude, the chat row shows both logos. A divider in the chat: "Now on Claude · it got a summary of the talk above" + "Show what it got". |
| Show what it got | Opens in place under the divider: "What Claude got · {size}", the handoff text (max 160 px tall, scrolls). (The mock's sentence "Claude can read older messages of this chat when it needs them." is not in PR 3: no tool lets Claude read older messages, so it would not be true.) The link reads "Hide what it got". |

## Sizes and access

- "Show what it got" is a text button 32 px tall (`--control`), with `aria-expanded`.
- Divider has `role="separator"`; the opened box is `role="region"` named "What Claude got".
- Spacing uses `--s3`/`--s4` (12/16 px). Under 560 px the side lines drop and one rule sits above the words.
- Bundle: no change (mock files only).

## Files

- `mock/l4.css`: mock-only styles, app tokens only.
- `mock/draw.e2e.ts.txt`: the draw script. Copy to `e2e/` as `*.e2e.ts` to run, then delete.
- Shots: `~/OpenBot/Shared/team/agent-workspace/S18/l4-mock/A/` (outside the repo).
