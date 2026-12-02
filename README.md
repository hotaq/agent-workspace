# agent-workspace

An agent bot workspace of our own: a small app where AI agents take requests, use tools, remember things, and run on a schedule. The idea comes from OpenBot, but this is smaller and built from scratch. Good ideas from other projects get added one at a time.

> Status: planning. There is no runnable code yet. Stack agreed: a Tauri 2 desktop app in Rust that uses Codex first. Work goes one small step at a time (see `docs/plan.md`).

## Goals
- An agent loop with basic tools that finishes the work it is given
- Memory that lasts between conversations
- Work that runs on a schedule
- Talking to the agent through a chat app
- Several agents passing work to each other (last)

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
