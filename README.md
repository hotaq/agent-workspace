# agent-workspace

An agent bot workspace of our own: a small app where AI agents take requests, use tools, remember things, and run on a schedule. The idea comes from OpenBot, but this is smaller and built from scratch. Good ideas from other projects get added one at a time.

> Status: S2, the Rust side can ask Codex one question (no chat screen yet). Stack: a Tauri 2 desktop app in Rust that uses Codex first. Work goes one small step at a time (see `docs/progress.md`).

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
npm run tauri dev          # builds the Rust app and opens the "agent-workspace" window
npm run typecheck          # TypeScript type check
npm test                   # web tests (node --test)
cd src-tauri && cargo test # Rust tests
npm run tauri build -- --no-bundle   # release build: src-tauri/target/release/agent-workspace
```

Layout: `web/` is the page the window shows, `src-tauri/` is the Rust app, `tests/` holds the web tests.

## Codex
`src-tauri/src/codex.rs` starts `codex app-server`, sends one message and returns the answer (`codex::ask`). It is written for **Codex 0.169.0** (`CODEX_VERSION`). Another version stops with a clear error: "Codex X is installed, but agent-workspace was written for Codex 0.169.0".

- Sign in once with `codex login`. The app never reads or writes Codex's sign-in files.
- Codex runs read-only in a private empty folder (mode 0700, deleted afterwards) and can't run commands or change files.
- Its hooks and its shell, exec, code-mode, shell-snapshot, browser, computer-use, image, plugin, app and web-search tools are off. MCP servers from your `~/.codex/config.toml` are turned off for our runs.
- The effective config is read back and checked before anything is sent to the model. Any approval request is declined.
- Errors: not installed, not signed in, wrong version, message too long (64 KB), process stopped, timeout, failed turn (with Codex's error code), refused request (with a JSON-RPC code), unsafe settings. They never include text from Codex.
- Try it: `cd src-tauri && cargo run --example ask -- "what time is it?"`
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
