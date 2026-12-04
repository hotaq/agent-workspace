# S8: Saved chats you can open again

Status: done · Owner: Dev 2 (logic, Rust and working markup), then UX/UI (styling) · PR: #48, #50 (probes), #49, #51, #52 (story, notes, answers), #53 (code) · Plan step: after 7, item 1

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
- [ ] **One fixed empty folder** for all app chats, mode 0700, in app data. It replaces today's new temp folder per start. Every thread uses its realpath as `cwd`. The folder itself must be a real folder, not a link, directly inside the app data folder, owned by this user (`getuid`); otherwise `unsafe_folder` before Codex starts (Security, #53).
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
  - A new chat is not saved until Codex takes its first turn (a piece comes, or the turn ends done, stopped or failed). Until then it is a temporary top row "แชตใหม่ · ยังไม่มีข้อความ" that goes away if you switch without sending. Once a message was sent in it (also one stopped before Codex took it, `not_sent`), the temporary row stays while you are in other chats, until Codex saves it (Security, #53 final round). It shows ■ กำลังทำงาน and the ● / ■ marks as a row does (they count for the list button too), picking it opens that chat (also when it is the open one), and the row it becomes is named by the message Codex took (Tester, #53). The open row has `aria-current="true"`.
  - Drawer (≤ 560 px): 100% − 56 px wide; closes on a tap on the scrim or after picking a chat.
  - List hidden (> 560 px): the list button and a + button sit in the header with the chat name (ink, cut with …); at 420 px no name.
- [ ] **Open a chat:**
  - Opening shows the old turns, rendered with the S6 Markdown.
  - While loading: "กำลังเปิดแชต “<name>”" (only after 300 ms); the box is off with "รอเปิดแชตเสร็จ".
  - If the chat cannot be opened: "เปิดแชตนี้ไม่ได้" and the reason; the box is off with "ส่งได้เมื่อเปิดแชตสำเร็จ"; the list still works; a missing file also drops the chat from the list.
    - `missing`, `not_ours`, `bad_id`, `unsafe`: no button (trying again fails the same way; UX/UI and Engineering Lead, #53).
    - Other kinds (`timeout`, `process_died`, …): "แชตยังอยู่ในเครื่อง กดลองอีกครั้งได้" with ลองอีกครั้ง.
  - Focus goes to the box.
- [ ] **Background answering:**
  - Each chat has its own state: turn, stream, S7 queue and steers, give-back text and draft.
  - Switching never stops, mixes or drops another chat's answer, queue or draft.
  - Coming back shows everything that arrived while away.
  - The header status is the open chat's status.
- [ ] **Order table first:** the story's Logic notes hold a full table of events × chats (start, delta, done, error, stop, steer, queue, switch, resume, Codex dies) before code. A seeded test replays random event orders across 2–3 chats from round 1: 250 orders in CI and many more on the Mac.
- [ ] The intro line changes to "แชตนี้บันทึกไว้ในเครื่อง ปิดแอปแล้วเปิดกลับมาคุยต่อได้"; the empty list says "ยังไม่มีแชตที่บันทึก แชตใหม่จะขึ้นที่นี่หลังส่งข้อความแรก".
- [ ] e2e (WebKit) layout checks for the list and the drawer at 1200 and 420 px: rows at least 32 px high (was 44; compact sizes, 32 px targets on a Mac with a mouse: Engineering Lead, 2026-12-04), the chat column still at most 680 px, and the drawer does not cover the box when closed.
- [ ] The PR lists:
  - JS and app size change, CI times and memory with 1 vs 3 chats open.
  - Before/after screenshots at 1200 and 420 px from a real run on real Codex (example prompts).

## Logic notes (Dev 2; no code yet)
Sources:
- `codex app-server generate-json-schema` of the pinned Codex 0.169.0.
- Two real runs on Codex 0.169.0 on the Mac (2026-12-03), with the app's safe settings and `ephemeral: false`:
  - `docs/probes/s8-resume-probe.py` / `.log` (PR #48)
  - `docs/probes/s8-concurrency-probe.py` / `.log` (PR #50)
- Every thread the probes made was deleted.

### What probe 2 settled (criterion 1)
| Question | Found | Run |
|---|---|---|
| Two turns at once in one app-server | **Yes.** A (1–120) and B (1–80) were started back to back. Their deltas interleaved: 14 switches between threads. Each thread's deltas joined up to exactly its own `item/completed` text, and both answers were right | 2, step 1 |
| Events kept apart | Every turn, item, delta, status, token and warning notification carries `threadId`. Only `account/updated` and `account/rateLimits/updated` have none; the app ignores those | 2, step 1 |
| Other threads while one answers | While A answered, all of these worked: steer A, stop B (B `interrupted`), resume an idle saved thread C, and start a turn in C. A ended `completed` with only the steer's answer; C answered | 2, step 2 |
| `thread/items/list` entry | `{ item, turnId, startedAtMs, completedAtMs }`. `item.type` is `userMessage` or `agentMessage` here | 2, step 3 |
| `thread/turns/list` with `itemsView: "full"` | Each turn's status and items in order. A steered turn is `[userMessage, userMessage(steer), agentMessage]` | 2, step 3 |
| Codex killed (SIGKILL) while A and B answer | Both threads are still listed. Each running turn is saved as `interrupted` with **only its `userMessage`**: the partial answer is not saved. Resume works, and a new turn answers | 2, step 4 |
| A new thread with no turn | Not written to disk, not listed. "Not saved until the first message" comes for free | 2, step 0 |
| Notices | `warning` "Code Mode is unavailable…" (we turn that tool off on purpose; harmless). `deprecationNotice`: resume with full history is deprecated; use `excludeTurns: true`, then page with `thread/turns/list` / `thread/items/list` | 2 |
| Resume moves the thread | `thread/resume` with another `cwd` **rewrites the thread's saved cwd** | 1, step 3 |

Two things the history does not keep, so the screen must not promise them after reopening:
- the answer part a steer cut off (S7: Codex never completes that item)
- the partial answer of a stopped or crashed turn

Reopened, a turn with **no** saved answer (stopped, failed, or Codex died) shows its question (and steers), then an `.after` line in ink-2: "ไม่ได้บันทึกคำตอบ เพราะรอบนี้หยุดก่อนตอบเสร็จ". A steered turn that still has an answer gets no such line (decision 2).

### Rust: one Codex for all chats
Today each `Conversation` owns its own app-server and folder, and `send` reads the server's lines for the whole turn. S8 changes that:

- **Hub** (one per app):
  - one app-server process in the fixed folder
  - one reader thread that routes each line by its kind:
    - reply (by request id) → the waiting caller (as for S7 steers)
    - notification with `threadId` → that chat's channel
    - notification without one → dropped
    - server request (approval) → declined, as today
    - a `threadId` with no chat → dropped
- **Chat** (one per open thread, keyed by thread id): today's turn state (one turn at a time per chat), with send, steer and stop unchanged. Many chats can run turns at once.
- **Folder:** `<app data>/codex-chats` with mode 0700.
  - On every start it is created if missing. Its realpath must be a folder owned by the user, with mode 0700 and **empty**.
  - Otherwise the hub does not start: error kind `unsafe_folder`, with `path` (the folder) and a fix the owner can do, for example "โฟลเดอร์ … ต้องว่าง ย้ายไฟล์ในนั้นออกแล้วเปิดแอปใหม่" (wording: UX/UI). The check runs before Codex starts.
  - Rust test: a file in the folder → `unsafe_folder`, and the fake app-server receives no `thread/*` request (not even a start).
  - Every `thread/start`, `thread/resume` and `thread/list` uses that realpath.
- **Opening an id from the screen:**
  1. The id must be a UUID (`^[0-9a-f]{8}-…$`, lower case).
  2. It must be in `thread/list cwd=<folder>`. This list is always checked first and is never skipped. It avoids reading or resuming another thread: because resume rewrites the cwd, resuming a CLI thread would pull it into our list.
     - Rust pages through `thread/list` (100 a page, following `nextCursor`) until it finds the id or there are no more pages. It never decides "not ours" from page 1 alone.
     - It never decides "ours" from a list read before this app start. A fresh scan runs on every `chat_open` of a chat that is not loaded. The only memory it may use is the ids this hub made itself with `thread/start` in this run.
     - Fake-server test: 120 chats in the app folder plus CLI chats elsewhere. The oldest chat (page 2) opens; a CLI id is `not_ours` after all pages; a page that fails gives `timeout`/`process_died`, never `not_ours`.
  3. Then `thread/resume { threadId, cwd, sandbox: "read-only", approvalPolicy: "never", excludeTurns: true }`, with no `config`.
  4. Rust checks the response: `approvalPolicy == "never"`, sandbox `readOnly` with no network, and `cwd` == folder. Anything else closes the thread and returns `unsafe`.
  5. Then `thread/turns/list itemsView=full`, paged oldest-first, up to 200 turns. Longer chats show the latest 200 in S8.
- **A chat that is already loaded** (it answers in the background, or was opened before) is never resumed again. Its state is already in the screen.
- **Unloading:** a chat is closed in Codex (`thread/unsubscribe`) when it is idle and not open. The hub then keeps at most the open chat plus the chats that are answering.
  - The screen calls `chat_release` once for a hidden chat as soon as it is idle (no turn, no queue, no steer in flight), and again after each later time it went busy and idle while hidden. The screen keeps its turns, draft and give-back text (the screen cap is separate); its next send opens it in Codex again (Tester, #53).
  - `thread/unsubscribe` is sent only for the chat's own opening (its route generation): a release from an older opening never unsubscribes a newer one.
- **Screen cap:** the screen also keeps the turns of at most **5** chats.
  - Beyond that, the least recently opened **quiet** chat that is not open drops its turns and becomes `loaded: false`; the next open reloads it from Codex. Its box text is kept and comes back.
  - A new chat Codex has not saved is never dropped: Codex could not open it again, and its box (the message that came back after `not_sent`) would be lost (Security, #53 final round).
  - Quiet: idle, no queue, no steer waiting for its result, no text held to give back, and its last turn did not end in an error. So dropping never loses the owner's text, queue, give-back blocks or last error (Tester, #53).
  - A chat that is not quiet is never dropped. When none can go, the screen keeps more than 5 for a while; the cap is checked again each time a chat becomes quiet (Tester, #53).
  - The PR measures memory (app + Codex) with 1, 3 and 6 chats opened.

New and changed commands. Every event and result carries `chat` (the thread id) and `turn`; turn numbers are unique across the app, so a late event can never land in another chat:

| Command | Does | Errors (kinds) |
|---|---|---|
| `chat_list { cursor? }` | `thread/list cwd=<folder>`, newest first, 50 a page → `[{ chat, title, createdAt, updatedAt, running }]`. `title` = `preview` cut to one line (`name` is null; rename comes later) | `not_started`, `process_died`, `timeout` |
| `chat_new` | `thread/start` (safe settings, `ephemeral: false`) → `{ chat }`. Nothing is on disk until the first send | as `chat_start` today |
| `chat_open { chat }` | the checks above → `{ chat, turns: [{ status, items: [{ kind: "user" \| "steer" \| "answer", text }] }] }`. A loaded chat returns at once with `loaded: true` and no turns | `bad_id` (not a UUID), `not_ours` (not in our list), `missing` (-32600 from read/resume: file gone), `unsafe`, `process_died`, `timeout` |
| `chat_send { chat, text }`, `chat_steer { chat, text, turn }`, `chat_stop { chat, turn }` | as S4/S7, for that chat only. `chat_stop` names the turn the screen means | as today, plus `not_open` (Rust has no such chat); `chat_send` also `not_sent` (stopped before anything went to Codex) |
| `chat_close` | stops the hub (window closing). Running turns end as `closed` | — |

`chat_start` goes away. **At launch** the screen calls `chat_list` and opens a new empty chat (`chat_new`). Nothing is resumed until the owner picks a row (decision 3).

**One turn per chat, one lock (Engineering Lead, #53 round 2):** each chat has one turn state that every conversation it ever has shares (Rust `Turns`). Every move goes through it, under its one lock:

    idle ──send──▶ starting ──turn/start sent──▶ running ──Stop──▶ stopping ──Codex confirms──▶ idle
      │               └─Stop: never sent, ends not_sent              └─the deadline passes: Codex dies
      └─release (idle only)──▶ released (no conversation; the next send opens it in Codex again)

- `chat_send` reserves its turn (idle → starting, or `busy`) in the command itself, before any worker and before the chat is opened in Codex again: a Stop that comes while it is still opening is kept, and the turn is never sent. `chat_stop` and `chat_send` run on different threads, so a Stop can even run first: it names its turn (`turn`), and a Stop for a turn not reserved yet is kept, so that turn begins stopped. Either way the send ends `not_sent`, its own result (Security and Tester, #53 round 2).
- A Stop after `turn/start` went out interrupts as soon as the turn id is known, through the turn's own process and thread kept in the turn state: the Stop never picks a conversation outside the lock, so a turn id that comes in just before it is never missed.
- Steer client ids are never used twice in the app's life (request ids start again in every Codex process; the steers a chat has seen last across processes), so a steer never takes an old process's confirmation (Tester, #53 round 2).
- A release happens only when idle, decided under the same lock as a send's begin; its `thread/unsubscribe` goes out before that lock is let go and before any later resume.
- Each turn has one deadline (Stop moves it, see the table) and one answer: the wait reads the deadline each time, so a turn that Codex completes after its own timeout, while it was stopping, keeps every part (also the one before a steer).
- **Saved:** a new chat is unsaved until one of its turns gets a turn id from Codex (Codex saves a thread from its first turn on). An unsaved chat that cannot be resumed (`missing`, `not_ours`: Codex died before it saved it) gets a new thread that stands in for it, under the same key, so the owner can send again in the same chat. A saved one is always resumed, never replaced (Security, #53).
- `thread/resume` that works but whose history then fails: Codex is told at once (`thread/unsubscribe` of that opening).

**Codex dies:**
- Causes: the process exits, or Codex never confirms the end of a turn Rust waits on: `turn/start` gets no reply in time, a timed-out turn is not confirmed within 1 s of its interrupt, or a Stop is not confirmed within the stop wait (150 s, longer than a turn's own timeout). The process is shared, so one turn is never ended on its own: Rust stops the process. These are the only times Rust stops it besides `chat_close` (Engineering Lead and Security, #53).
- Every running chat gets `process_died`, also the one whose turn was not confirmed (never `timeout` or `stopped`), so every chat gets its text back and the same copy.
- Every chat with a running turn gets `process_died` (one `chat://error` each).
- Every chat is marked "not loaded".
- The next `chat_send` or `chat_open` in any chat restarts the hub, then resumes that one chat (checks as above) before sending.
- Codex still remembers the chat, so the copy changes (decision 4):
  - error: "ข้อความกลับมาอยู่ในกล่องแล้ว ส่งอีกครั้งได้เลย Codex จะเปิดใหม่และยังจำแชตนี้ได้ ยกเว้นคำตอบที่ค้างอยู่"
  - note line after the restart: "เปิด Codex ใหม่แล้ว Codex ยังจำแชตนี้ได้ ยกเว้นคำตอบที่ค้างอยู่ตอนปิดตัว"

### Screen state
- `chats: Map<chat, ChatState>`. `ChatState` is today's S4/S7 state of one chat: phase, `segs`, queue, in-flight steers, give-back blocks, draft text, last error, plus `loaded`. As in S7 it lives in refs, so the order of results never depends on rendering.
- `open: chat | null`: which chat the screen shows.
- `list`: the rows from `chat_list`, updated locally:
  - a new chat's first turn that Codex takes: the row is added at the top
  - `done`: `updatedAt`, and the row moves to the top
  - running on and off
- Every event handler finds `chats[payload.chat]` and applies the S4/S7 rule there. Being open or not changes only what is drawn. A payload for a chat the screen does not know is dropped.
- Marks ● / ■ (decision 1), in two fields per chat:
  - `ending: { kind: "done" | "error", seq } | null`, set by the **handler** every time a turn ends, or its queued send fails, whether the chat is open or not. `seq` is one counter for the whole app that only goes up.
  - `seenSeq`, set only on the **drawing / opening side**:
    - when the owner opens the chat: `seenSeq = ending.seq`
    - when the open chat is drawn after a new `ending`: `seenSeq = ending.seq`
  - The row shows the mark when `ending.seq > seenSeq` and the chat is not open. This is worked out only while drawing: ● (ink) for `done`, ■ (`--err`) for `error`. A dot shows on the list button when the list is hidden or the screen is 420 px and any chat has a mark. The button's label names the marks as the rows do: "แชตที่บันทึกไว้ · มีแชตที่ตอบเสร็จ", "· มีแชตที่ตอบไม่สำเร็จ", or "· มีแชตที่ตอบเสร็จและแชตที่ตอบไม่สำเร็จ" (Tester, #53).
  - Neither field is kept across app starts.
- **Rule: no handler reads `open`; only drawing and focus do (that includes `seenSeq`).** That is what makes switching safe.

### Order table: events × chats
X is the chat the event belongs to; Y is any other chat. "Open" or "background" is X's place on screen when the event comes.

| Event (X) | X open | X in background | Any Y |
|---|---|---|---|
| send (owner presses Enter in X) | S4: X `waiting`, box cleared | — (only the open chat can send) | unchanged |
| `chat://piece` | S7: text added to X's turn part; drawn | the same change in X's state; not drawn; the row shows ■ กำลังทำงาน | unchanged |
| `chat://done` | S7 `parts` rule; X `ready`; then X's queue sends (S7) | the same: **X's queue sends in the background** (the owner queued it for X); the row's time updates and moves to the top. In both columns the handler sets `ending = { done, next seq }`; open: drawing sets `seenSeq`, so no mark; background: ● at draw | unchanged |
| `chat://error` (timeout, turn_failed) | S4/S7: error box; queued and steer text back into X's box | the same, in X's draft. In both columns `ending = { error, next seq }`; background: ■ at draw | unchanged |
| stop (Esc / ■ in X) | X is **stopping** until Codex confirms the turn ended (`turn/completed`, usually `interrupted`); only then `stopped` (S7: text back in the box). While stopping: header "Codex · กำลังหยุด", hint "กำลังหยุด ส่งได้เมื่อหยุดเสร็จ" (from 5 s: "ยังรอ Codex หยุด · {เวลา} · ข้อความในกล่องยังอยู่"), placeholder "รอหยุดเสร็จ", ■ and แทรก disabled ("กำลังหยุด"); Enter and Tab do nothing, typed text waits in the box. Rust starts no turn in X meanwhile (`busy`): Codex 0.169.0 would steer a `turn/start` into the still active turn (start_or_steer_turn). Pieces of the turn still show until it ends | the same, in X's state; the row shows ■ กำลังหยุด | unchanged: Y keeps answering |
| stop while X is being opened again for a send (after a release or a restart), or before X's send was reserved | the Stop is kept in X's turn: the send ends `not_sent` and nothing goes to Codex. The turn goes from the screen and its message goes back in X's box (a queued send: the queued text, with the S7 notice); no error, no mark. Nothing was saved, so the message would else be lost once X is released | the same, in X's state | unchanged |
| a new chat is left before `chat_new` answers | when it answers, the screen calls `chat_release` for it at once: nothing on screen keeps it (Tester, #53). Also when the answer and the switch land in one React batch: both read refs, not the rendered panes (Tester, #53 round 2) | — | — |
| **stop that Codex never confirms** | after the stop wait (150 s from Stop, also past the turn's own timeout) Rust takes the shared process as hung and stops it: "Codex dies" below, X too gets `process_died`. X is never reported `stopped` before Codex confirms, and is never cut off alone (`thread/unsubscribe` does not end a running turn in Codex 0.169.0, upstream thread_unsubscribe.rs) | the same, in X's state | Y running: `process_died` (Codex dies). Y idle: not loaded (Engineering Lead and Security, #53) |
| steer sent / resolves / `not_running` / `stopping` | S7 rules, in X | the result may land after the owner switched away: the same S7 rule in X's state (`not_running` → front of X's queue; it sends after X's `done`, in the background) | unchanged |
| queue (Tab in X) | S7 | — | unchanged |
| **switch X → Y** (click a row, ⌘N for a new one) | X's draft text and give-back blocks stay in X; nothing is sent, stopped or dropped. Then Y opens: if `loaded`, drawn from state at once; else `chat_open` | — | — |
| **switch while X's `chat_open` is loading** | the later click wins: the earlier `chat_open` result is still stored in its chat (so a second open is not needed), but it is not drawn | — | — |
| `chat_open` resolves | turns drawn (a turn with no saved answer gets the `.after` line); box on; focus box; `seenSeq = ending.seq` | stored as `loaded`; drawn when opened | unchanged |
| open X (loaded) | `seenSeq = ending.seq` (the mark goes); drawn from state | — | unchanged |
| `chat_open` fails `missing` | "เปิดแชตนี้ไม่ได้"; the row is removed | the row is removed | unchanged |
| `chat_open` fails `not_ours`, `bad_id`, `unsafe` | "เปิดแชตนี้ไม่ได้" and the reason, no button | not drawn | unchanged |
| `chat_open` fails (other: `timeout`, `process_died`, …) | "เปิดแชตนี้ไม่ได้", "แชตยังอยู่ในเครื่อง กดลองอีกครั้งได้" + ลองอีกครั้ง | not drawn | unchanged |
| window closes while a command waits to start Codex | the command fails `closed` and starts nothing: each command notes the close count when it comes in (Security, #53) | — | — |
| window closes, a new hub opens X, then a command from before the close goes on | the command fails `closed`: every way to X's conversation (also when X is already open) checks that it belongs to the hub of the command's close count, so text sent before the close never goes out in the new hub (Security, #53) | — | — |
| two opens of one chat at once (also through a stand-in's id) | one resumes it; the other waits, then finds it open (`loaded: true`) (Security, #53) | — | — |
| **Codex dies** (`process_died` on each running chat) | decision 4 copy; text back in X's box | the same in X's state; the row's ■ กำลังทำงาน ends; `ending = { error, next seq }` (in both columns) | Y running: the same. Y idle: becomes `loaded: false`; the next open or send resumes it |
| app starts | a new empty chat is open; the list is loaded; nothing is resumed | — | — |
| X's queued send fails after `done` (`process_died`, or any other error but `busy`) | the queued text goes back into X's box with the S7 notice; the turn shows its error with no action button (the text is already back) | the same, into X's draft with the S7 notice, shown when the owner opens X; `ending = { error, next seq }` (in both columns): ■, never ● | unchanged |
| X's queued send gets `busy` | S7: the queue strip keeps waiting; no new ending (the `done` before it stands: ●). Rust cannot give it in S8: `Busy` comes only from `send_turn` while that conversation has a running turn, a chat runs one `chat_send` at a time, and `EndTurnOnDrop` ends the turn before `chat_send` emits `done` (lines in the PR) | the same | unchanged |
| send in X after Codex died | Rust restarts the hub, resumes X, then sends: one `chat_send` from the screen; it waits as `waiting` | — | Y stays not loaded until opened |
| new chat X, no message, switch away | X is dropped from `chats` (Codex never saved it) | — | — |
| window closes / app quits | `chat_close`: running turns are saved by Codex as `interrupted`; queue and drafts are lost (as S4/S7) | the same | the same |

### Seeded test (criterion "order table")
- A model run on the screen state with 2–3 chats. Each round draws a random order of the events above:
  - Rust events and command results, released in random order
  - owner actions: send, steer, queue, stop, switch
  - Codex dies
- **Property 1 (isolation):** after every step, each chat's state equals the state from replaying **only that chat's events**, in the same order, with no switching. Switching and other chats' events must change nothing.
- **Property 2 (S7 invariants, per chat):**
  - every typed text ends in exactly one place: sent, queue, box or shown steer
  - the queue never sends after a non-`done` ending
  - a failed queued send puts its text back into that chat's draft, never into another chat's
- **Property 3:** a payload for chat X never changes Y; an unknown chat is dropped.
- **Property 4 (cap):** at most 5 chats keep turns once enough of them are quiet; only a quiet chat is dropped (so no draft, queue, steer, give-back text or error is lost), and reopening it shows Codex's saved turns. The capped run (cap 1) checks: a dropped chat was quiet, the cap holds whenever a hidden chat is quiet, and a reopened chat's box equals its solo replay.
- **Property 5 (marks):**
  - `ending` takes part in property 1: it must be the same whether the chat was open or not when its events came, because the handler never reads `open`.
  - Only `seenSeq` may depend on switching, so it is left out of property 1.
  - At the end of each round, a chat shows a mark exactly when its last ending came after the last time it was opened or drawn while open.
  - Opening it clears the mark.
- Rounds: 250 in CI, 20,000 on the Mac. Round 1 runs from the first commit, as asked.
- Rust: fake app-server tests for the hub:
  - two threads' lines interleaved go to the right chats
  - a crash ends every running chat once
  - `unsafe_folder` sends no `thread/*` request
  - the ownership scan follows `nextCursor` over 120 chats
  - `chat_open` refuses a bad id, a foreign id (a CLI thread made by the fake: its cwd is elsewhere), a missing file, and an unsafe resume reply

### Decisions on the open questions (UX/UI in PR #52, `design/S8-saved-chats/answers.md`; Engineering Lead)
1. **Marks on a row:** ● (ink) when an answer finished, ■ (`--err`) when it failed. They show when the owner has not yet seen the chat's latest ending on screen: it was never drawn while that chat was open. For example, A's `done` arrives while A is open, but the owner switches to B before it is drawn, so A shows ●. They go away when the chat is opened. They are not kept across app starts. When the list is hidden or the screen is 420 px, a dot shows on the list button. State per chat: `ending` (set by handlers) and `seenSeq` (set by drawing and opening); see Screen state.
2. **A reopened turn with no answer:** an `.after` line in ink-2, "ไม่ได้บันทึกคำตอบ เพราะรอบนี้หยุดก่อนตอบเสร็จ". A steered turn that still has an answer gets no line.
3. **At launch:** a new empty chat; nothing is resumed. The latest chat is one click away in the list.
4. **`process_died` copy:** "ข้อความกลับมาอยู่ในกล่องแล้ว ส่งอีกครั้งได้เลย Codex จะเปิดใหม่และยังจำแชตนี้ได้ ยกเว้นคำตอบที่ค้างอยู่"; note line: "เปิด Codex ใหม่แล้ว Codex ยังจำแชตนี้ได้ ยกเว้นคำตอบที่ค้างอยู่ตอนปิดตัว".

### Size and risk
**Size: L** (was M with one chat at a time; background answering is the owner's choice).
- Rust: about 500–700 lines with tests: hub routing, the per-chat map, the folder check, open/list, restart and resume.
- Web: about 600 lines with tests:
  - per-chat state (moving today's single-chat state into a map)
  - the list and drawer markup
  - the model test

| Risk | Level | What keeps it small |
|---|---|---|
| Moving S4/S7 state into a per-chat map breaks S7's order fixes | high | the isolation property replays S7's own seeded orders inside each chat |
| Hub routing (one reader for all chats) | medium | the same pattern as the S7 reply routing; fake-server interleave tests |
| Opening a foreign thread (CLI) by id | high if missed | the list check before read/resume, plus tests; Security review |
| Answers lost from history (stop, crash, steer) | known, small | shown honestly in the copy; Codex behaviour, not ours |
| Memory with many loaded chats | medium | unsubscribe idle chats; the PR measures 1 vs 3 open |
| `includeTurns` / full-history resume removed in a later Codex | low | not used: `excludeTurns` + `turns/list` |

Security: `ephemeral: false` (chat text saved in `~/.codex`), the fixed folder check, the id checks before resume, `thread/list`/`resume`/`turns/list`/`unsubscribe` added to the requests we send, and the new commands. No new Tauri permission and no file access of our own beyond creating and checking the folder.

## Out of scope
- Delete, rename and archive (Codex has `thread/delete`, `thread/name/set` and `thread/archive`; a later story).
- Search across chats, ⌘1–9 and ⌘[ ].
- A work folder per chat and approvals (roadmap item 2).

## Reviews needed
- Tester.
- Security: `ephemeral: false`, the fixed folder replacing the temp folder, ids from the screen reaching resume, new Tauri commands, and chat text saved in `~/.codex`.
- UX/UI (new UI).

## Reviews (PR #53)
Full tables with each finding, fix and test are in the PR #53 body.

| Round | At | Reviewers | Blocks | Fixed in |
|---|---|---|---|---|
| Before FLOW 6 | ed7490d | Security, Tester | folder rule, close vs earlier commands, one open per thread, cap drops only quiet chats | c30db20 |
| 1 | 005dc33 / 6cbb056 | Security, Tester, UX/UI (copy) | 7: Stop said `stopped` while Codex still ran; the fake hid it; Codex-dies results; sends across a close; hidden chats never released; list-button label; 6 missing kinds in queue tests | c30db20 |
| 2 | c30db20 | Security, Tester | 5: 3 races decided under different locks (Stop during resume, the part before a steer lost at the deadline, release vs begin), an unsaved first send that could not be sent again, and a late `chat_new` never released | 9c2cd2d (root cause: one turn state machine per chat) |
| 3 | 9c2cd2d | Security, Tester | 4: Stop before the send was reserved, `not_sent`, same-batch release, steer ids across restarts | c149d3c |
| Extra 1 | c149d3c | Security | 1: a new chat stopped before its first send lost its text after the cap | 3b0ca2a |
| Extra 2 | 3b0ca2a | Security, Tester | 2 regressions of 3b0ca2a on the temporary row (click, marks), plus the older title follow-up | 3ef3b02 |
| Pass | 3ef3b02 | Security, Tester; UX/UI passed the real-run screenshots | none | merged as 87f2530; its last 2 tests (691e923) go in by PR #55 |

Follow-ups (not blocking, not in S8):
- `stop_upto` should keep the exact label, not `<=`.
- Check `not_sent` before and after opening the chat, so a resume error never replaces the cancel result.
- After `process_died` before the UI had proof that A was saved, the guessed title can differ from Codex's preview; take Codex's preview on the next list load.
- Returned text plus draft over 64 KiB shows the length warning instead of the give-back notice.
- Folder copy says "move the files" also for a link, owner or mode refusal.
- The cache seeded test compares only the first reopen.
- Styling of the list and drawer (UX/UI, next PR).

## Tasks
- [x] Dev 2: probe (criterion 1), then Logic notes with the order table in this file (docs PR, Engineering Lead reviews), then code + tests in one PR with working markup
- [ ] UX/UI: styles to the mock in the next PR (visual-only, its own worktree)
- [x] Engineering Lead: post read-only reviewers' results in the PR; merge after web, rust and e2e pass and all reviewers have posted

## Log
- 2026-12-03: Dev 2 probe of thread list/read/resume/archive/delete on real Codex 0.169.0 (PR #48). UX/UI drew options A and B with states.
- 2026-12-03: Owner chose layout A, background answering, and delete/rename later. Created as ready.
- 2026-12-03: Probe 2 (#50): one app-server answers two threads at once; Codex dying mid-turn keeps both chats. Dev 2 (logic) and UX/UI (screen) checked this file; their fixes are in (ownership checked through the list before resume, resume with `excludeTurns`, Esc order, times, loading and drawer details).
- 2026-12-03: Code PR #53 opened (S8 → review). Reviews above.
- 2026-12-04: Security and Tester passed at 3ef3b02; UX/UI passed the real-run screenshots; owner approved them. PR #53 merged as 87f2530 (S8 → done). Retro: `docs/retro/2026-12-04-s8-saved-chats.md`.
