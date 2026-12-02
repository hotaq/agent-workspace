# P1: Time to the first piece

Status: done · Owner: Optimize · Base: ce3d472

The S4 screen recorded 11.61 s on turn 2 by sampling frames at ~11 fps. The S3 Rust example recorded 7.71 s on turn 1 and 2.44 s on turn 2 in another session. Subtracting these samples cannot isolate the screen's cost.

## Numbers

Milliseconds from invoking Send in the release app on the same Mac. One fresh session and one turn per column. The same screen, Rust commands, text and instrumentation ran in both.

| Boundary | Repository fake | Real Codex |
|---|---:|---:|
| Web invokes chat_send | 0 | 0 |
| Rust enters chat_send / sends turn/start | 1 | 1 |
| app-server acknowledges turn/start | 1 | 19 |
| Rust receives first piece | 1 | 3,657 |
| WebKit receives piece | 4 | 3,658 |
| Answer text enters DOM | 6 | 3,661 |
| Second animation frame following text insertion | 33 | 3,668 |

The real turn spent 3,638 ms between the turn acknowledgement and first delta. Rust-to-DOM took 4 ms, or 11 ms through the second animation frame. This last marker is a frame proxy, not a measurement of pixels on the physical display. The fake returned immediately, exposing the application path without inference. The model-side interval includes the service and transport. The historical 11.61 s turn has no correlated trace, so its exact breakdown is unknown.

The screen enables Send only after chat_start resolves. MCP checks, the optional second app-server process, and thread/start all finish before that point. The measurements do not justify changing the app or its security checks.

## Method

- Build ce3d472 with the locked release profile and production frontend. Use a disposable worktree and temporary timestamp probes. Keep the window at the configured 800 × 600 size. Discard probes after the run.
- Use a new session, wait for ready, send “Reply with exactly this sentence: The small green pear is ripe.” Mark immediately before the normal chat_send invocation, at Rust command entry, around the turn/start request, and immediately before emitting the first chat piece.
- Mark entry to the first WebKit piece callback. Use a MutationObserver on the root to mark the first nonempty answer paragraph after the waiting paragraph. Request two successive animation frames for the rendering proxy.
- Record epoch milliseconds from JS Date.now() at the source and Rust SystemTime on the same machine. Record labels and times only. Repeat with the repository fake as the executable, then with the installed Codex. One real user turn total. Single observations do not estimate a percentile.

## Log

- 2026-12-02 — Isolated the first-piece stages. Submitted the measurements for review. No runtime change.
- 2026-12-02: reviews passed; merged by Engineering Lead (#16) → done
