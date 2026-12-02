# S4 chat screen spec: direction "1 เธรด"

Status: approved direction (owner, 2026-12-02: "แบบ 1 เธรด", no mixing). For Dev 2. Reference mockup: [`v2-thread/index.html`](v2-thread/index.html) (`?state=starting|empty|waiting|stream|stopped|error&err=…`, and `&scrolled=1` for the jump button). Screenshots: `docs/screenshots/s4-v2-thread-*.png`.

If this spec and the mockup disagree, this spec wins. If something is not covered here, ask UX/UI before guessing.

## 1. Tokens

### Color
| Token | Value | Used for |
|---|---|---|
| `--bg` | `#fafaf8` | window background |
| `--ink` | `#1d1e1c` | text, Stop button fill |
| `--ink-2` | `#5d5f5a` | secondary text: status, hints, waiting line, "หยุดแล้ว" line, placeholders |
| `--you` | `#ecece7` | your message block, inline `code` background |
| `--line` | `#dedfd9` | header bottom rule, error box border (decorative) |
| `--edge` | `#8a8c86` | text box border, outlined buttons, disabled Send outline |
| `--go` | `#1f5c48` | Send fill, focus ring (the one accent: "you can act here") |
| `--go-hover` | `#174a3a` | Send hover; Send active `#103629` |
| `--on-go` | `#ffffff` | icon on Send, Stop |
| `--err` | `#b42318` | error icon only |
| white | `#ffffff` | text box and error box surfaces |

No other colors. No gradients, shadows, blur, or glow.

### Type
- Family: `"IBM Plex Sans Thai Looped", system-ui, sans-serif` (see section 9 for the files).
- Weights: 400 (Regular) and 600 (SemiBold) only.

| Role | Size / line height | Weight |
|---|---|---|
| Body (messages, answer, text box) | 15.5px / 1.75 | 400 |
| App name in header | 14px | 600 |
| Header status, hints, label "ถึง Codex", waiting line | 13–14px | 400 (label 600) |
| Error title | 15.5px | 600 |
| Empty and starting title | 24px / 1.4 | 600 |
| Inline `code` (only `codex login`) | 14px | 600 |

### Spacing, size, radius
- Column: max width **680px**, centered. Window side padding 20px (12px under 560px).
- Your message: `max-width: 80%` of the column (92% under 560px), padding 9px 14px, gap 18px below it.
- Codex answer: 30px gap below each answer, 12px between paragraphs.
- Radius: 14px on your message and the text box (things you write); 10px on icon buttons, the error box and the jump button; 8px on the error action button; 4px on inline code. No pills.
- Minimum control size: **44×44px** for every button.

## 2. Window and layout

- Default window 800×600 (current `tauri.conf.json`). Proposed for S4: `minWidth: 420`, `minHeight: 480`, so the narrow layout below is the smallest. This is Dev 2's change to make in the S4 PR.
- Structure, top to bottom:
  ```
  header   [agent-workspace]                       [Codex · <status>]   one row, 1px --line below
  main     scrolls; column 680px centered
           (you)                                [ your message ]
           Codex answer as plain text ...
  footer   [ ↓ ไปคำตอบล่าสุด ]  (only when needed, see 6)
           ┌─────────────────────────────────────────────────┐
           │ textarea (auto-grows 1 → 180px, then scrolls)   │
           │ ถึง Codex   <hint>                       [ ■/↑ ] │
           └─────────────────────────────────────────────────┘
  ```
- **Narrow (< 560px, down to 420px):** side padding 12px; your message up to 92%; the second half of each hint (after " · ") is hidden. Nothing else changes. See `s4-v2-thread-narrow.png`.
- Landmarks: `header`, `main`, `footer`; one `h1` (the app name); the empty, starting and error titles are `h2`.

## 3. Components

### Header status (`p role="status"`)
The text is "Codex · " followed by:

| Screen state | Status word |
|---|---|
| starting | กำลังเปิด |
| empty, stopped, after a turn error | พร้อม |
| waiting, stream | กำลังทำงาน |
| start error | เปิดไม่ได้ |

