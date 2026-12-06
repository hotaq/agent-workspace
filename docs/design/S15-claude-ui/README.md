# S15 PR 4b-2: Claude text chats, design

Engineering Lead asked for this on 2026-12-06. The full rules for Dev are in `spec.md`. The mock is `mock/claude.html?s=<state>` and the screenshots are in `shots/`, at 1200 and 420 px. All names and text in them are samples.

What the design covers:
1. The Claude group in the model picker: signed in, not signed in, downloading, and download failed.
2. The sign-in card, with the login steps cut to one click.
3. Four ways a chat can end, each with fixed words and never the raw error: context lost, Stop not confirmed, 3 chats already open, closed after 15 minutes idle.
4. A label in the chat list saying which chats are Claude.

Some parts needed no new design:
- Claude chats use the existing box, header, error card and menu.
- Claude chats show no context ring and no folder row.
- `mock/claude.css` adds only 3 small rules, and they use existing tokens.

## Choices for the owner (the recommended one is listed first)

### 1. How to sign in

| | A. A "Sign in with browser" button (recommended) | B. A command to paste into Terminal |
|---|---|---|
| Shot | `shots/signin-a-1200.png`, `shots/signin-wait-1200.png` | `shots/signin-b-1200.png` |
| For the owner | One click. The browser opens, and the app updates by itself when sign-in is done. | They copy a long command into Terminal, then come back and click Try again. |
| Why | Decisions row 91 and the S15 story say the app has its own config folder for each account and runs the CLI's own login. That folder isn't the `claude` in the owner's Terminal, so a plain `claude login` there wouldn't sign the app in. | The command has to carry the app's private folder and the path to its program. It's long and easy to get wrong (see the shot). |
| Needs from Rust | Run the pinned CLI's `auth login` for the account, report done, failed or cancelled, and allow Cancel. | Nothing beyond today's "signed in or not" check. |

The brief from the Lead says "the machine's CLI login". The story and decisions row 91 say "the app's own config folder". These don't agree. The owner allowed the machine login for the probe only. **If the app has to use the machine's login, the steps are different, so please confirm this first.**

### 2. Showing Claude chats in the chat list

| | B. The word "Claude" at the end of Claude rows only (recommended) | A. No label |
|---|---|---|
| Shot | `shots/list-b-1200.png` | `shots/list-a-1200.png` |
| Why | A Claude chat that has ended can't be continued, so it helps to see which chats are Claude before opening one. Codex rows stay clean because Codex is the default. It uses the existing end slot, where Working, Done and Failed already show. | Less on screen. The header status still says "Claude · Ready" once a chat is open. |

### 3. Choosing a model from the other engine in a chat that already has messages

A chat can't move from Codex to Claude, or the other way, partway through.
- **A (recommended):** the other engine's models still show, each marked "New chat" on the right (`shots/menu-chat-1200.png`). Picking one opens a new chat on that model and brings along what's typed in the box.
- **B:** the other engine's models are greyed out. It's simpler, but the owner can't tell why, and has to open a new chat first.

## Later work (not v1)

- The "3 already open" message has no button yet. A button to end the oldest Claude chat would end that chat's context, so it would need a confirm step and a way for Rust to close a session.
- Reopening a chat that has ended doesn't resume it. When resume is proven, the "New chat" button can become "Continue".
- The context ring stays hidden until there is real usage data.
