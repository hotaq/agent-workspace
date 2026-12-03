# S7 queue / steer: UX spec (option B)

Status: **owner chose option B** (2026-12-03): Enter = แทรก, Tab = ต่อคิว; one queued message that new text joins; on stop or error the queued text goes back into the box. Story: [`../../stories/S7-queue-steer.md`](../../stories/S7-queue-steer.md). Research: [`research.md`](research.md). Mock on the real CSS (gray theme): [`mock.html`](mock.html) `?o=b&s=1|2`. Pictures (WKWebView, 800×572 and 420×560, example text): [`option-b.jpg`](option-b.jpg) (chosen), [`option-a.jpg`](option-a.jpg) (not chosen, kept for the record; it still shows the old big card).

Protocol facts from Dev 2 (PR #38, checked on real Codex): a steer that is too late gets the error "no active turn"; a steer shows up as a `userMessage` in the same turn and the answer goes on in a new `agentMessage`.

## Words

- **แทรก (steer):** the message goes into the answer that is running now (`turn/steer`); Codex keeps going with it.
- **ต่อคิว (queue):** the message waits and is sent by itself as the next turn when the current answer ends.

## 1. Keys and buttons (while Codex answers)

| Key | Box has text | Box empty |
|---|---|---|
| **Enter** | แทรก | nothing (as today) |
| **Tab** | ต่อคิว (the box empties) | moves focus as normal |
| **Shift+Tab** | moves focus back as normal (never queues) | moves focus back |
| Shift+Enter | new line | new line |
| Esc | stops the answer (as today) | stops the answer |

- Thai IME: Enter or Tab that confirms Thai text never steers or queues (same guard as today, `isComposing` / keyCode 229).
- When Codex is not answering, nothing changes: Enter sends, Tab moves focus.
- Buttons in the capsule while Codex answers and the box has text: soft Stop (`--soft`) then a white round **steer icon** button (`aria-label="แทรกเข้าไปในคำตอบนี้ (Enter)"`, `title="แทรกเข้าไปในคำตอบนี้ (Enter) · Tab ต่อคิว"`). Box empty: spinner + white Stop, as today.

### Closing risk 1: keyboard trap (Tab)
- Tab queues **only** when Codex answers **and** the box has text. Queuing empties the box, so the very next Tab moves focus out. A keyboard user is never stuck: at most one Tab press is "used" per message, and Shift+Tab always moves focus back without queuing.
- The hint line says it while it applies (see risk 2), so nobody has to guess what Tab does.
- Esc keeps its meaning (stop). It is not used to leave the box, because Esc already stops the answer and must not change.

### Closing risk 2: steering by accident (Enter)
- **Placeholder** while Codex answers: "ถาม Codex · Enter แทรก".
- **Hint line shown** (not screen-reader only) while Codex answers and the box has text: "Enter แทรกเข้าไปในคำตอบนี้ · **Tab** ต่อคิวไว้ส่งทีหลัง". This is the one key hint the gray theme shows on screen, because here the key does something new. At 420 px the same line (it fits, see `option-b.jpg`).
- **Button changes**: the round white button shows the steer icon (↳, not Send's up arrow) and Stop turns soft, so the white button you would press is clearly not "Send".
- **Same words in the thread**: the steer block is labeled "แทรกระหว่างตอบ", so what you did is visible right after.
- Accessibility: the hint is the box's `aria-describedby` (as today), so screen readers hear it too.

### The steer icon
Owner: "ปุ่มแทรกเปลี่ยนเป็นไอคอนแทน". One hand-drawn SVG (no icon library), used on both steer buttons: an arrow that goes down and turns right into the answer (↳), so it reads "put into what is running" and never looks like Send's straight up arrow.

```html
<svg viewBox="0 0 18 18" aria-hidden="true"><path d="M5 3v6.5a2.5 2.5 0 0 0 2.5 2.5H14M10.5 8.5L14 12l-3.5 3.5" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/></svg>
```
- In the capsule: 40px white circle (`--round`), icon 18px. It stays a white circle: it is the main button, like Send.
- On the strip: **a bare icon like ✕** (owner: "ไม่ต้องใส่สีพื้นหลัง ๆ สีขาว แค่ปุ่ม ไม่ต้องมีวงกลม"): no fill, no circle, icon 14px in `--ink` (✕ is `--ink-2`, so ↳ stands out a little more). The button is still a 26px transparent target, gets `--outline-hover` on hover and the normal 2px `--focus` ring on keyboard focus. Before / after: [`strip-icon-before-after.jpg`](strip-icon-before-after.jpg).
- Both buttons: `aria-label` and `title` "แทรกเข้าไปในคำตอบนี้ (Enter)" (the capsule one adds " · Tab ต่อคิว" to the title). Before / after: [`steer-icon-before-after.jpg`](steer-icon-before-after.jpg).

## 2. The queued strip; edit or remove

Owner after seeing the first card: "รู้สึกว่ามันขึ้นมากล่องใหญ่ไปนะ". The card is now one slim strip (before / after: [`queued-before-after.jpg`](queued-before-after.jpg)).

- **One line, 34px**, tucked on top of the capsule with the same fill (`--surface`), inset 20px each side, top corners `--r-write`. It stays one line at 420 px.
- Content: "**รอส่ง ·** " (`--ink-2`) then the text (`--ink`), cut with … at the end; then a bare **steer icon** button (`--ink`, 26px target, no fill) and **✕** (`--ink-2`) (26px circle, `--ink-2`).
- **Click the text to edit**: the text moves back into the text box and the strip goes away (no separate edit mode, no "แก้" button). If the box already has text, the queued text goes first and a blank line separates them. The text is a real button (`aria-label="แก้ข้อความที่รอส่ง: …"`, `title="คลิกเพื่อแก้"`), so it works with the keyboard.
- The **steer icon** turns the queued text into a steer (useful after you queued with Tab and changed your mind).
- **✕** removes it; it is the last control (hardest to hit by accident).
- Screen readers: the strip is a group "ข้อความที่รอส่ง"; queuing announces "ต่อคิวแล้ว" through the status line.
- Sizes: 26px buttons pass the 24px minimum target (WCAG 2.5.8); the strip is a desktop window control, not touch.

## 3. How many

One message. Tab again while the strip exists adds the new text to the same strip on a new line (owner's choice). It stays one message, so Codex gets it as one turn.

## 4. Stop, timeout, error

| What happens | Queued strip | A steer in flight |
|---|---|---|
| Answer ends normally | sent as the next turn right away; becomes your normal message block | if Codex answers "no active turn": its text goes to the **front** of the queued strip (so it is sent first, as the next turn) |
| You stop (Esc / Stop) | **not sent**; text back into the box, hint "ข้อความที่รอส่งกลับมาอยู่ในกล่องแล้ว" | text back into the box (before the queued text) |
| Timeout, failed turn, Codex closed | same as stop | same as stop |
| `busy` from Rust | the strip keeps waiting | n/a |
| Codex refuses a steer for another reason | n/a | text back into the box, hint "แทรกไม่ได้ ข้อความกลับมาอยู่ในกล่องแล้ว" |

Nothing the owner typed is ever dropped without them pressing ✕. When two texts meet in the box, the older one goes first, separated by a blank line.

## 5. A steer in the thread

Inside the same turn, where the answer was when you sent it (Codex's `userMessage`): a right-aligned block like your messages (`--you-bg`, `--r-write`) with a small label "แทรกระหว่างตอบ" (`--text-small`, `--ink-2`) above it. The answer goes on below it (the new `agentMessage`). Copy under the answer copies Codex's text only, not your steer. Screen readers read "คุณแทรก: …".

## What option B drops

- **⌘Enter** for steer (option A's key): not needed, Enter steers.
- The owner's size change also drops the card's separate **แก้** button (click the text instead) and the second label line "ส่งเองเมื่อ Codex ตอบเสร็จ" (the strip says only "รอส่ง"). Stop/error keep the "back into the box" rule.
- One trade-off stays and is accepted by the owner's choice: a steer cannot be taken back once sent (Codex already has it). The placeholder, the shown hint and the แทรก button are there so it is never sent by surprise.

## Tokens and contrast

No new tokens or colors; the mock uses existing ones only (`mock.css`). New pairs:
| Pair | Ratio | Need |
|---|---|---|
| hint `--ink-2` on `--bg` | 6.61 | 4.5 |
| strip label "รอส่ง" `--ink-2` on `--surface` | 5.42 | 4.5 |
| strip text `--ink` on `--surface` | 12.45 | 4.5 |
| ✕ `--ink-2` on `--surface` | 5.42 | 3 |
| capsule steer icon `#141414` on `--ink` | 16.46 | 3 (icon) |
| strip steer icon `--ink` on `--surface` (hover: on `--soft`) | 12.45 (10.14) | 3 (icon) |
| soft Stop icon `--ink` on `--soft` | 10.14 | 3 |
| steer label `--ink-2` on `--bg` | 6.61 | 4.5 |

## Owner decisions (2026-12-03)

1. Option B: Enter = แทรก, Tab = ต่อคิว.
2. One queued message; new text joins it. Then: make it smaller (one-line strip, click to edit, steer and ✕ only), and the steer button is an icon; on the strip a bare icon without a circle.
3. On stop or error the queued text goes back into the box.
