# Plan

We build in small steps. Each step is one pull request, ends with something that runs, and the owner looks at it (with a screenshot) before the next step starts. Nothing past the current step is built early. Each step becomes a story file in `stories/`; current status is in `progress.md`; how stories move is in `workflow.md`.

Stack (owner decision, see `decisions.md`): desktop app on **Tauri 2**, logic in **Rust**, screens in React + TypeScript. The model is **Codex** first: the Rust side starts `codex app-server` and talks to it over JSON-RPC on stdin/stdout. Other models come later behind the same Rust interface.

## Step 1: an empty app that builds
A Tauri 2 app that opens one window with the app name. CI on GitHub Actions runs `cargo check`, `cargo test`, the TypeScript type check and the web tests on every pull request.

Done when: CI passes; the app opens on this Mac; the PR lists app size, build time on CI, and memory use of the open window.

## Step 2: Rust talks to Codex
A Rust module that starts `codex app-server`, sends one message, and returns the answer. Message types come from the schema that `codex app-server generate-json-schema` prints for the pinned Codex version, not from guesses. Tests use a fake app-server; only one manual run uses the real one.

Done when: tests pass in CI; one real run on this Mac answers "what time is it?"; Tester and Security sign off.

## Step 3: chat logic in Rust (no screen)
Multi-turn conversations with Codex, answers streamed as events, a stop that ends the turn, and Tauri commands and events that a screen can use later. Checked with tests and a small command-line example.

## Step 4: a chat screen
UX/UI designs it first; then type a message and see Codex's answer appear as it streams in, using the S3 commands.

## Step 5: polish the chat screen
Audit items from `design/S5-polish/audit.md` (story S5).

## Step 6: Markdown and code in answers
Safe rendering, reviewed by Security (story S6).

## Step 7: queue or steer while Codex answers
Not written yet.

## Harness: Codex, not our own (owner, 2026-12-02)
Codex app-server already is the agent harness: the loop, tools (shell, file edits, web search, MCP), approvals, context and thread resume. We do not write our own loop. What we build is the layer on top. Rust keeps Codex behind an `Engine` interface so Claude Agent SDK or a local model can plug in later; a small loop of our own only if a model without a harness is added.

## After Step 7 (order agreed, stories not written)
1. Save chats and open them again (Codex `thread/resume`)
2. Pick a work folder + approve / decline cards (Codex may edit files or run commands only when the owner allows) — Security
3. Memory and standing instructions per project
4. Later: scheduled tasks, several agents, a chat channel (Discord or LINE), other models

## Before Step 2
The owner signs in to Codex once on this Mac with `codex login`. Agents never see or handle the sign-in.
