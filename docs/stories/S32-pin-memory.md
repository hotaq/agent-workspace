# S32: Pin a memory

Status: in progress · Owner: Dev · PR: Rust + IPC (this branch) · Plan step: S28 follow-up

## Goal
The owner can pin a memory on the Memory page so it is always in the index of every new chat. Today the index is newest first, at most 20 lines and 2 KiB, so an older memory drops out of it.

## Acceptance criteria
- [ ] Only the owner pins or unpins, from the Memory page. The model tools (`memory_read`, `memory_search`, `memory_save`) get no pin field; their schemas are unchanged, and a `memory_save` with `pinned` is refused.
- [ ] Owner notes and model memories can both be pinned. A pin changes nothing else: text, source (`by`, tag), date (`updated_at`), id and scope stay as they are.
- [ ] A new chat's index lists pinned memories first inside their own section (the owner's header or the model's header, never moved), then the newest fill what is left of 20 lines and 2 KiB. "+N more memories: use memory_search" counts the rest.
- [ ] At most 5 pins per scope, counted across the owner store and the model store, checked in Rust. A sixth is refused with a fixed message ("at most 5 memories can be pinned in one place; unpin one first").
- [ ] Pins count inside the 20 lines and the 2 KiB first. They may pass 2 KiB, up to `PINNED_INDEX_BYTES` = 4096 (10 pins of 80 four-byte characters with the longest label are about 3.7 KiB).
- [ ] A pinned memory tagged "from file/web" keeps its tag. The chat starts tainted, from the chosen set including pins, for Claude and for Codex.
- [ ] A memory that looks like a secret stays out of the index, pinned or not.
- [ ] Edit and "Keep as mine" keep the pin; delete and Undo remove it with the memory; a restored note is not pinned.
- [ ] A file with no `pinned` key loads as not pinned. A `pinned` that is not a boolean makes the scope unsafe (refused, like any other bad key). A store with no pins is byte for byte what it was.
- [ ] A pin reaches new chats only: an open or resumed chat keeps its index and taint.
- [ ] Pinning a memory tagged "from file/web" asks first (full text, the tag, and that new chats in this folder start as reading outside content); Cancel is the default and Esc cancels. Pin and "Keep as mine" are always two separate steps. (Web PR.)

## Out of scope
- The model pinning or reordering anything.
- More than 5 pins per scope; a pin that moves a memory to another scope.
- Pinning from the chat screen.

## Tasks
- [x] Store: `pinned` on `Note`, `Memory::set_pinned`, `PinLimit`, strict read
- [x] Index: pins first, caps, `PINNED_INDEX_BYTES`
- [x] IPC: `memory_set_pinned(folder, id, pinned)`; Rust finds the id in either store (the screen names no store), through `memory_scope`
- [x] Tests (Rust)
- [x] Web: ⋯ row menu (direction C), confirm for tagged memories, focus return, keyboard
- [x] Real-app run on a sample HOME, shots at 1200 and 420 px (docs/screenshots/s32-*.png)

## Numbers
Index text for a new chat (tiktoken), 30 memories, notes of about 130 English / 110 Thai characters; pins are the oldest ones, 5 in All chats and 5 in the folder:

| Pins | English cl100k / o200k | Thai cl100k / o200k | Thai bytes | Lines |
|---|---|---|---|---|
| 0 | 693 / 692 | 782 / 432 | 2180 | 17 en, 7 th |
| 5 | 694 / 693 | 778 / 428 | 2180 | 17 en, 7 th |
| 10 | 694 / 693 | 1085 / 585 | 2975 | 17 en, 10 th |

With short notes (about 40 to 50 characters, 20 lines fit) the 0, 5 and 10 pin indexes are the same size (English 654 to 663 cl100k, Thai 833 to 862): pins take lines that were already in the index. Only when pins alone pass 2 KiB (Thai) does the index grow: +303 cl100k, +153 o200k tokens, +795 bytes for 10 pins. Worst case is capped by `PINNED_INDEX_BYTES`.

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-21: created. Lead's calls 1 to 6 and Security's threat read (sec-s32-pin-threat.md) are part of the story.
- 2026-12-21: web wired (77debd8b). Real app, sample HOME, Codex: pinned the 23rd of 23 memories (outside the 20 newest); a chat started after the pin answered PELICAN-7. 2 engine calls. Finding: a chat that was already open and empty (made at app start, before the pin) was reused by New chat and answered "unknown", because it keeps the notes it started with (same as edits, S11). Not changed here; Lead decides.
- 2026-12-21: Tester M2 (Tab in the ⋯ menu lost focus in real WebKit): `step` now `preventDefault`s Tab and moves focus to ⋯ itself; real-key e2e (Tab, Shift+Tab) added.
- 2026-12-21: Lead's call (empty chat after a memory change). Each store counts its successful writes; a new chat notes the count when it is made. At the chat's first send (`chat_send`, before the turn count moves) every chat with no message and an older count is refreshed: Codex thread is released (idle only, `thread/unsubscribe`) and the next use makes a thread with the current notes (the existing stand-in path); a Claude chat's unused process is stopped and its first process starts with the current text. Nothing starts at the change itself; a chat with a message is never touched; no thread, no timer. Real app, sample HOME, Codex: pinned the 23rd of 23, New chat at once (no restart), answered PELICAN-7. 3 of 3 engine calls. Shot: s32-pin-then-new-chat-no-restart-1200.png.
