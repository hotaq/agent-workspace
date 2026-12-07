# Retro: S15 Claude text chat and faster start (2026-12-07)

## What shipped
- **Claude chat (#126 look, #127 code):** Sign in → pick Claude → send → get an answer. It runs the pinned, unmodified Claude binary in a macOS sandbox with the app's own account folder.
- **Faster start:** #129 checks the Codex sign-in in the background, #130 verifies the Claude binary fully once per app run, #128 lets the owner type and send one message while Codex starts.
- **Limits of this version:** text only, no folders, Claude chats are gone when the app closes, no memory notes, at most 3 Claude chats.

## What went well
- Probing the login before asking the owner to try it found that the first Sign in would have hung.
- The strict init gate (no tools, MCP, plugins or agents) stayed. The built-in extras were turned off on the CLI side instead.
- The speed work started from measurements, so each PR fixed a known cause.

## What went wrong
- **The owner's first sign-in failed.** Saving needed the `security` command, which the sandbox denied. The probe stopped before the save step. → Probe a login to the end: saved, read again, refreshed.
- **A button outside the spec ("Close session") shipped to the owner's trial** and was pressed by accident. → Reviewers compare the buttons on screen with the spec.
- **A message sent while Codex was starting was lost when switching chats** (#128, found before merge). → Test switching chats at every new waiting state.
- **The Codex quota ran out overnight** and stopped Tester, Dev and Optimize.

## Numbers
| | Before | After |
|---|---|---|
| Codex: text box usable | 3.9 s | 0.12 s |
| Claude: menu to model, first time in an app run | 1.73 s | 0.80 s |
| Claude: menu to model, after that | 1.69 s | 0.26 s |

Codex is ready to send at about 1.7 s. Its own slow `thread/start` case still takes about 5 s.

## Not checked yet
- Sending while Codex starts (#128) in the release app with the real Codex: the app was opened in the background only, so nothing could be seen or typed. It was tested in the automated tests.

## Follow-ups (not blocking)
- Saved Claude chats (#125).
- Before giving Thoth to others: a sign-out button, a notice of what the sign-in allows, and a decision on Anthropic's terms for claude.ai sign-in in third-party apps.
- Clear the verified-binary cache on every error path (#130); guard the waiting message during a resend (#128); a compiled sign-in helper instead of a shell script.
