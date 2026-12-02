# S1: An empty Tauri 2 app that builds, with CI

Status: done · Owner: Dev 2 · PR: #4 · Plan step: 1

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
- [x] Tests first: web test (window and page title) with `node --test`, Rust test on the generated app config
- [x] Tauri 2 app: `src-tauri/` (Rust), `web/index.html` (the page), no capabilities (the page gets no Tauri APIs), CSP `default-src 'self'`
- [x] CI: `.github/workflows/ci.yml` (web: typecheck + test; rust: check + test)
- [x] README: how to run in development
- [x] Numbers and screenshot in the PR

## Numbers
| Measure | Value | Source |
|---|---|---|
| Release app size | 3.19 MB (3,187,616 B, arm64 binary, no bundle) | this Mac, `tauri build --no-bundle` |
| CI build time | rust job 4 min 2 s (`cargo check` 101 s + `cargo test` build 101 s, cold cache); web job 12 s | CI run 46849329069 |
| CI test time | Rust 1 test 0.00 s; web 2 tests 0.43 s (`node --test`) | CI run 46849329069 |
| Memory of the open window | 63 MB footprint (app 26 + WebKit 18 + 14 + 4.6) | this Mac, `footprint`, once |

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Security | Pass — CI and Tauri permissions | 33fc3ec | [PR #4](https://github.com/hotaq/agent-workspace/pull/4) |
| Tester | Pass — S1 acceptance criteria and CI timings checked; release binary verified, memory from Dev’s single Mac measurement | 848cfec | [QA result](https://github.com/hotaq/agent-workspace/pull/4#issuecomment-7340996954) |

## Log
- 2026-12-02: created (draft); waiting for the owner to approve
- 2026-12-02: owner approved → ready
- 2026-12-02: Dev 2 started → in-progress (branch `feat/s1-empty-app`)
- 2026-12-02: PR #4 opened, CI passed → review (Tester, Security)
- 2026-12-02: merged by Engineering Lead → done (merge 70634de)
