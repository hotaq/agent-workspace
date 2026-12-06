# P4 · Codex text-chat startup

Status: review. Owner: Optimize. Reviewers: Tester and Security.

The MCP discovery process only initializes and reads its configuration. The final text process must pass the version and config checks before starting a thread. The thread must pass the effective-policy check before the composer opens. The pane checks sign-in in the background. A send during that check waits for confirmation before any message goes to Codex. Try again after sign-out starts a fresh Codex text process to read the external CLI login. The pane keeps its chat key and draft. Folder sessions retain their existing sign-in check during startup, and standalone callers still get login errors directly from start.

## Numbers

Five launches per revision on the same Mac with Codex 0.169.0 and the owner's MCP configuration. Each launch used a new hub and a new text thread. Start the clock immediately before `Hub::open`. Record composer readiness after `Hub::new_chat` returns. On the new revision, immediately call `Session::check_account(&chat, deadline)` and record when the first send could clear its sign-in check. Close the hub each time. Both revisions use a private empty folder created by `app_folder`. The measurement covers Rust startup, excludes webview paint and sends zero model prompts.

| Elapsed from open | Main, median | This branch, median |
|---|---:|---:|
| Checked text thread ready for the composer | 3,881 ms | 118 ms |
| Thread and sign-in both ready | 3,881 ms | 1,724 ms |

Ready samples in ms, in launch order: main 4,166 / 3,881 / 3,279 / 3,438 / 3,930. Branch 1,582 / 130 / 118 / 108 / 107. Authenticated on branch 2,366 / 1,724 / 1,929 / 1,623 / 1,664. An earlier five-launch baseline had a median of 3,207 ms.

The one-second target is a median. A separate five-launch series took 5,132–5,165 ms despite the hub opening in 113–134 ms. The wait was inside Codex's `thread/start`. A later series finished quickly after Codex refreshed its model cache. The probe did not establish which upstream operation caused the wait.

## Verification

- A discovery fake exits if asked for an account. With an enabled MCP server, startup completes after two processes and only the final one reads the account.
- The Rust hub tests cover an early Send sharing a successful account check, a signed-out Send with zero turn requests, and Stop before the account reply.
- The pane tests cover delayed sign-out with a draft, retry, and an immediate Send restoring the original text and the existing login card.
- Real Codex with an isolated empty `CODEX_HOME` returned `not_signed_in` in 213 ms. The owner's login was never changed.

- Round 2 reproduces the Stop race in both reply orders. The pane retains the login card and original text when Stop returns `not_sent`.
- On Codex 0.169.0 a second CLI ran `login --with-api-key` with a placeholder in a temporary file-backed `CODEX_HOME`. The app's real `chat_new` and `chat_check_account` first reported sign-out. After the external login, `chat_open` with the retry flag kept the pane ID and the account check succeeded. Both CLI processes used the isolated home and loopback API endpoints. No model turn or owner credential was used. The Rust fixture also covers recovery of another pane's saved history and a late retry on an already-confirmed hub.

2026-12-06 · Measured on main, implemented the text-chat change, submitted for review.
