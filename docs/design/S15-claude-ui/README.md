# S15 PR 4b-2: Claude text chats, design

Engineering Lead asked for this on 2026-12-06. Round 2 adds the owner's three choices:
- signing in with a browser button
- an engine icon on every chat row
- switching engine inside one chat

The rules for Dev are in `spec.md`. The mock is `mock/claude.html?s=<state>`, and the shots are in `shots/` at 1200 and 420 px. All data in them is sample data.

## What it covers

1. **The Claude group in the model picker:** signed in, not signed in, downloading, download failed, and not available in a Codex folder chat.
   - Shots: `shots/menu-*.png`
2. **Signing in:** one click on "Sign in with browser", from a new chat or from inside a Codex chat. The account lives in the app's own `CLAUDE_CONFIG_DIR`. This part needs Security review.
   - Shots: `shots/signin-*.png`
3. **Four chat endings,** each with fixed words and never the raw error: context lost, Stop not confirmed, 3 chats already open, and closed after 15 minutes idle.
   - Shots: `lost`, `stopfail`, `full`, `idle`
4. **An engine icon on every chat row:** code brackets for Codex, a speech bubble for Claude. Rows stay 32 px, and the screen reader says the engine.
   - Shot: `shots/list-*.png`
5. **Switching engine within a chat:**
   - picking the other model works like any other pick
   - a one-time note that sending the chat's text uses more usage (`switch-pick`)
   - a "Switched to Claude · model" line in the chat
   - an engine and model label on every reply once a chat has used both engines (`switched`)

Claude chats have no context ring and no folder row. The new CSS is a few small rules in `mock/claude.css`, using existing tokens only.

## Choices made here (tell me if the owner wants otherwise)

- **Icon shapes are our own, not company logos.** Codex's mark and Claude's sunburst are trademarks, and on a 16 px row they would compete with our own brand. If the owner wants the real logos, that would need each company's brand rules checked first. **Recommendation: keep our own shapes.**
- **The usage note shows once per install**, with no button, and goes away after the next send. Showing it on every switch would turn into noise.
- **Reply labels show only in chats that used both engines.** Chats that use one engine look the same as today.

## For the Lead to decide (not done in this round)

- **A Claude chat that ended:** now that switching works, could it go on instead of starting a new chat? The next message would send the chat's text again, the same way a switch does. Your brief says it should start a new chat, so the spec follows the brief, but this would be smoother if the owner agrees.
- **"3 already open" has no button.** A button to end the oldest Claude chat would wipe that chat's context. It would need a confirmation and a way for Rust to close a session.
