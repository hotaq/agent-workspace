# S7: Queue or steer while Codex answers

Status: done · Owner: UX/UI (interaction design), Dev 2 (logic and working markup) · PR: #37 (design), #38 (logic notes), #40 (code) · Plan step: 7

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

## Real run (Mac, release build, real Codex 0.169.0, example prompts)
- 800 px: a long answer, then Enter steer "ขอสั้น ๆ เป็นข้อ ๆ พอ", then Tab queue. The steer block shows in the turn and the strip above the box (`docs/screenshots/s7/s7-steer-queue-800.jpg`). After `done`, the answer from before the steer is still there, with the steer block and the short list under it (`s7-steered-800.jpg`). The queued message was then sent by itself as the next turn. Typing while Codex answers shows soft Stop, ↳ and the hint (`s7-typing-800.jpg`).
- 420 px: steer + queue + typed text (`s7-working-420.jpg`), then Esc. The turn stopped and the queued text went back into the box, before the typed text, with the notice (`s7-stopped-420.jpg`).
- **Found in the first real run:** after `done`, the answer from before the steer was replaced by the short list. Cause: Codex does not complete the message a steer cuts off, so `parts` had only one message, and the screen mapped it onto the first part. Fixes:
  - Rust keeps the streamed text of a message that never completes; the fake app-server now behaves like that too.
  - The screen keeps the earlier shown text if Rust ever sends fewer parts.
  - Both are covered by tests and mutation checks. The rebuilt app was checked again (the screenshots above).

## Review round 2 (Security, Tester and UX/UI at 345c2a6)
- Security 1 / Tester 1: Stop, then `done` came first → the queue was sent. Now the Stop decides; both orders with a steer in flight are tested.
- Security 2: `chat_steer` now carries the turn the screen means; Rust refuses another turn before sending anything (Rust and Tauri tests).
- Tester 2: `busy` for a queued send in the same act as the turn before lost the queue (the text was read from a React updater). The text now comes from the send itself.
- Tester 3: the box order depended on which result came first. Steers refused after Stop are held, and everything goes back once all of the turn's steers have settled, in a fixed order.
- Tester 4: text before a steer whose pieces came late went under the block. Rust's `after` now places the block.
- Checked in the rebuilt app on real Codex: a steer in the second turn (so the turn number is not 1) was accepted and placed after the text before it; the bubble now lines up with its label (`docs/screenshots/s7/s7-turn2-steer-800.jpg`).
- UX/UI: the steer bubble lines up with its label (`.steer .you`), a narrow-window cap for `.steer`, and a gray disabled ↳ on the strip.

## Review round 3 (Security at f243e9e)
- After Stop, turn A could wait for a slow steer while the screen was ready again. If turn B then stopped or failed first, B's queue overwrote A's. Text waiting to go back is now kept per turn (A→B tests for both orders, and a mutation check that brings back the single slot fails).

