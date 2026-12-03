# S8 · UX/UI answers to the Logic notes (PR #51)

Picture: `s8-answers.jpg` (1200 px, and 420 px with the drawer and the chat). Made from the real `tokens.css` and `app.css` on main; the chats in it are example data.

## 1. Marks on a background chat's row
The second line of a row shows one of these marks. It is the same 8 px mark as the header status (`--status-mark`), and it always comes with words, not only a color.

| State of the chat | Second line | Mark |
|---|---|---|
| answering | ■ กำลังทำงาน | square, `--ink` (already in the story) |
| finished while it was not open | ● ตอบเสร็จ · 14:40 | circle, `--ink`; the words are `--ink` |
| `chat://error` or `process_died` while it was not open | ■ ตอบไม่สำเร็จ · 14:41 | square, `--err`; the words are `--ink-2` |
| anything else | 14:40 | none |

- **When it shows:** only when `done` or an error lands while the chat is **not** the open one. A chat that ends while you are reading it gets no mark, because you saw it end.
- **When it goes:** when the chat is opened. It is screen state only; it is not saved and is gone after the app restarts.
- When a background chat's queue sends (S7), the mark goes back to ■ กำลังทำงาน.
- **List hidden:** this is the list button in the header when the list is hidden, or at 420 px. That button gets an 8 px `--ink` dot at its top right while any row has ● or the red ■. The dot has a 2 px `--bg` ring so it stands apart from the icon. Its label adds the reason, for example "แชตที่บันทึกไว้ · มีแชตที่ตอบเสร็จ".

## 2. A reopened turn with no saved answer
This covers a stopped or crashed turn whose turn status is `interrupted` and which has no answer item. The turn shows the question (and any steers), then one `.after` line in `--ink-2`:

> ไม่ได้บันทึกคำตอบ เพราะรอบนี้หยุดก่อนตอบเสร็จ

- It is not an error box, because there is nothing to retry. Asking again is just a new message.
- **A turn cut by a steer that still has an answer after the steer:** no line. The answer that is there reads fine, and the cut part was never final.

## 3. At launch
I recommend **a new empty chat**. The owner may still choose; both sides are below.

- **New chat (recommended):**
  - It is ready at once, with no resume or loading at start.
  - A question is never sent into an old chat by mistake.
  - At 1200 px the last chat is one click away at the top of the list. At 420 px it is two taps away.
- **Newest chat:**
  - It is good if the owner mostly carries on yesterday's work.
  - But each start waits for `chat_open` (the 300 ms line).
  - A failed open greets the owner with an error.
  - A long chat makes the context bigger without the owner asking for it.

## 4. Copy after Codex died (it still remembers the chat)
- **Error box (`process_died`, and `closed` the app did not cause):**
  - title unchanged: "Codex ปิดตัวไปก่อนตอบเสร็จ"
  - body: "ข้อความกลับมาอยู่ในกล่องแล้ว ส่งอีกครั้งได้เลย Codex จะเปิดใหม่และยังจำแชตนี้ได้ ยกเว้นคำตอบที่ค้างอยู่"
  - **No button.** The next send restarts the hub, so a "เปิด Codex ใหม่" button would only do what Send does.
- **Note line before the next turn** (it replaces S4's "เปิด Codex ใหม่แล้ว Codex จะจำบทสนทนาก่อนหน้านี้ไม่ได้"): "เปิด Codex ใหม่แล้ว Codex ยังจำแชตนี้ได้ ยกเว้นคำตอบที่ค้างอยู่ตอนปิดตัว"
- **General error (`OTHER`):** change its body "ลองเปิด Codex ใหม่ ข้อความบนจอยังอยู่ครบ" if its action also becomes "send again". That is Dev 2's call with the logic.

## New tokens
None beyond `--nav-width` and `--scrim` from `notes.md`. The marks use `--status-mark`, `--ink`, `--err`, `--bg` and `--r-round`.
