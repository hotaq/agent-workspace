# agent-workspace

An agent bot workspace of our own: a small app where AI agents take requests, use tools, remember things, and run on a schedule. The idea comes from OpenBot, but this is smaller and built from scratch. Good ideas from other projects get added one at a time.

> Status: S3, the Rust side holds a chat with Codex (turns, streamed answers, stop) behind Tauri commands; no chat screen yet (S4). Stack: a Tauri 2 desktop app in Rust that uses Codex first. Work goes one small step at a time (see `docs/progress.md`).

## Goals
- An agent loop with basic tools that finishes the work it is given
- Memory that lasts between conversations
- Work that runs on a schedule
- Talking to the agent through a chat app
- Several agents passing work to each other (last)

## Run it (development)
Needs Node 24 and Rust (stable) on macOS. On Linux, also `libwebkit2gtk-4.1-dev` and `libxdo-dev`.

```sh
npm ci                     # installs the Tauri CLI and TypeScript (dev tools only)
npm run tauri dev          # builds the Rust app and opens the "Thoth" window
npm run typecheck          # TypeScript type check
npm test                   # web tests (node --test)
cd src-tauri && cargo test # Rust tests
npm run tauri build        # macOS release app: src-tauri/target/release/bundle/macos/Thoth.app (with the Pylon icon)
# start it from Terminal so it finds codex on your PATH: src-tauri/target/release/bundle/macos/Thoth.app/Contents/MacOS/agent-workspace
# for now this Terminal launch is the supported way; opening it from Finder or the Dock (launchd's PATH has no codex or node) comes in a follow-up PR
npm run tauri build -- --no-bundle   # the bare binary only: src-tauri/target/release/agent-workspace (no Dock icon)
```

Layout: `web/` is the page the window shows, `src-tauri/` is the Rust app, `tests/` holds the web tests.

## Codex
`src-tauri/src/codex/` (`mod.rs`) starts `codex app-server`, sends one message and returns the answer (`codex::ask`). It is written for **Codex 0.169.0** (`CODEX_VERSION`). Another version stops with a clear error: "Codex X is installed, but Thoth was written for Codex 0.169.0".

- Sign in once with `codex login`. The app never reads or writes Codex's sign-in files.
- Codex runs read-only in a private empty folder (mode 0700, deleted afterwards) and can't run commands or change files.
- Its hooks and its shell, exec, code-mode, shell-snapshot, browser, computer-use, image, plugin, app and web-search tools are off. MCP servers from your `~/.codex/config.toml` are turned off for our runs.
- The effective config is read back and checked before anything is sent to the model. Any approval request is declined.
- Errors: not installed, not signed in, wrong version, message too long (64 KB), process stopped, timeout, failed turn (with Codex's error code), refused request (with a JSON-RPC code), unsafe settings. They never include text from Codex.
- Try it: `cd src-tauri && cargo run --example ask -- "what time is it?"`
- Chat: `codex::Conversation` keeps one app-server and one thread for many turns. `send(text, timeout, on_piece)` streams the answer piece by piece and returns the full text. `stop()` ends the running turn; the chat goes on (if Codex does not end the turn within 1 s, the process is closed). `close()` stops the process. One turn at a time (a second `send` gets `Busy`). After a timeout the turn is interrupted; if Codex does not confirm it ended within 1 s (or the turn had no id yet), the process is closed and later sends get `Closed`. Try it: `cargo run --example chat` (two turns, then a stopped one).
- Tauri commands for the screen (S4), in `src-tauri/src/chat/commands.rs`:
  - `chat_start`, `chat_send { text }` (resolves with the full answer), `chat_stop`, `chat_close`.
  - Events: `chat://piece` `{ item, text }`, `chat://done` `{ text }`, `chat://error` `{ kind, message }`.
  - Errors are `{ kind, message }`, where `kind` is one of: `not_started`, `busy`, `stopped`, `closed`, `timeout`, `not_installed`, `not_signed_in`, `wrong_version`, `text_too_long`, `process_died`, `turn_failed`, `rpc`, `unsafe`, `protocol`.
  - Codex is closed when the app exits. `chat_close`, app exit or a second `chat_start` also stop a chat that is still starting (that `chat_start` fails with `closed`).
- The tests use a fake app-server (`src-tauri/tests/fake-codex.py`, needs `python3`) and never call Codex.
- Message shapes come from `codex app-server generate-json-schema --out <dir>` for 0.169.0. The files we use are in `src-tauri/codex-schema/0.169.0/`, and the tests check our requests against them. For a new Codex version: generate the schema again, copy the same files to a new folder, update `CODEX_VERSION`, and run the tests.

## Rules for this project
- **Write all code ourselves.** We may read other projects to learn the ideas, but we do not copy their code. OpenBot uses the PolyForm Noncommercial license, so its code must not come into this repo.
- Each idea taken from somewhere else gets a note in `docs/ideas.md`: where it came from, what we take, and what we change.
- Work happens on a branch with a pull request; nothing is pushed straight to `main`.

## Docs
- [docs/progress.md](docs/progress.md): **what is being worked on now** (start here)
- [docs/workflow.md](docs/workflow.md): how a story goes from idea to merged
- [docs/plan.md](docs/plan.md): the steps in order
- [docs/decisions.md](docs/decisions.md): what was decided and why
- [docs/BRIEF.md](docs/BRIEF.md): goals, scope, and open questions
- [docs/architecture-notes.md](docs/architecture-notes.md): what we learned from reading OpenBot, in our own words
- [docs/ideas.md](docs/ideas.md): ideas from other projects

## License
Not chosen yet (see `LICENSE`).
