# S7 queue / steer: UX answers and two options

Status: **proposal, owner has not chosen.** Story: [`../../stories/S7-queue-steer.md`](../../stories/S7-queue-steer.md). Research: [`research.md`](research.md). Mock on the real CSS (gray theme): [`mock.html`](mock.html) `?o=a|b&s=1|2`. Pictures (WKWebView, 800×572 and 420×560, example text): [`option-a.jpg`](option-a.jpg), [`option-b.jpg`](option-b.jpg).

This file answers story questions 1 to 5 from the UX side. Question 6 (what `turn/steer` needs and returns) is Dev 2's; Engineering Lead merges both.

## Words

- **ต่อคิว (queue):** the message waits and is sent by itself as the next turn when the current answer ends.
- **แทรก (steer):** the message goes into the answer that is running now (`turn/steer`); Codex keeps going with it.

## The two options

| | A · Enter ต่อคิว (recommended) | B · Enter แทรก |
|---|---|---|
| Enter while Codex answers | queue | steer |
| The other action | **แทรกเลย** button on the queued card, or **⌘Enter** | **Tab** queues |
| What you see after Enter | a "รอส่ง" card above the text box | your message inside the running answer |
| Like | Claude Code, Cursor (default), Zed, Copilot "Add to Queue" | Codex CLI |
| Risk | one more step to steer | Enter changes the answer you are reading by surprise; Tab no longer moves focus out of the box (keyboard trap for keyboard users) |

Both options share the same two pieces: the **queued card** and the **steer block**. Only the default key differs.

## Answers

**1. Keys and buttons.**
- A: Enter = queue. ⌘Enter = steer now. Shift+Enter = new line (as today). The card has **แทรกเลย** (turns the queued message into a steer). Esc still stops the answer.
- B: Enter = steer, Tab = queue (only while Codex answers and the box has text; otherwise Tab moves focus as normal). While you type, the box shows a soft Stop and a white steer button.
- Thai IME: Enter that confirms Thai text never queues or steers (same guard as today).
- Placeholder while Codex answers says what Enter does: "ถาม Codex · Enter ต่อคิว" (A) or "ถาม Codex · Enter แทรก" (B).

**2. Showing a queued message; edit or remove.**
- One card above the text box, same width as the box: label "รอส่ง · ส่งเองเมื่อ Codex ตอบเสร็จ" (`--ink-2`), the text on one line (cut with …), then **แทรกเลย** (white), **แก้**, **✕**.
- **แก้** moves the text back into the text box and removes the card (no separate edit mode). If the box already has text, the queued text goes first and a blank line separates them.
- **✕** removes it. Its text is not kept, so ✕ asks nothing but is the last button (hardest to hit by accident).
- At 420 px the buttons wrap under the text.
- Screen readers: the card is a group "ข้อความที่รอส่ง"; queuing announces "ต่อคิวแล้ว" through the existing status line.

**3. How many.** One card. Pressing Enter again while a card exists adds the new text to the same card on a new line. It stays one message, so Codex gets it as one turn, and nothing needs reordering. (Several cards: Claude Code and Codex CLI do it, but every extra card needs order, edit and remove; YAGNI until the owner asks.)

**4. Stop, timeout, error.**
| What happens | Queued card |
|---|---|
| Answer ends normally | sent as the next turn right away; the card becomes your normal message block |
| You stop (Esc / Stop) | **not sent**; its text goes back into the text box, hint "ข้อความที่รอส่งกลับมาอยู่ในกล่องแล้ว" |
| Timeout, failed turn, Codex closed | same as stop: back into the box with the same hint (the plan changed; you decide) |
| `busy` from Rust | the card keeps waiting |
| A steer that arrives after the turn already ended (Dev 2 confirms if this can happen) | sent as the next turn instead; no error shown |
| A steer that Codex refuses | its text goes back into the box, hint "แทรกไม่ได้ ข้อความกลับมาอยู่ในกล่องแล้ว" |

Nothing the owner typed is ever dropped without them pressing ✕.

**5. A steer in the thread.** Inside the same turn, where the answer was when you sent it: a right-aligned message block like yours (`--you-bg`, `--r-write`) with a small label "แทรกระหว่างตอบ" (`--text-small`, `--ink-2`) above it. The answer continues below it. Copy under the answer copies Codex's text only, not your steer. Screen readers read it as "คุณแทรก: …".

## Recommendation

**Option A.** It never changes the answer you are reading unless you ask (⌘Enter or แทรกเลย), it keeps Tab for keyboard focus, and the queued card makes "what will happen next" visible. Steering is one click on the card, which is also how Cursor turns a queued message into "Send Now".

## Tokens and contrast

No new tokens or colors; the mock uses existing ones only (`mock.css`). New pairs:
| Pair | Ratio | Need |
|---|---|---|
| card label `--ink-2` on `--bg` | 6.61 | 4.5 |
| card text `--ink` on `--bg` | 15.20 | 4.5 |
| card border / **แก้** outline `--edge` on `--bg` | 4.09 | 3 |
| **แทรกเลย** `#141414` on `--ink` | 16.46 | 4.5 |
| steer label `--ink-2` on `--bg` | 6.61 | 4.5 |

## Questions for the owner (max 3)

1. Enter while Codex answers: **A ต่อคิว** (recommended) or **B แทรก**?
2. One queued message (new text joins it) or several cards in a row?
3. When you stop an answer, should the queued message go back into the box (recommended) or be sent anyway?
