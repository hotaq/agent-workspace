# S1: An empty Tauri 2 app that builds, with CI

Status: in-progress · Owner: Dev 2 · PR: — · Plan step: 1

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
- [ ] Tests first: web test (window and page title) with `node --test`, Rust test on the generated app config
- [ ] Tauri 2 app: `src-tauri/` (Rust), `web/index.html` (the page), no capabilities (the page gets no Tauri APIs), CSP `default-src 'self'`
- [ ] CI: `.github/workflows/ci.yml` (web: typecheck + test; rust: check + test)
- [ ] README: how to run in development
- [ ] Numbers and screenshot in the PR

## Numbers
| Measure | Value | Source |
|---|---|---|

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-02: created (draft); waiting for the owner to approve
- 2026-12-02: owner approved → ready
- 2026-12-02: Dev 2 started → in-progress (branch `feat/s1-empty-app`)
