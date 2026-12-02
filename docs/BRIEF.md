# Brief

Status: planning (opened 2026-12-02). Answered on 2026-12-02: interface = desktop app (Tauri 2), language = Rust, model = Codex first, pace = one small step at a time. The other questions below are still open. Plan: `plan.md`.

## Goal (owner's words, translated)
"Build a bot like OpenBot myself, and keep adding good things from other people's projects over time."

So this is **not** a clone of OpenBot. It is our own agent bot that starts small and grows one borrowed idea at a time.

## Agreed rules
- Read other projects for ideas only. Write every line ourselves. OpenBot is PolyForm Noncommercial: none of its code comes here.
- Each borrowed idea is logged in `docs/ideas.md`.
- Branch + pull request for every change. The Engineering Lead merges after review.
- Repo is private for now; the owner can make it public later and pick a license then.

## Proposed MVP order (not decided yet)
1. Agent loop on the Claude Agent SDK with basic tools
2. Memory in SQLite
3. Scheduler / routines
4. One chat channel (Discord or LINE)
5. Handing work between several agents

## Open questions for the owner
1. Just for you, or for other people too (affects license and SDK choice)?
2. Interface: desktop app, web, CLI, or chat only?
3. Models: Claude only, or several (Codex, local models)?
4. Which good parts from other projects do you want first, and what do you not want?
5. First chat channel: Discord or LINE?
6. Language and stack: TypeScript/Node, Python, or Rust?
7. Any deadline, or is this for a course?
8. Must all data and memory stay on this computer?
