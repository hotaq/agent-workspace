# agent-workspace

An agent bot workspace of our own: a small app where AI agents take requests, use tools, remember things, and run on a schedule. The idea comes from OpenBot, but this is smaller and built from scratch. Good ideas from other projects get added one at a time.

> Status: S1, an empty Tauri 2 window that builds, with CI. Stack: a Tauri 2 desktop app in Rust that uses Codex first. Work goes one small step at a time (see `docs/progress.md`).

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
