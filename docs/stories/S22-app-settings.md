# S22: the app settings file

Status: in progress · Owner: Engineering Lead · PR: — · Plan step: Claude parity, item 2 later adds its keys here

## Goal
Thoth keeps the choices the owner makes about the app in one plain file, like Claude Code's `settings.json`. Today there is one key: whether the chat list beside the chat is open. More keys come later (the default engine/model and the Thinking level arrive with parity item 2).

Asked for by the owner on 2026-12-17; the Lead set the scope.

## The file
- `<app data>/settings.json`, for example `{ "version": 1, "sidebarOpen": false }`.
- No secrets, no chats, no folder paths. Anything with a secret stays in its own store.
- Hand-editable. It is read **once, when the app starts**, so a hand edit takes effect after a restart; there is no file watcher. The next write keeps keys it did not touch (unknown keys included).
- Private and safe like the other stores: mode `0600` (folder `0700`), written to a temp file and renamed (atomic), the old file kept as `settings.json.bak`. A link, a file bigger than 64 KiB, a file of another user, or a file that is not a JSON object is not read (defaults are used); a link in the way is replaced, never followed.
- A wrong type for a key means that key's default (`sidebarOpen`: open). A broken file means all defaults, and the app opens normally.
- Two commands: `settings_get` (the known keys, always an answer) and `settings_set` (`{ patch: { sidebarOpen } }`, only known keys with the right type; anything else is refused).

## `sidebarOpen`
- Only for wide windows. The narrow drawer always starts closed and never writes the setting.
- Written when the owner closes or opens the list on purpose (◫, the list button, ⌘\). ⌘F, a new chat and the drawer do not write it.
- Resizing across 560 px while the app is open never changes the saved wide choice: the drawer's open/close is not remembered, and the wide list comes back as the owner left it.
- Leaving Notes or Memory brings the list back (so focus can return to its button); that is for this run only and does not write the setting.
- Read **before the first paint** (`main.tsx` waits for `settings_get`, at most 400 ms, defaults on any error), so the list never flashes open and then closes, and a late answer can never undo a choice.
- A failed save shows no error (it is a sidebar). The choice stays in memory for this run.

## Acceptance criteria
- [x] A saved `false` starts a wide window with no list drawn (web test)
- [x] ◫, the list button and ⌘\ write the right value; the narrow drawer writes nothing; a failed save changes nothing on screen (web tests)
- [x] Wrong type, a failed or slow read give the default (web tests); Rust: defaults, 0600, `.bak`, links not followed, unknown keys kept (cargo tests)
- [ ] Real app, own identifier: close the list, quit, reopen: closed; open it, quit, reopen: open; `settings.json` is `0600` with the right content; a hand-broken file opens fine with the list open

## Follow-ups (not in #239)
- L2: leaving Notes or Memory brings the list back even when the saved choice is closed (it returns so focus can reach the Notes/Memory button). It never writes the file; the next start uses the saved value. Changing it means changing how focus returns. Lead accepted this for #239.
- The settings folder is not created 0700 by `settings.rs` itself (the chat store creates the app-data folder first at start).
- A hand-edited `.bak`/`settings.json` gap: during the two renames of a write there is a moment with no `settings.json` (a failed second rename leaves defaults at the next start).

## Out of scope
- A settings screen, a file watcher, `state.json` for things the app remembers by itself (one file until a second real need shows up), the default engine/model and Thinking level (parity item 2)

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-17: created; Lead's scope: sidebarOpen only, no state.json, reviews CI + Tester + Security (no UX/UI: the look does not change)
