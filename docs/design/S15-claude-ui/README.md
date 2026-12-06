# S15 PR 4b-2: Claude text chats, design

Engineering Lead asked for this on 2026-12-06. Round 3 adds the Lead's call: a closed Claude chat goes on in the same chat, with its history sent again. Round 2 added the owner's three choices:
- signing in with a browser button
- an engine icon on every chat row
- switching engine inside one chat

The rules for Dev are in `spec.md`. The mock is `mock/claude.html?s=<state>`, and the shots are in `shots/` at 1200 and 420 px. All data in them is sample data.

## What it covers

1. **The Claude group in the model picker:** signed in, not signed in, downloading, download failed, and not available in a Codex folder chat.
   - Shots: `shots/menu-*.png`
2. **Signing in:** one click on "Sign in with browser", from a new chat or from inside a Codex chat. The account lives in the app's own `CLAUDE_CONFIG_DIR`. This part needs Security review.
   - Shots: `shots/signin-*.png`
3. **When Claude closes,** each case has fixed words and never the raw error: context lost, Stop not confirmed, and closed after 15 minutes idle.
   - The chat goes on in place: the next message starts Claude again with the history, and a quiet "Claude restarted · history resent" line marks it.
   - "3 chats already open" is still a message only.
   - Shots: `lost`, `restarted`, `stopfail`, `idle`, `full`
4. **An engine icon on every chat row:** code brackets for Codex, a speech bubble for Claude. Rows stay 32 px, and the screen reader says the engine.
   - Shot: `shots/list-*.png`
5. **Switching engine within a chat:**
   - picking the other model works like any other pick
   - a one-time note that sending the chat's text uses more usage (`switch-pick`)
   - a "Switched to Claude · model" line in the chat
   - an engine and model label on every reply once a chat has used both engines (`switched`)

Claude chats have no context ring and no folder row. The new CSS is a few small rules in `mock/claude.css`, using existing tokens only.

## Choices made here

- **Icon shapes are our own, not company logos.** Codex's mark and Claude's sunburst are trademarks, and on a 16 px row they would compete with our own brand. If the owner wants the real logos, that would need each company's brand rules checked first. The Lead accepted our own shapes on 2026-12-06.
- **The usage note shows once per install**, with no button, and goes away after the next send. Showing it on every switch would turn into noise.
- **Reply labels show only in chats that used both engines.** Chats that use one engine look the same as today.

## Later work (not v1)

- **"3 already open" has no button.** A button to end the oldest Claude chat would need a way for Rust to close a session. Now that a chat can start Claude again with its history, ending that chat wouldn't lose anything.