### Your message
`<p>` block on the right with `--you` background and `white-space: pre-wrap` (keep the user's line breaks). Visually hidden prefix "คุณ: " for screen readers.

### Codex answer
- Plain text in the column, with a visually hidden prefix "Codex: ".
- Split into paragraphs on blank lines. Keep single line breaks (`pre-wrap`).
- **No markdown rendering in S4.** Code fences and `**` show as typed. Rendering is a later story.
- When a new `item` arrives in the same turn (see 5), start a new paragraph.

### Stream mark
A 9×9px `--ink` circle right after the last character while pieces are arriving. It is static (no pulse or blink), `aria-hidden`, and removed when the turn ends.

### Waiting line
`p.wait role="status"` in place of the answer before the first piece arrives:
- `กำลังรอคำตอบ · N วิ`, where N counts whole seconds since `chat_send` was called and updates once a second.
- From 60 s it reads `กำลังรอคำตอบ · 1 นาที 5 วิ`.
- It is removed when the first piece arrives.

### Stopped line
`p.after` under the partial answer: `หยุดแล้ว คำตอบที่ได้มาแล้วยังอยู่`. If Stop was pressed before any piece arrived, show only `หยุดแล้ว` in the answer's place.

### Error box
- White box with a 1px `--line` border, radius 10, padding 12/14, `role="alert"`.
- `h2`: the error icon (18px circle in `--err` with a white "!"; `aria-hidden`) followed by the title.
- `p` body in `--ink-2`, then one action button (outlined: white with a 1px `--edge` inset ring and `--ink` text).
- Turn errors go inside the turn, under any partial text with a 12px gap. Start errors go in the centered empty area.

### Text box
- `textarea` with `rows=1` that auto-grows to 180px and then scrolls. Placeholder `พิมพ์ข้อความ`.
- Visible `<label for>`: **ถึง Codex** (13px/600), then the hint, then the button, all in one row inside the box.
- The box has a 1px `--edge` border and radius 14. Focus shows a **2px `--go` outline on the whole box** (`:focus-within`, offset 1px). The textarea itself has no outline.
- Disabled (starting, start error): placeholder becomes `รอ Codex เปิดเสร็จ` (starting) or `ส่งได้เมื่อเปิด Codex สำเร็จ` (start error), with `cursor: not-allowed`.
- **Typing stays allowed while Codex works.** The text waits in the box until you send it after the turn ends.

### Send and Stop (same spot, 44×44, radius 10)
| | Send | Stop |
|---|---|---|
| Shown when | not working | waiting or stream |
| Icon | arrow up (stroke 2) | rounded square |
| Fill | `--go`, icon white | `--ink`, icon white |
| Hover / active | `#174a3a` / `#103629` | `#3a3b38` / `#000` |
| Disabled | transparent, 1px `--edge` ring, `--ink-2` icon (box empty or only spaces, starting, start error) | never disabled |
| `aria-label` and tooltip | `ส่ง (Enter)` | `หยุด (Esc)` |

### Hint text (next to the label)
| When | Text |
|---|---|
| not working | `Enter ส่ง · Shift+Enter ขึ้นบรรทัดใหม่` |
| working | `Esc หยุด · พิมพ์ข้อความถัดไปรอไว้ได้` |
| message too long (section 7) | `ข้อความยาวเกินไป ลองตัดให้สั้นลง` (stays until the text is short enough) |
| `busy` came back (section 7) | `Codex ยังตอบรอบก่อนอยู่ ส่งได้เมื่อตอบเสร็จ` (until the turn ends) |

### Jump button
- Label `↓ ไปคำตอบล่าสุด`, 44px tall, radius 10, white with a 1px `--edge` ring, centered above the text box.
- Shown only while a turn is running **and** you are not at the bottom (section 6).
- Clicking it scrolls to the bottom and turns auto-follow back on.

## 4. States and S3 mapping

Use `invoke` for commands and `listen` for events. The **`chat_send` promise is the one source for how a turn ends**. `chat://done` and `chat://error` carry the same result as the promise (`chat_send` resolves with the full text or rejects with the same `ErrorPayload`), so do not act on them a second time. `chat://piece` is the only event the screen needs.

| Screen state | Enter it when | Screen |
|---|---|---|
| **starting** | app window loads → call `chat_start` | title `กำลังเปิด Codex`, line `พิมพ์ได้เมื่อเปิดเสร็จ`; text box disabled; header `กำลังเปิด` |
| **empty** | `chat_start` resolves and there are no messages yet | title `ถาม Codex ได้เลย`; lines `Codex ตอบเป็นข้อความอย่างเดียว ยังรันคำสั่งหรือแก้ไฟล์ในเครื่องไม่ได้` and `แชตนี้ไม่ถูกบันทึก ปิดแอปแล้วจะหายไป ข้อความแรกจะรอนานกว่ารอบถัดไป`; focus in the text box |
| **waiting** | you send: add your message, clear the box, call `chat_send { text }` | your message + waiting line; Stop replaces Send |
| **stream** | first `chat://piece` of this turn | answer grows; stream mark at the end |
| **ready after a turn** | `chat_send` resolves (full text) | stream mark removed. Replace the shown answer with the resolved text only if they differ, so nothing is lost. Send is back |
| **stopped** | you press Stop or Esc → `chat_stop`; then `chat_send` rejects with `kind: "stopped"` | stopped line under the partial answer; Send is back; focus in the text box. **`stopped` is not an error**: never show an error box for it |
| **start error** | `chat_start` rejects | error box in the empty area (table in 5); text box disabled; focus on the action button |
| **turn error** | `chat_send` rejects with any other kind | error box inside the turn; partial text kept; Send is back |
| **busy** | `chat_send` rejects with `busy` (should not happen, since Send is hidden while working) | remove the message you just added, put its text back in the box, and show the busy hint |

- **Stop:** send it once. While `chat_stop` is in flight, leave the Stop button in place but ignore further presses. S3 measured the turn ending 0.002 s after Stop.
- **Closing the window** calls `chat_close` (also on app exit).

## 5. Pieces and errors

### Pieces
`chat://piece` carries `{ item, text }`, where `text` is a **delta** to append. If `item` differs from the previous piece's `item` in this turn, start a new paragraph first. Append text in place; never re-render the whole list for each piece.

### Error copy (Thai, exact)
The app never shows `ErrorPayload.message`, which is English and meant for logs.

| `kind` | Where | Title | Body | Action → what it calls |
|---|---|---|---|---|
| `not_installed` | start | ไม่พบ Codex ในเครื่องนี้ | แอปนี้คุยผ่านโปรแกรม Codex CLI ติดตั้ง Codex แล้วกดลองเปิดอีกครั้ง | ลองเปิด Codex อีกครั้ง → `chat_start` (back to starting) |
| `not_signed_in` | start | Codex ยังไม่ได้ลงชื่อเข้าใช้ | เปิด Terminal แล้วรันคำสั่งนี้หนึ่งครั้ง จากนั้นกดลองเปิดอีกครั้ง `codex login` | ลองเปิด Codex อีกครั้ง → `chat_start` |
| `wrong_version` | start | แอปยังไม่รองรับ Codex เวอร์ชันที่ติดตั้งอยู่ | อัปเดตแอปหรือเปลี่ยน Codex เป็นเวอร์ชันที่แอปรองรับ แล้วกดลองเปิดอีกครั้ง | ลองเปิด Codex อีกครั้ง → `chat_start` |
| `process_died` | turn | Codex ปิดตัวไปก่อนตอบเสร็จ | ข้อความบนจอยังอยู่ครบ แต่ Codex ที่เปิดใหม่จะจำบทสนทนาก่อนหน้านี้ไม่ได้ | เปิด Codex ใหม่ → `chat_start` (it closes the old one itself), then ready; the transcript stays |
| `timeout` | turn | Codex ไม่ตอบภายใน 2 นาที | รอบนี้ถูกยกเลิกแล้ว บทสนทนายังคุยต่อได้ | ส่งข้อความเดิมอีกครั้ง → add the same text as a new turn and call `chat_send` |
| `turn_failed` | turn | Codex ตอบรอบนี้ไม่สำเร็จ | ลองส่งอีกครั้ง ถ้ายังไม่ได้อาจถึงขีดจำกัดการใช้งานของ Codex | ส่งข้อความเดิมอีกครั้ง → `chat_send` |
| `text_too_long` | turn (backup for 7) | ข้อความยาวเกินไป | ข้อความยาวเกิน 64 KB ลองตัดให้สั้นลงแล้วส่งใหม่ | no button; your text goes back into the box |
| `closed` | (none) | (none) | (none) | not shown when the app closed it itself (restart, exit); otherwise treat it as `process_died` |
| `not_started`, `rpc`, `protocol`, `unsafe`, `internal`, any unknown kind | turn, or start if it came from `chat_start` | เกิดข้อผิดพลาดระหว่างคุยกับ Codex | ลองเปิด Codex ใหม่ ข้อความบนจอยังอยู่ครบ | เปิด Codex ใหม่ → `chat_start` |
| `stopped` | (none) | (none) | (none) | not an error: go to **stopped** |
| `busy` | (none) | (none) | (none) | see busy in section 4 |

## 6. Scrolling while streaming

- **Follow mode is on** when the bottom of `main` is within **48px** of the end. While it is on, each piece keeps the view pinned to the bottom (`scrollTop = scrollHeight`, instant, never smooth).
- **The moment you scroll up** (wheel, keys, or scrollbar) past those 48px, follow mode is **off**. Pieces still append, but the view does not move: it must never pull you down while you read.
- While follow mode is off and a turn is running, show the jump button. Click it, or scroll back to within 48px, to turn follow mode on again (and hide the button).
- On send, follow mode is turned on and the view jumps to your new message.
- When a turn ends, the jump button hides. The view stays where you are.

## 7. Keyboard and focus

| Key | Where | Does |
|---|---|---|
| Enter | text box, not working, text not empty | send |
| Enter | text box, while working | nothing (the hint already says why) |
| Shift+Enter | text box | new line |
| Enter while composing (IME, `event.isComposing`) | text box | nothing: it confirms the composed text |
| Esc | anywhere in the window, while working | stop (same as the Stop button) |
| Tab / Shift+Tab | everywhere | follows visual order: error action (if any) → jump button (if shown) → text box → Send or Stop |

- **Focus ring:** 2px `--go` outline with 2px offset on every focusable element (`:focus-visible`). The text box shows it on the whole box.
- **Focus moves:**
  - on ready: to the text box;
  - after send: stays in the text box;
  - after a turn ends or is stopped: stays where it was, or the text box if focus was on Stop (Stop is replaced by Send);
  - on a start error: to its action button.
  - Turn errors do not take focus; `role="alert"` announces them.
- **Long text check before send:** if the UTF-8 length of the text is over **65,536 bytes** (`MAX_TEXT_BYTES`), disable Send, show the too-long hint, and do not call `chat_send`.
- **Cursor:** `pointer` on buttons and `label[for]`; `not-allowed` on disabled ones.

## 8. Contrast and motion

- **Contrast** (WCAG AA, measured with `contrast-check.py`; every pair passes):

| Pair | Ratio | Needed |
|---|---|---|
| ink on bg / on your block | 16.02 / 14.12 | 4.5 |
| ink-2 on bg / on white / on your block | 6.18 / 6.46 / 5.45 | 4.5 |
| white on Send / on Stop | 7.83 / 16.74 | 4.5 (icon 3) |
| error icon `--err` on white | 6.57 | 3 |
| text box border `--edge` on white / on bg | 3.40 / 3.25 | 3 |
| focus ring `--go` on white / on bg | 7.83 / 7.49 | 3 |

  Your message block against the background is 1.13. That is fine: the block is not a control, and it is also told apart by its position on the right and the hidden "คุณ:" prefix. Any new color must be measured the same way before it ships.

- **Motion:** none.
  - The stream mark is static.
  - Scrolling is instant (`behavior: "auto"`).
  - There are no transitions on states.
  - If any transition is added later, it must be under 200ms and turned off by `@media (prefers-reduced-motion: reduce)`.
  - The waiting line's number changing once a second is text, not motion.

## 9. Fonts

- **IBM Plex Sans Thai Looped**, Regular and SemiBold, SIL Open Font License 1.1.
  - Files are already in the repo at `docs/design/S4-chat/fonts/`: `IBMPlexSansThaiLooped-Regular.ttf` (125,080 B), `IBMPlexSansThaiLooped-SemiBold.ttf` (124,760 B), and the license `OFL-ibmplexsansthailooped.txt`.
  - Upstream: IBM Plex, https://github.com/IBM/plex (also on Google Fonts).
- **Bundle them, do not load from the web:** the app is offline-first and keeps data local. Converting to WOFF2 will shrink them. Measure the real size and record the app size change in the PR, as S4 asks.
- **System font instead?** It works and adds 0 bytes: macOS ships its own Thai system font, which `system-ui` picks up. But it is a different, loopless design from the one the owner approved, so use it only as the fallback in the stack.
- Load with `@font-face` and `font-display: swap`. No other font files.

## 10. Not in S4

Saving chats, several chats, settings, themes, markdown rendering, approving commands, avatars, and a logo. Do not leave empty space or placeholder controls for them.