## Review round 4 (Tester at 7b92578)
- Two orders still put a later turn's text in front of an earlier one's (A's steer settles while B runs; both wait and A settles first). Engineering Lead's ruling: always in turn order. Text that comes back is now placed by turn number. The draft stays last. Tests cover both orders, both settle orders, and the edited and sent cases.

## Review round 5 (Security and Tester at 29256cd)
- Tester: B's strip ↳ refused (`rpc`) after A's text came back, and B's text went in front of A's. One way back could still skip the turn number.
- Root cause fixed: every way text comes back into the box goes through one function, `putBack(box, text, turn, seq)` in `chat.ts`. It always takes a turn number. The ways in are: give back at stop or error, a steer that settled late, a refused strip ↳, `busy`, a queue that could not be sent, and clicking the queue.
- The queue keeps the turn each line came from. A queue typed in A that waits through A's `busy` end goes back under A, and so do lines from two turns in one queue.
- A `busy` turn's own message goes back first among that turn's text, and steers held after Stop come back too (before this, `busy` dropped them).
- Security's low note: put-back text you edit drops out of the list at once (`edited`), along with everything after it. Typing after it keeps the list.
- Seeded test covering every order of events: 2–3 turns, each with a queue, a steer and a strip ↳. The results are ok, `not_running`, `stopping` or `rpc`, delivered during the turn, after a later turn, or at the end. Each turn ends done, stopped, done after Stop, timeout or `busy`. 250 seeds run in CI (fixed start seed; a failure prints its seed and plan). 20,000 seeds were run once on the Mac. The one rule checked: put-back text is in turn order, nothing is lost, nothing is sent by itself, and the draft is last.

## Review round 6 (Tester at cd7b343)
- Two steers in one turn: the second was refused (`rpc`) before Stop, and the first settled `stopping` after the turn ended. The box read second, first. Text was numbered when it came back, not when it was sent.
- Every block now goes back by (turn, place in the turn). The place is the turn's own message first, then its steers by the order you sent them (the steer key), then its queue lines. The draft stays last.
- The seeded test now sends 0–3 steers per turn. Results that come during a turn arrive in random order, and the test checks order by (turn, place). It catches each of the four ways to break this (both steer paths ordered by arrival, queue lines mixed with steers, the message not first). 250 seeds run in CI; 20,000 were run once on the Mac.

## Numbers
| Measure | main (e9b23fe) | this branch | Source |
|---|---|---|---|
| JS bundle | 294.60 kB (92.10 kB gzip) | 301.90 kB (94.39 kB gzip), +7.3 kB (round 5, local build; CI numbers in PR) | `vite build` |
| CSS | 11.09 kB (3.06 kB gzip) | 12.59 kB (3.33 kB gzip) | `vite build` |
| App binary (release) | 3,552,176 B (the S6 build) | 3,568,784 B | `ls -l target/release/agent-workspace` |
| Release build | — | 42 s wall, peak RSS 1.06 GB (incremental) | `/usr/bin/time -l` |
| Rust tests | 44 | 64 | `cargo test` |
| Web tests | 110 | 168 (one is the seeded test: 250 orders per run) | `vitest run` |
| Mutation checks | — | Rust 15/15, web 23/24 killed (the one left is equivalent: see PR); round 6: 4/4 killed; round 5: 14/16 killed (2 equivalent: a `not_running` steer's turn is always the latest one there, and a queue send that fails can't happen after the checks before it) | see PR |

## Tasks
- [x] Rust: `Conversation::steer`, reply routing in the reader thread, `parts`, `TurnSteer*` schema files, fake app-server `turn/steer`
- [x] Tauri: `chat_steer`, `parts` in `Answer` and `chat://done`
- [x] Screen: queue strip, steer blocks, Enter/Tab keys, the `done` rule by parts, back-to-box rules
- [x] Mutation checks: Rust and web (numbers in the PR)
- [x] Real run on the Mac and screenshots at 800 and 420 px
- [ ] Reviews: Tester, Security, UX/UI (results go to Engineering Lead)

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|
| Tester | pass in round 6 (rounds 1–5 found ordering and lost-queue bugs, all fixed with tests) | 1e3fe63 | PR #40 comment 7369118724 |
| Security | pass in round 6 (rounds 1–2: stop vs done, turn-bound steer, overwritten give-back) | 1e3fe63 | PR #40 comments by Engineering Lead for Security |
| UX/UI | pass at f243e9e; later rounds changed no CSS, classes, aria or titles | f243e9e | PR #40 comments |

## Logic notes (Dev 2, answers to questions 3, 4 and 6; no code yet)
Sources: `codex app-server generate-json-schema` of the pinned Codex 0.169.0 (`v2/TurnSteerParams.json`, `v2/TurnSteerResponse.json`), and one real run against Codex 0.169.0 on the Mac (2026-12-03), with the app's own safe settings: `docs/probes/s7-steer-probe.py`, output in `docs/probes/s7-steer-probe.log` (6 turns, 17 s, no process left).

### Question 6: `turn/steer` in 0.169.0
| | What we found | From |
|---|---|---|
| Params | `threadId`, `expectedTurnId` (required: must be the turn that is running now), `input` (the same `UserInput[]` as `turn/start`), optional `clientUserMessageId` | schema |
| Response | `{ "turnId": "<the same turn id>" }`, about 0–60 ms after the request | schema + run A, E |
| Accepted steer | Codex adds it to the running turn: a `userMessage` item with the steer text arrives with the same `turnId` (≈ 60 ms later), then the answer goes on in a **new** `agentMessage` item, then `turn/completed` `completed` as usual | run A |
| Turn already over | JSON-RPC error `-32600` "no active turn to steer" | run B |
| Wrong turn id | `-32600` "expected active turn id `X` but found `Y`"; the running turn goes on untouched | run C |
| Steer right after `turn/interrupt` | the interrupt wins: `turn/completed` `interrupted`, then the steer fails with `-32600` "no active turn to steer" | run D |
| Two steers in a row | both accepted, both shown as `userMessage` items, answered together in one new agent message | run E |
| The turn after steers | a normal turn | run F |
| Same piece / turn number? | **Yes.** Every event after the steer keeps the same `turnId`, so Rust keeps the same turn number and `chat://piece` needs no change. The new `agentMessage` item has a new `itemId`, so the screen already starts a new paragraph for it | run A, E |

Not seen in the run, so handle it anyway: a steer that was accepted, but the turn ends before its `userMessage` item comes. Treat it like "turn already over": the steer counts as delivered only when its `userMessage` item comes.

**Rule for the app:** any `-32600` answer to `turn/steer` means "the steer did not reach this turn". Do not match the message text: it can change in another Codex version. Rust returns it as one error kind, `not_running`.

### Question 3: how many queued messages
- From the logic side, any small number is safe. The queue lives only in the screen. Rust stays "one turn at a time" (`busy` stays as it is). Each queued message already has the 65,536-byte limit, checked when it is queued.
- **Recommendation: one queued message.** If you type more while one is queued, the text goes into that same message. Each queued message becomes its own turn, and Codex answers it after the answer before it. With several, Codex may answer old questions after the answer has already changed them. Each extra item also needs its own edit, remove and error case.
- If UX/UI wants a list, cap it at 5. The logic below is first-in, first-out either way.
- The queue is not saved: closing the window drops it, like the chat itself (S4).

### Question 4: the queue when a turn ends
One rule: **send the queue by itself only after `done`; any other ending pauses it; never drop it silently.**

| Turn ends with | Queue | Steers that were sent but not shown yet |
|---|---|---|
| `done` | the first queued message is sent as the next `chat_send`, right after the turn resolves; one at a time | text goes to the front of the queue and is sent as the next turn (the owner wanted Codex to get it) |
| `stopped` (Stop / Esc) | paused: stays queued with a send action; Stop means "hold on" | text back in the box (Stop wins over a steer, as in run D) |
| `timeout`, `turn_failed` | paused: the error box keeps "ส่งข้อความเดิมอีกครั้ง"; sending the queue first would skip the failed message | text back in the box |
| `process_died`, `closed` | paused, never sent by itself: after `chat_start` Codex no longer remembers the chat (S4 line "เปิด Codex ใหม่แล้ว…"), so the owner decides | text back in the box |
| `busy` (should not happen: the queue only sends in `ready`) | the message stays first in the queue | — |
| `text_too_long` | cannot happen: checked when queued and when steered | — |

### State machine: only what changes from S4
New in the screen state: `queue` (0 or 1 message, see above), and per turn an ordered list of **parts**: answer text and steer bubbles, in arrival order.

| Phase / turn | Enter when | Text box, Enter and steer | Commands called |
|---|---|---|---|
| `working` (`waiting` or `stream`) | as S4 | on. **Enter = queue** (or the key UX/UI picks). **Steer** sends the box text into the running turn. Steer is off until Rust knows the turn id: that is a few ms after Send, and Rust waits for it (below) | queue: none. Steer: `chat_steer { text }` |
| steer `sending` | steer pressed | box cleared; a pending steer bubble shows in the turn | — |
| steer `accepted` | `chat_steer` resolves `{ turn }` with this turn's number (Rust resolves it only once Codex shows the steer in the turn) | the bubble becomes a normal steer bubble; the answer goes on in a new paragraph (new `item`) | — |
| steer `not_running` | `chat_steer` rejects `not_running` | the turn is ending: the text goes to the front of the queue (it is sent after `done`; it goes back in the box after any other ending, see question 4) | — |
| steer other errors | `stopping` (Stop was already pressed): text back in the box. `text_too_long`: text back in the box. `closed`, `process_died`, `timeout`: text back in the box; the turn's own error shows as in S4 | | — |
| turn `done` → `ready` | `chat_send` resolves | **S4 rule changes:** today the shown text is replaced by the resolved text when they differ (`App.tsx` line 98). After a steer, the resolved text is only Codex's last agent message, so this would erase the answer written before the steer. New rule: `Answer` carries `parts`, one per agent message, in order, and the screen replaces each answer part by its index; steer bubbles are kept. Then, if `queue` is not empty: `chat_send` the first message | `chat_send` (queued) |
| turn `stopped` / `error` → `ready` | as S4 | the queue is paused (question 4) and shows a send action | — |

New edges to test: a steer and the turn's end cross (`not_running` → queue → sent after `done`); Stop and steer cross (stop wins, text back in the box); two steers fast (both bubbles, one answer part); a steer before the turn id is known (Rust waits); `done` after a steer keeps the answer part from before the steer; a queued message is never sent after `stopped`, an error or a restart.

### Rust and Tauri changes
- `chat_steer { text } → Result<{ turn }, ErrorPayload>`. Errors:
  - `not_started`
  - `not_running`: no turn, the turn already ended, or any `-32600` from Codex
  - `stopping`: Stop was asked for this turn
  - `text_too_long`: the same 65,536-byte limit
  - `closed`, `process_died`
  - `timeout`: no answer to `turn/steer` within 5 s; Codex may still add the steer later, so the screen treats it like `not_running`

  A steer never ends the turn and never emits `chat://error`: the turn's own `chat_send` still decides how the turn ends.
- `Conversation::steer(text)`:
  - Under the turn lock, check: a turn is running, its id is known, and no stop was asked.
  - If `turn/start` has not answered yet, wait for the turn id, at most 2 s.
  - Then send `turn/steer` with `expectedTurnId` = that id (`codex-schema/0.169.0/v2/TurnSteerParams.json` is added with the code). Input: one `text` item, like `turn/start`.
  - `steer` returns once Codex shows the steer: the next `userMessage` item of this turn after the reply (steers are shown in the order they were sent, run E). If the turn ends first, it returns `not_running`. This also covers an accepted steer that Codex never uses.
- **Main code change: replies to requests sent in the middle of a turn.**
  - Today `send` holds the server for the whole turn, and its loop reads every line. `turn/interrupt` is sent without reading its reply.
  - A steer needs its reply. The reader thread will hand a reply whose `id` was registered to that waiting caller (a map from id to a channel) before it queues lines for the turn loop. Then a reply that comes after the turn loop has finished still reaches `steer`.
- The `answer` loop keeps every agent message of the turn, in order (`parts`), not only the last one. `Answer` and `DonePayload` get `parts: string[]`; `text` stays as all parts joined with a blank line, so nothing else breaks.
- No change: `chat://piece` (same turn number, new `item`), `chat_send`, `chat_stop`, `busy`.
- Security: one new request sent to Codex (`turn/steer`), text input only; no new Tauri permission. The new command is the app's own, like `chat_send`.

### Size and risk
**Size: M.**
- Rust is about 200–300 lines with tests: `steer`, reply routing in the reader thread, `parts`. The fake app-server learns `turn/steer` for 3 cases: accepted, after the end, during stop.
- Web is about 300 lines with tests: the queue, steer bubbles, the parts list, and the new `done` rule.
- No new dependency.

| Risk | Level | Why / what keeps it small |
|---|---|---|
| Reply routing in the reader thread (concurrency) | medium | a new path in S3 code that is tested now; covered by fake-server tests for a reply before or after the turn ends, and for a missing reply (timeout) |
| The `done` rule erasing the answer from before a steer | high if missed, small to fix | found while reading `App.tsx`; the fix is `parts` (above) plus a test |
| Steer and turn end crossing | low | behaviour seen in the real run (B, D); it is mapped to `not_running` → queue |
| Accepted steer that Codex never uses | low, not seen | `chat_steer` resolves only when Codex shows the steer; if the turn ends first, it returns `not_running` → queue |
| Another Codex version changing the error text | low | the app checks only the `-32600` code, never the text |

## As built (option B, the owner's choice; spec: `docs/design/S7-queue-steer/spec.md`)
Where the notes above differ from the owner's decisions, this section wins: on Stop, timeout, a failed turn or a closed Codex the queued text goes **back into the box** (not "paused"); the steer key is Enter and the queue key is Tab.

### Rust and Tauri
- `chat_steer { text, turn } → { turn, after }`. The screen names the `chat_send` turn it means; any other turn (for example a later one, if the steer's worker started late) is `not_running`, and nothing is sent to Codex. `after` is how many of the turn's agent messages had text before Codex showed the steer, so the screen puts the block there whatever order pieces arrived in. The command emits no event.
- Errors:
  - `not_started`
  - `not_running`: no turn, the turn ended before Codex showed the steer, or any `-32600` from Codex (its text is never read)
  - `stopping`: Stop was already asked for this turn
  - `text_too_long`
  - `timeout`: no reply within 10 s (`STEER_TIMEOUT`), or no turn id within 2 s
  - `closed`, `process_died`
  - `rpc` (another Codex error code, no Codex text) and `protocol` (a reply for another turn)
- **Matching a steer:** each steer sends `clientUserMessageId = "aw-steer-<request id>"`. Codex returns it as the `clientId` of the `userMessage` item it adds to the turn (checked on real Codex 0.169.0). `chat_steer` resolves only when that exact item shows, so it never takes another steer's item.
- **Replies:** a reply whose request id was registered by a steer goes straight from the reader thread to that steer. It gets there even after the turn loop has ended. When Codex exits, every waiting steer ends at once.
- `chat_send` and `chat://done` now carry `parts`: every agent message of the turn, in the order it began. Codex 0.169.0 never sends `item/completed` for the message a steer cut off (probe log run A: item started, no completed; found again in the real run below), so for that message Rust uses its streamed text. `text` stays the **last** message, as in S4, so older callers keep working. (The notes above said "joined"; the last message is what S4 already used.)
- New schema files from the pinned Codex: `codex-schema/0.169.0/v2/TurnSteerParams.json`, `TurnSteerResponse.json` and `ItemStartedNotification.json`. Tests check the params, the response and the `clientId` field against them.

### Screen state machine (S4 plus these rows)
New screen state (in refs, so the order of results never depends on when React renders):
- `queue`: one text or none, kept as blocks with the turn each came from
- in-flight steers: their turn and text
- how the last turn ended: `done` or not
- the per-turn content `segs`: answer parts, one per Codex agent message `item`, and steer blocks in the order they were sent

| When | Condition | What the screen does | Command |
|---|---|---|---|
| Enter | `working`, box has text, not composing Thai, ≤ 64 KB, Stop not pressed | box cleared; a steer block (`data-pending`) is added to the turn where the answer is now | `chat_steer` |
| `chat_steer` resolves | | the block stays (`data-pending` removed); the answer goes on below it in a new part | — |
| `chat_steer` rejects `not_running` | the turn still runs, or it ended `done` | the block is removed; its text goes to the **front** of the queue (new line) | — |
| `chat_steer` rejects `stopping` (or anything after Stop) while the turn runs | | the block is removed; the text is held until the turn ends | — |
| the turn ends stopped / error / done-after-Stop | | once none of its steers is in flight: steers (in the order sent), then the queue, then what the box held, blank lines between. Kept per turn: a later turn that ends first goes back at once and never overwrites an earlier turn's text. Each block is placed by (turn, place in the turn: its message, then its steers by the order sent, then its queue lines), whatever order results came in, so the box always reads oldest turn first, then the draft, whatever order results came in. If you edited or sent that text, it no longer counts and new text simply goes first | — |
| `chat_steer` rejects another kind (`rpc`, `timeout`, `process_died`, …) | the turn runs or ended `done` | as above, plus the hint "แทรกไม่ได้ ข้อความกลับมาอยู่ในกล่องแล้ว"; the queue is untouched | — |
| Tab | `working`, box has text, no Shift, not composing, the joined queue ≤ 64 KB | the text joins the queue on a new line; box cleared; status says "ต่อคิวแล้ว" to screen readers | — |
| Tab | otherwise | focus moves as usual (no trap) | — |
| click the queued text | | each queue block goes back under the turn it came from; focus in the box | — |
| strip ↳ | `working` | the queue becomes a steer | `chat_steer` |
| strip ✕ | | queue removed; focus in the box | — |
| turn `done` | | the answer becomes Rust's `parts` in Rust's order; each steer block goes before part `after` (a steer not resolved yet keeps its place, and moves when it resolves) | — |
| turn `done` | Stop was pressed | the answer shows, but the turn counts as stopped for the queue: the queue goes back in the box, nothing is sent | — |
| after `done` | queue not empty, no steer of that turn in flight | the queue is sent as the next turn. If a steer is still in flight, sending waits until it settles, so a missed steer is sent first | `chat_send` |
| turn `stopped`, `timeout`, `turn_failed`, `closed`/`process_died` | queue not empty | not sent; queue to the front of the box; hint "ข้อความที่รอส่งกลับมาอยู่ในกล่องแล้ว" | — |
| `busy` | the turn was the queued send | its text goes back into the queue; the strip keeps waiting | — |

Markup and CSS:
- The markup uses the spec's classes: `.queued`, `.q-edit`, `.q-act`, `.q-x`, `.steer`, `.s-label`, `.btn.steer-btn`, `.stop.soft` and `.key`.
- The labels, title, placeholder and hint text come from the spec.
- `app.css` has the spec's mock CSS (tokens only), enough to work. UX/UI styles the rest in the next PR.

## Acceptance criteria
- [x] UX/UI spec + wireframe in `design/S7-queue-steer/`, owner sees it first (PR #37)
- [x] Rust: steer command using `turn/steer` with shapes from `codex-schema/0.169.0`; fake app-server tests for every case in the notes (accepted, two in a row, after the end, a late reply, accepted but never shown, no reply, another error code, while stopping, waiting for the turn id, Codex dying, close, too long)
- [x] Screen state machine updated in this story before UI code (above)
- [x] Web tests for queue, edit or remove, steer, and the stop / error cases from question 4
- [x] Numbers from CI; screenshots at 800 and 420 px (below)

## Reviews needed
Tester, UX/UI, Security (new request sent to the Codex process).

## Log
- 2026-12-03: created (draft) after the owner saw S6 and said "ต่อ". Design questions sent to UX/UI and Dev 2 separately.
- 2026-12-03: Dev 2 logic notes (questions 3, 4, 6), a state machine draft and one real `turn/steer` run against Codex 0.169.0 (`docs/probes/`)
- 2026-12-03: owner chose option B, one queue, back to the box on stop; one-line queued strip with a bare ↳ steer icon (PR #37 at 6558b60). S7 → ready. Dev 2 builds logic + working markup; UX/UI styles in the next PR.
- 2026-12-03: code (Rust, Tauri, screen) with tests and mutation checks → review
- 2026-12-03: Tester and Security passed at 1e3fe63, UX/UI review at f243e9e still holds; PR #40 merged (S7 → done). Retro: `retro/2026-12-03-s7-queue-steer.md`.
