# S8: Saved chats you can open again

Status: ready · Owner: Dev 2 (logic, Rust and working markup), then UX/UI (styling) · PR: #48 (probe) · Plan step: after 7, item 1

## Goal
Chats are saved on this Mac. A list on the left shows past chats; clicking one opens it with its history, and the owner can keep talking (Codex remembers it). A chat that is still answering keeps answering in the background while the owner reads or writes in another chat.

## Owner's choices (2026-12-03)
- Layout A: a list on the left, 272 px, hidden and shown with ⌘\. At ≤ 560 px it is a drawer over the chat with a dark scrim. Mock and notes: `design/S8-saved-chats/` (UX/UI).
- Switching chats while Codex answers: the old chat **keeps answering in the background**.
- Delete and rename: later, not in S8.

## Known facts (Dev 2 probes on real Codex 0.169.0, PR #48 and #50)
- `thread/list` filters by exact `cwd` (realpath: `/var` and `/private/var` differ), pages, and returns id, name, preview (the first question), createdAt, updatedAt, cwd, source and status.
- `thread/resume` returns the old turns (your messages and answers) and the effective approval and sandbox. A `turn/start` after it continues the chat: Codex remembered a word from the first run. **No storage of our own is needed.**
- History pages: `thread/turns/list` (`itemsView: full`) and `thread/items/list`. Both `thread/read` with `includeTurns` and a `thread/resume` that returns the full history are deprecated (deprecationNotice): resume with `excludeTurns: true`, then page the turns.
- `thread/items/list` entries are `{item, turnId, startedAtMs, completedAtMs}`; `item.type` is `userMessage` or `agentMessage`.
- The app now starts threads with `ephemeral: true` (nothing saved; resume fails with "no rollout found"). S8 must use `false`.
- Codex saves to `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` as plain text, plus a sqlite index. A short 2-turn chat is 118 KB.
- An unfiltered list showed 3 chats that were not the probe's (origin unknown; the default list returns only interactive sources, and whether CLI chats appear was not tried). Every thread the probe saw had source `vscode`, including ours, so `sourceKinds` cannot tell them apart. Only `cwd` can.
- `thread/resume` with another `cwd` **overwrites** the thread's `cwd`. So ownership is checked **before** every resume: the id must be in `thread/list` with `cwd` = the app folder (not `thread/read` on an id of unknown origin).
- Codex does not name threads (`name` stays null); `preview` is the first question.
- Opening a thread that another process is writing fails ("already has an active writer"). Use one app-server.
- A missing file gives -32600 on read or resume, and the thread drops out of the list.
- **One app-server answers two threads at the same time** (#50): events interleaved 14 times and each thread's joined text matched its final answer exactly. Every event has a threadId except `account/*`. While A answered, steering A, stopping B, resuming C and sending in C all worked.
- Codex killed while two threads answer: both stay in the list; the open turn is saved as `interrupted` with only the question (the partial answer is not saved); resume and talk on works.
- Not in the saved history: an answer cut by a steer, and the answer of a stopped turn or of a turn when Codex died.
- A thread with no message is not saved and not listed.
- Warnings seen: "Code Mode unavailable" (we turn it off; no effect) and the resume deprecationNotice above.

## Acceptance criteria
- [x] **Probe first:** two threads answering at the same time in one app-server, events kept apart by threadId; plus `thread/items/list` item kinds and Codex dying mid-turn (PR #50: all work).
- [ ] **One fixed empty folder** for all app chats, mode 0700, in app data. It replaces today's new temp folder per start. Every thread uses its realpath as `cwd`.
- [ ] Threads start with `ephemeral: false`. Every `thread/start` and `thread/resume` sends sandbox read-only, approval never and no config override. Rust checks the effective values returned and refuses a thread if they differ.
- [ ] **Only the app's own chats:**
  - The list asks only for `cwd` = the app folder.
  - Before any resume, Rust checks in this order: the id is a UUID → it is in `thread/list` with `cwd` = the app folder → after resume, the returned `cwd`, sandbox and approval are the app's.
  - The screen can never open a CLI chat by id; there is a test with a CLI thread id.
- [ ] **List (layout A):**
  - The list shows the first question in one line, the time, and groups วันนี้ / เมื่อวาน / ก่อนหน้านี้, newest first.
  - The open chat has a `--surface` background; a chat that is answering shows ■ กำลังทำงาน.
  - Times: today and yesterday as HH:MM, older as "28 พ.ย.".
  - "+ แชตใหม่" and ⌘N start a new chat; ⌘\ hides and shows the list.
  - **Esc:** when the drawer is open, Esc closes the drawer only; with no drawer and Codex answering, Esc stops (as in S5). One Esc never does both.
  - In the list: Tab and Enter only (plain buttons, no roving focus, no ↑↓).
  - A new chat is not saved until its first message is sent. Until then it is a temporary top row "แชตใหม่ · ยังไม่มีข้อความ" that goes away if you switch without sending. The open row has `aria-current="true"`.
  - Drawer (≤ 560 px): 100% − 56 px wide; closes on a tap on the scrim or after picking a chat.
  - List hidden (> 560 px): the list button and a + button sit in the header with the chat name (ink, cut with …); at 420 px no name.
- [ ] **Open a chat:**
  - Opening shows the old turns, rendered with the S6 Markdown.
  - While loading: "กำลังเปิดแชต “<name>”" (only after 300 ms); the box is off with "รอเปิดแชตเสร็จ".
  - If the chat cannot be opened: "เปิดแชตนี้ไม่ได้" with ลองอีกครั้ง; the box is off with "ส่งได้เมื่อเปิดแชตสำเร็จ"; the list still works; a missing file also drops the chat from the list.
  - Focus goes to the box.
- [ ] **Background answering:**
  - Each chat has its own state: turn, stream, S7 queue and steers, give-back text and draft.
  - Switching never stops, mixes or drops another chat's answer, queue or draft.
  - Coming back shows everything that arrived while away.
  - The header status is the open chat's status.
- [ ] **Order table first:** the story's Logic notes hold a full table of events × chats (start, delta, done, error, stop, steer, queue, switch, resume, Codex dies) before code. A seeded test replays random event orders across 2–3 chats from round 1: 250 orders in CI and many more on the Mac.
- [ ] The intro line changes to "แชตนี้บันทึกไว้ในเครื่อง ปิดแอปแล้วเปิดกลับมาคุยต่อได้"; the empty list says "ยังไม่มีแชตที่บันทึก แชตใหม่จะขึ้นที่นี่หลังส่งข้อความแรก".
- [ ] e2e (WebKit) layout checks for the list and the drawer at 1200 and 420 px: rows at least 44 px high, the chat column still at most 680 px, and the drawer does not cover the box when closed.
- [ ] The PR lists:
  - JS and app size change, CI times and memory with 1 vs 3 chats open.
  - Before/after screenshots at 1200 and 420 px from a real run on real Codex (example prompts).

## Out of scope
- Delete, rename and archive (Codex has `thread/delete`, `thread/name/set` and `thread/archive`; a later story).
- Search across chats, ⌘1–9 and ⌘[ ].
- A work folder per chat and approvals (roadmap item 2).

## Reviews needed
- Tester.
- Security: `ephemeral: false`, the fixed folder replacing the temp folder, ids from the screen reaching resume, new Tauri commands, and chat text saved in `~/.codex`.
- UX/UI (new UI).

## Tasks
- [ ] Dev 2: probe (criterion 1), then Logic notes with the order table in this file (docs PR, Engineering Lead reviews), then code + tests in one PR with working markup
- [ ] UX/UI: styles to the mock in the next PR (visual-only, its own worktree)
- [ ] Engineering Lead: post read-only reviewers' results in the PR; merge after web, rust and e2e pass and all reviewers have posted

## Log
- 2026-12-03: Dev 2 probe of thread list/read/resume/archive/delete on real Codex 0.169.0 (PR #48). UX/UI drew options A and B with states.
- 2026-12-03: Owner chose layout A, background answering, and delete/rename later. Created as ready.
- 2026-12-03: Probe 2 (#50): one app-server answers two threads at once; Codex dying mid-turn keeps both chats. Dev 2 (logic) and UX/UI (screen) checked this file; their fixes are in (ownership checked through the list before resume, resume with `excludeTurns`, Esc order, times, loading and drawer details).
