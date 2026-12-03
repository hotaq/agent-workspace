# S8: Saved chats you can open again

Status: ready · Owner: Dev 2 (logic, Rust and working markup), then UX/UI (styling) · PR: #48 (probe) · Plan step: after 7, item 1

## Goal
Chats are saved on this Mac. A list on the left shows past chats; clicking one opens it with its history, and the owner can keep talking (Codex remembers it). A chat that is still answering keeps answering in the background while the owner reads or writes in another chat.

## Owner's choices (2026-12-03)
- Layout A: a list on the left, 272 px, hidden and shown with ⌘\. At ≤ 560 px it is a drawer over the chat with a dark scrim. Mock and notes: `design/S8-saved-chats/` (UX/UI).
- Switching chats while Codex answers: the old chat **keeps answering in the background**.
- Delete and rename: later, not in S8.

## Known facts (Dev 2 probe on real Codex 0.169.0, PR #48)
- `thread/list` filters by exact `cwd` (realpath: `/var` and `/private/var` differ), pages, and returns id, name, preview (the first question), createdAt, updatedAt, cwd, source and status.
- `thread/resume` returns the old turns (your messages and answers) and the effective approval and sandbox. A `turn/start` after it continues the chat: Codex remembered a word from the first run. **No storage of our own is needed.**
- History pages: `thread/turns/list` and `thread/items/list`. `thread/read` with `includeTurns` is deprecated.
- The app now starts threads with `ephemeral: true` (nothing saved; resume fails with "no rollout found"). S8 must use `false`.
- Codex saves to `~/.codex/sessions/YYYY/MM/DD/rollout-*.jsonl` as plain text, plus a sqlite index. A short 2-turn chat is 118 KB.
- An unfiltered list also shows the owner's Codex CLI chats. Every thread has source `vscode`, including ours, so `sourceKinds` cannot tell them apart. Only `cwd` can.
- Codex does not name threads (`name` stays null); `preview` is the first question.
- Opening a thread that another process is writing fails ("already has an active writer"). Use one app-server.
- A missing file gives -32600 on read or resume, and the thread drops out of the list.
- **Not checked yet:**
  - Whether one app-server runs turns in two threads at the same time. This is needed for background answering and is task 1.
  - The kinds of item in `thread/items/list`.
  - The content of warnings and deprecation notices.
  - What happens when Codex dies mid-turn.

## Acceptance criteria
- [ ] **Probe first:** two threads answering at the same time in one app-server, events kept apart by threadId; plus `thread/items/list` item kinds and Codex dying mid-turn. Log in `docs/probes/`. If two turns at once do not work, stop and tell the Engineering Lead (the owner decides again).
- [ ] **One fixed empty folder** for all app chats, mode 0700, in app data. It replaces today's new temp folder per start. Every thread uses its realpath as `cwd`.
- [ ] Threads start with `ephemeral: false`. Every `thread/start` and `thread/resume` sends sandbox read-only, approval never and no config override. Rust checks the effective values returned and refuses a thread if they differ.
- [ ] **Only the app's own chats:**
  - The list asks only for `cwd` = the app folder.
  - Before any resume or read, Rust checks the id's format and that the thread's `cwd` is the app folder.
  - The screen can never open a CLI chat by id; there is a test with a CLI thread id.
- [ ] **List (layout A):**
  - The list shows the first question in one line, the time, and groups วันนี้ / เมื่อวาน / ก่อนหน้านี้, newest first.
  - The open chat has a `--surface` background; a chat that is answering shows ■ กำลังทำงาน.
  - "+ แชตใหม่" and ⌘N start a new chat; ⌘\ hides and shows the list; Esc closes the drawer.
  - A new chat is not saved until its first message is sent.
- [ ] **Open a chat:**
  - Opening shows the old turns, rendered with the S6 Markdown.
  - While loading, the screen shows "กำลังเปิดแชต …" (only after 300 ms) and the box is off.
  - If the chat cannot be opened, it shows "เปิดแชตนี้ไม่ได้" with ลองอีกครั้ง; a missing file also drops the chat from the list.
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
