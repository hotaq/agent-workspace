# S1: An empty Tauri 2 app that builds, with CI

Status: ready · Owner: Dev 2 · PR: — · Plan step: 1

## Goal
The repo has a Tauri 2 desktop app (Rust + React/TypeScript) that opens one window on this Mac, and every pull request is built and tested on GitHub.

## Acceptance criteria
- [ ] The app opens one window titled "agent-workspace" on this Mac (screenshot in the PR)
- [ ] GitHub Actions runs on every PR: `cargo check`, `cargo test`, TypeScript type check, web tests; all pass
- [ ] At least one Rust test and one web test exist and run in CI
- [ ] README explains how to run the app in development
- [ ] No code copied from other projects; any new dependency is listed in the PR with its size and reason
- [ ] PR lists: release app size, CI build time, CI test time, memory of the open window on this Mac

## Out of scope
- Any Codex or model code (S2)
- Any chat screen (S3)
- App icon, signing, installer

## Tasks
- [ ] Filled in by Dev when work starts

## Numbers
| Measure | Value | Source |
|---|---|---|

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-02: created (draft); waiting for the owner to approve
- 2026-12-02: owner approved → ready
