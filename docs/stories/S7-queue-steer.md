# S7: Queue or steer while Codex answers

Status: draft · Owner: UX/UI (interaction design), Dev 2 (logic) · PR: — · Plan step: 7

## Goal
While Codex is still answering, the owner can type the next message and either **queue** it (sent by itself when the current answer ends) or **steer** the current answer (added to the turn that is running, through Codex `turn/steer`). Today Enter does nothing while Codex works.

## Known facts
- Pinned Codex 0.169.0 has `turn/steer` in its app-server schema (`codex app-server generate-json-schema`), next to `turn/start` and `turn/interrupt`. No Codex upgrade needed.
- S4 state machine: in `working` the text box is on but Enter does nothing; `busy` from Rust puts the text back.

## Open design questions (UX/UI and Dev 2 answer separately; Engineering Lead merges them into one proposal for the owner)
1. Which key or button queues and which steers (for example Enter = queue, a second button or Cmd+Enter = steer)?
2. How is a queued message shown, and can it be edited or removed before it is sent?
3. One queued message or several?
4. What happens to the queue when the answer is stopped, times out or fails (send it, keep it in the box, or drop it)?
5. How does a steer message show in the thread (as its own bubble inside the same turn)?
6. What does `turn/steer` need and return in 0.169.0, and what if the turn ends just before the steer arrives?

## Acceptance criteria (filled after the owner approves the design)
- [ ] UX/UI spec + wireframe in `design/S7-queue-steer/`, owner sees it first
- [ ] Rust: steer command using `turn/steer` with shapes from `codex-schema/0.169.0`; a fake app-server test for steer accepted, steer after the turn ended, and steer while stopping
- [ ] Screen state machine updated in this story before UI code
- [ ] Web tests for queue, edit or remove, steer, and the stop / error cases from question 4
- [ ] Numbers from CI; screenshots at 800 and 420 px

## Reviews needed
Tester, UX/UI, Security (new request sent to the Codex process).

## Log
- 2026-12-03: created (draft) after the owner saw S6 and said "ต่อ". Design questions sent to UX/UI and Dev 2 separately.
