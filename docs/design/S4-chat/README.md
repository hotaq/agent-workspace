# S4 chat screen design

Status: **direction chosen: "1 เธรด" (round 2)**, by the owner on 2026-12-02, without mixing. The spec for Dev 2 is [`spec.md`](spec.md). **Proposed 2026-12-02:** a Hermes Agent style theme for the same design ([`theme-hermes.md`](theme-hermes.md), mockup `v3-hermes/`, screenshots `s4-hermes-*.png`); if approved, it replaces spec section 1. Design only: no app code, nothing in `src-tauri/` or `web/` changed.

- Round 1 (A สลิป, B หน้าปัด, C ขอบหน้า) was turned down: "ไม่ชอบสักอันลองไปดูของเจ้าอื่นๆแล้วเอามาปรับ" ("didn't like any of them, go look at what others do and adapt it"). It is kept below as history. Round 2 drops the themes and builds a plain working chat from patterns that shipped apps use: see [`research.md`](research.md).
- Mockups: `v2-thread/index.html`, `v2-transcript/index.html` (round 2) and `a-slip/`, `b-panel/`, `c-margin/` (round 1). Add `?state=starting|empty|waiting|stream|stopped|error` and, for errors, `&err=not_installed|not_signed_in|process_died|timeout`.
- Sheets: `sheet.html?mode=v2compare`, `sheet.html?mode=compare` (round 1), `sheet.html?dir=<folder>&mode=errors|narrow`.
- Screenshots, round 2: `docs/screenshots/s4-v2-compare.png`, `s4-v2-<thread|transcript>-<state>.png`, `-errors.png` (all 4 errors), `-narrow.png` (420 px). Round 1: `s4-<a|b|c>-*.png`, `s4-compare.png`.
- These are static HTML mockups: each control only moves the mockup to the state the real app would reach. Checked by reading the code and the rendered screenshots, not by clicking in the app (R-35).
- All conversation text on screen is sample text and says so (`mockup · ข้อความตัวอย่าง`). The seconds in the timers are sample values too; "first answer after 7.7 s / 2.4 s" are the S3 numbers from this Mac.
- antislop mode: **during** (session choice: the owner asked for antislop on this design, relayed by the Engineering Lead).

## Chosen: 1 เธรด (round 2)

The build spec is [`spec.md`](spec.md); this section records where each part came from. The contrast table and Delivery Gate below also keep the Transcript rows from the same round, for the record.

States, keys and error copy are fixed in [`spec.md`](spec.md), which replaces the round 1 shared-behaviour notes further down. They differ in layout and density. Neither uses a visual theme or metaphor.

### 1 เธรด (Thread)

**Design Read:** Reading this as: a personal desktop chat with Codex for one owner, in the familiar layout of consumer chat apps but quieter and Thai-first, dial **ENERGY 1 / RHYTHM 1 / MOTION 1**.

| Part | From | What we changed |
|---|---|---|
| Your message as a soft block on the right, Codex's answer as plain text in a centered 680 px column | ChatGPT, Claude (memory, unverified) | no avatars, no names on screen (screen readers hear "คุณ:" / "Codex:"); Thai line height 1.75 |
| Stop takes Send's place inside the text box | ChatGPT, Claude (memory); Copilot changes Send while running | an ink square; the key is in its name and tooltip ("หยุด (Esc)") |
| Esc stops | Claude desktop docs | Esc also works when focus is outside the text box |
| Enter sends, Shift+Enter new line, shown under the text | Raycast | the hint changes to "Esc หยุด" while Codex works |
| Working line "กำลังรอคำตอบ · 3 วิ" in place of the answer | Warp "Thought for …", Copilot elapsed time | plain text, no spinner or sparkle |
| A dot at the end of the growing answer | ChatGPT (memory) | static, ink colored, no pulse |
| Error: one sentence plus one button, inside the turn | Claude error messages, Raycast retry info | our own Thai copy per S3 `kind`; never Codex's text |

- **Color:** paper white `#fafaf8`, ink `#1d1e1c`, your blocks `#ecece7`. One accent, deep green `#1f5c48`, used only for Send and the focus ring: "you can act here". Error red `#b42318` is used only for the error icon.
- **Type:** IBM Plex Sans Thai Looped (Regular 125 KB, SemiBold 125 KB, OFL). Looped Thai is the most familiar reading form for Thai users, and it is clear at 13 to 16 px.
- **Radius:** 14 px only on your message and the text box (the two things you wrote or will write); buttons 10 px; error box 10 px.
- Full stream screen: `s4-v2-thread-stream.png`.

### Round 2 contrast (WCAG AA, measured with `contrast-check.py`)

| Direction | Pair | Ratio |
|---|---|---|
| Thread | ink on background / on your block | 16.02 / 14.12 |
| Thread | secondary text on background / white text box / your block | 6.18 / 6.46 / 5.45 |
| Thread | white on Send (green) | 7.83 |
| Thread | white on Stop (ink) | 16.74 |
| Thread | error red icon on white | 6.57 |
| Thread | text box border on white / on background (non-text) | 3.40 / 3.25 |
| Thread | focus ring green on white / background (non-text) | 7.83 / 7.49 |
| Transcript | ink on background / prompt block / status bar | 13.90 / 12.04 / 12.69 |
| Transcript | secondary text on background / block / bar | 6.89 / 5.97 / 6.29 |
| Transcript | green status text on bar / stream block on background | 8.08 / 8.85 |
| Transcript | dark text on Send (green) / on Stop (ink) | 8.73 / 13.90 |
| Transcript | error red on background | 7.70 |
| Transcript | text box border on background / on bar (non-text) | 3.81 / 3.48 |

- **Decorative, not measured as controls:** your message block against the background (1.13 Thread; 1.15 Transcript). These blocks are not controls. They are also told apart by alignment or the "คุณ" label, and screen readers hear "คุณ:".

### Round 2 Delivery Gate (antislop)

**Block 1, Hard Gate: every answer is no**
- R-02 PASS: no U+2014 in either mockup or in this README.
- R-03 PASS: both reflow at 420 px (`s4-v2-*-narrow.png`). Nothing overflows, and every control is at least 44 px.
- R-17 / R-36 PASS: the only numbers are the S3 measurements and the sample seconds, which are labelled.
- R-18 / R-28 PASS: no testimonials or FAQ.
- R-23 PASS: no logo or avatars; the app name is text.
- R-24 PASS: no navigation.
- R-25 PASS: every text pair is at least 4.5:1 (lowest 5.45).
- R-26 PASS: Send → waiting; Stop and Esc → stopped; Enter with text → waiting; the error actions → starting or waiting; Send is disabled while the box is empty.
- R-27 PASS: starting, empty, waiting, stream, stopped, and 4 errors in each direction.
- R-32 PASS: everything is native and in visual order. Thread shows its focus ring on the whole text box (`:focus-within`) because the textarea's own outline is off. Transcript uses a 2 px ink outline. Esc stops.
- R-33 / R-34 PASS: written directly; one theme each, no toggle.
- R-35 PASS (static): checked by code reading plus headless renders of every state. The controls and where they lead are the ones listed under R-26.
- R-37 PASS: Design Read and dials declared. The owner's direction ("adapt what others do") and the research are the source.
- R-38 PASS: sample text labelled on every screen.
- R-39 PASS:
  - Controls show `cursor: pointer`, including `label[for]`; disabled controls show `not-allowed`.
  - Visible label "ถึง Codex" on the text box.
  - Thread's icon-only Send and Stop have `aria-label` and a tooltip, with `aria-hidden` icons.
  - Hover, active, and disabled states differ by more than color (disabled Send becomes an outline).
  - `lang`, unique `<title>`, `header`/`main`/`footer`, one `h1`.
  - `role="status"` on the working text and `role="alert"` on errors.
  - Neither direction animates.
- R-40 PASS: no media, local fonts, no third-party scripts, no performance claims.

**Block 2, Purpose-Gate: every answer is no**
- R-01: no gradients or glow.
- R-04: icons only where text would crowd the box (Thread: arrow = send, square = stop, ! = error). No sparkle or robot.
- R-06: typefaces chosen with written reasons; no monospace.
- R-07 to R-14: none of these techniques is used. No grid, arrows on CTAs, badges, blur, shadows (Transcript's sticky prompt has a flat background mask, not a shadow), glow, or cards.
- R-19: no motion.
- R-22: no illustrations.

**Block 3, Liveliness: every answer is yes**
- Dials declared: both 1/1/1. These are deliberately calm working screens, and the owner asked for proven, plain patterns.
- One focal point: the newest answer, or the error when there is one.
- Whitespace sets the turns apart: Thread uses the gap between turns, Transcript the prompt blocks.
- One accent each: green for "you can act" (Thread), green for "Codex is working" (Transcript).
- Identity motif:
  - Thread: Thai-first type and the green Send.
  - Transcript: the status line with key names, and the pinned prompt.

**Block 4, Craftsmanship: every answer is no**
- C-1 to C-5 pass: every part is traced to a source app or an S3 need; no dead controls; all states covered; nothing invented.
- R-05: the layouts are taken from real apps on purpose, which is what the owner asked for this round.
- R-11: radius is used in two sizes, with reasons.
- R-15 / R-16: action labels say what they do; no buzzwords.
- R-21: Thread is light and Transcript dark, each with a reason.
- R-29: 2 core colors and 1 accent each, plus error red.
- R-30: Thread is close to ChatGPT and Claude in layout by the owner's request ("look at others and adapt"). It differs in having no avatars, no model picker, the green accent, and Thai-first type. If it reads too much like them, Transcript is the less familiar option.
- R-31: reasons are written above.

## ไม่ได้เลือก (not chosen, kept as history)

The owner chose 1 เธรด. The directions below were not chosen. They are kept, not deleted, so the reasons stay traceable.

### Round 2, direction 2: ทรานสคริปต์ (not chosen)


**Design Read:** Reading this as: the same chat set out like a developer tool's transcript, for an owner who already lives in terminals and editors, in a dense left-aligned layout with a status line, dial **ENERGY 1 / RHYTHM 1 / MOTION 1**.

| Part | From | What we changed |
|---|---|---|
| Left-aligned transcript; your prompt as a full-width block, the answer streams below it | Warp ("streams into the transcript below your prompt"), Zed (memory for layout) | labelled "คุณ" and "Codex" in small text; 760 px max line length |
| Your prompt sticks to the top while you scroll its answer | Copilot "sticky prompts" | only the current turn's prompt sticks |
| One status line above the text box: state, seconds, and the keys that work now | Codex CLI footer ("? for shortcuts"), Warp "Thought for …" | Thai words; green only while Codex works |
| Key names on the buttons ("ส่ง Enter", "หยุด Esc") | Raycast shortcut hints | hidden at narrow widths, where the button text is enough |
| Errors inline, one sentence plus one button | Claude error messages | red outline box inside the turn |

- **Color:** graphite `#1b1c1f` / blocks `#26282c`, ink `#e9e8e4`. One accent, green `#86c9a5`, meaning "Codex is working now" (status word, stream block, and Send when ready). Error red `#ff8f80`.
- **Why dark:** it is meant to sit beside terminals and editors, which the owner runs dark. It flips to light easily (no texture or effect depends on dark), and that can be decided in the spec.
- **Type:** Anuphan (variable, 232 KB, OFL). Plain, loopless Thai that stays even at a dense 15 px.
- Full stream screen: `s4-v2-transcript-stream.png`.

### Round 1: A สลิป, B หน้าปัด, C ขอบหน้า (turned down)


#### What every direction does the same way

These come from S3 and the S4 scope, so they are not part of the choice.

| Screen state | When (S3 command or event) | What the screen shows |
|---|---|---|
| starting | app opened, `chat_start` running | "กำลังเปิด Codex"; text box disabled with the reason |
| empty | `chat_start` done, no messages | what Codex can and cannot do here (answers only, cannot run commands or edit files), that the chat is not saved, and that the first answer is slower |
| waiting | `chat_send` called, no `chat://piece` yet | your message, a working state with elapsed seconds, Stop in place of Send |
| stream | `chat://piece` events arriving | the answer grows at a marker (where the next piece lands); Stop stays |
| stopped | `chat_stop` | partial answer kept, marked "หยุดตรงนี้", Send is back; the conversation continues |
| error | `chat://error` or a failed `chat_start` | our own words for each typed kind, never Codex's text (table below) |

- **Keys:** Enter sends, Shift+Enter is a new line, Escape stops while Codex is working. Enter is ignored while composing Thai or other IME text (`isComposing`).
- **One turn at a time:** while working, Send becomes Stop, so the screen never calls `chat_send` during a turn and the `busy` error should not appear. In A and B you can type the next message while you wait, then send it once the turn ends. C hides the text box while Codex answers (see C).
- **Errors** (copy in Thai, same in all three):

| `kind` | Where it appears | Title | Next step offered (real action) |
|---|---|---|---|
| `not_installed` | instead of the empty screen; text box disabled | ไม่พบ Codex ในเครื่องนี้ | ลองเปิด Codex อีกครั้ง → `chat_start` |
| `not_signed_in` | same | Codex ยังไม่ได้ลงชื่อเข้าใช้ (shows `codex login`) | ลองเปิด Codex อีกครั้ง → `chat_start` |
| `process_died` | in the turn, after any partial text | Codex ปิดตัวไปก่อนตอบเสร็จ; says the new Codex will not remember this chat | เปิด Codex ใหม่ → `chat_close` + `chat_start` |
| `timeout` | in the turn | Codex ไม่ตอบภายใน 2 นาที (`DEFAULT_TIMEOUT` is 120 s) | ส่งข้อความเดิมอีกครั้ง → `chat_send` with the same text |

For Dev, not drawn: S3 also has `text_too_long`, `wrong_version`, `turn_failed`, `rpc`, `protocol`, `unsafe`, `closed`. The spec will give each one a line of copy. Until then they fall back to one generic message ("Codex ตอบกลับมาในแบบที่แอปไม่รู้จัก ลองส่งอีกครั้ง"), never the raw text.

- **Left out on purpose (S4 scope):** saved chats, several conversations, settings, themes, approving commands. No space is drawn for them. Each direction ships one theme and says why (R-21); a light/dark toggle is a later story.
- **No logo:** the app name is set as text. There is no icon or mark until the owner asks for one (R-23).

#### Direction A: สลิป (Slip)

**Design Read:** Reading this as: a personal desktop chat with one coding model, for one owner who reads answers while working, in a printed-slip style (one paper roll, a printer at the bottom), dial **ENERGY 2 / RHYTHM 2 / MOTION 1**.

- **Motif:** the conversation is one paper roll that comes out of the "printer" (the dark composer bar). Turns are split by a **perforation** (dashed line with punched notches). A stopped answer is **torn off** with a zigzag edge. Errors are **stamped** onto the slip in red.
- **Color:** warm desk `#e4e0d6`, slip `#fbf9f4`, ink `#1f1d1a`, printer `#2a2825`. One accent, stamp red `#b3261e`, used only for Stop, the torn-off note, and error stamps (moments when the turn did not finish normally).
- **Type:** Bai Jamjuree (Regular 82 KB, SemiBold 82 KB, OFL). Its squared, label-like Thai looks like printed tickets, which is the motif.
- **Working state:** three square "print head" ticks step once a second while waiting, then a solid ink block marks where the next piece will print.
- Screens: `s4-a-*.png`.

#### Direction B: หน้าปัด (Panel)

**Design Read:** Reading this as: the same chat seen as an instrument, for an owner who wants to know what Codex is doing and for how long, in a dark panel style with one dot-matrix readout, dial **ENERGY 2 / RHYTHM 1 / MOTION 2**.

- **Motif:** a **dot-matrix readout** at the top right shows the state in words and the seconds of the current turn (00:03 while waiting, 00:11 when stopped, 02:00 on timeout). The 7.7 s first wait is the slowest moment in S3, so the timer answers "is it still working?" without a spinner. Each Codex answer has its **time to first piece** in the left gutter.
- **Color:** graphite `#17181a` / panel `#212327`, ink `#ecebe6`. One accent, amber `#f2a93b`, means **"Codex is working right now"**: readout digits, the stream marker, and the Stop button. It is gone when idle. Error red `#ff8f80` is the status color for errors only.
- **Why dark:** it is a tool that sits next to terminals and code editors, and the readout needs a dark field to read as lit dots. A light theme is possible later (R-21).
- **Type:** Anuphan (variable, 232 KB, OFL). Its plain, open Thai with no loops reads well at small gutter sizes. The digits are SVG dots, so no extra font is needed.
- **Motion:** a dot ring inside Stop steps once every 125 ms while a turn runs. It stops with the turn (Stop is its pause control) and is static under reduced motion.
- Screens: `s4-b-*.png`.

#### Direction C: ขอบหน้า (Margin)

**Design Read:** Reading this as: the chat as a page to read, for an owner who mostly reads long answers, in an editorial style with a margin column for notes, dial **ENERGY 1 / RHYTHM 2 / MOTION 1**.

- **Motif:** the page has a **margin**. Who spoke and every note about the turn (หยุดตรงนี้, ไม่สำเร็จ) sit in the margin next to the line they refer to, like an editor's pencil notes. The answer gets a 58-character reading column.
- **The text box slides away while Codex answers.** It shrinks to one line ("Codex กำลังตอบ · 9 วิ · กด Esc เพื่อหยุด" + Stop), so the answer gets the room. It comes back when the turn ends. The trade-off: you cannot type the next message while you wait.
- **Color:** paper `#f7f5f0`, ink `#22201d`. One accent, pencil red `#b3361f`, used for the stream marker (a thin pen line), margin notes, and Stop.
- **Type:** Trirong for Codex's answers (Regular 198 KB, SemiBold 185 KB, OFL): a Thai serif for long reading that separates Codex's words from yours. IBM Plex Sans Thai Looped for your messages and the interface (Regular 125 KB, SemiBold 125 KB, OFL): looped Thai, clear at 13 to 16 px.
- Screens: `s4-c-*.png`.

#### Where the ideas come from (memorabl.es/explore/interface)

We took one idea from each item, wrote our own version, and copied no artwork, code, or layout. Each row is also logged in `docs/ideas.md`.

| Item on memorabl.es | What it is | What we take | What we change | Used in |
|---|---|---|---|---|
| Tear-off Ticket (Lorenzo Cabra) | drag a boarding-pass stub to rip it along the perforation | perforation as a boundary between parts | perforation separates chat turns; no drag, no tearing animation | A |
| Crumpled Receipt (Lorenzo Cabra) | a receipt crumples into a ball | the chat as one paper receipt | a still paper roll; a stopped answer gets a torn edge instead | A |
| Stack Overflow Thinking Indicator (Koto) | quiet chip with stepping dots | stepping, not spinning, while waiting | three square ticks, then a print-head block once text arrives | A |
| Timer Widget (Sasha Birukoff) | dot-matrix pill counting seconds | a dot-matrix seconds counter | counts the current turn's seconds; no pulsing red dot | B |
| Dot Matrix Weather App (BThree) | dot-matrix chart and numerals | dot-matrix numerals as the one display element | only the readout uses dots; everything else is plain type | B |
| Pixel Dot Analysing Button (uixamjad) | dot-matrix ring sweeping inside a loading button | a dot ring inside the button while busy | it sits in Stop, steps instead of glitching, and stops with the turn | B |
| Slide Away Input (Eduard Wieandt) | an AI chat input that swipes away to leave room for reading | the text box gets out of the way while reading | shrinks to one status line with Stop instead of leaving the screen; desktop, not iPhone | C |
| Editorial Design (category) | editorial page layouts | a margin column beside a reading column | the margin holds speaker names and turn notes | C |
| Agentic Toasts (Phil Pitus) | toast cards for a coding agent with Retry and live status | every error offers its one next action | the error stays inside the turn it belongs to (no toasts that disappear), one action each | all |

Not taken: glowing orbs, liquid glass, and particle "thinking" visuals (Generative UI, Siri Glow, Usage Limit Drain). They are the generic AI-chat look the owner rejected.

#### Contrast (WCAG AA, measured with `contrast-check.py`)

Text needs 4.5:1, and non-text parts of controls need 3:1.

| Direction | Pair | Ratio |
|---|---|---|
| A | ink on slip / on desk | 15.98 / 12.76 |
| A | secondary text on slip / on desk | 6.81 / 5.44 |
| A | stamp red text on slip / on desk | 6.21 / 4.96 |
| A | white on Stop (stamp red) | 6.54 |
| A | label, hint and disabled Send text on printer bar | 8.39 |
| A | slip-colored text box and Send on printer bar | 13.97 |
| A | disabled Send outline on printer bar (non-text) | 3.75 |
| A | placeholder on disabled text box | 4.80 |
| A | perforation on slip (non-text) | 3.52 |
| B | ink on background / on panel | 14.88 / 13.18 |
| B | secondary text on background / on panel | 7.37 / 6.53 |
| B | amber readout dots on panel / marker on background | 7.88 / 8.89 |
| B | dark text on Stop (amber) | 8.89 |
| B | error red on panel | 7.11 |
| B | text box border on background / on panel (non-text) | 3.97 / 3.52 |
| C | ink on paper | 14.91 |
| C | secondary text on paper / on white text box | 6.28 / 6.84 |
| C | pencil red notes on paper | 5.56 |
| C | white on Stop (pencil red) | 6.06 |
| C | text box border on paper / on white (non-text) | 3.36 / 3.66 |
| C | placeholder on disabled text box | 5.54 |

- **Decorative, not measured as controls:** B's unlit readout dots (1.29) are the unlit background of the display, and B's thin rules between turns (1.61) are separators. The lit dots and the gutter labels carry the meaning. 
- **A's Stop against the printer bar** is 2.25. The button is identified by its white label (6.54:1), so WCAG 1.4.11 is met. If the owner picks A, the spec will add a light edge anyway.
- **Focus ring:** ink on light surfaces (15.98 / 14.91), and light ink on dark ones (13.97 for A's bar; 13.18 or more for B).

#### Delivery Gate (antislop), all three directions

**Block 1, Hard Gate: every answer is no**
- R-02 PASS: no em dash in any mockup text or in this README outside rule names (searched for U+2014: 0 in `a-slip`, `b-panel`, `c-margin`, `shared.js`, `sheet.html`).
- R-03 PASS: every direction reflows at 420 px (`s4-*-narrow.png`). The margin or gutter folds into a line above the text, nothing overflows, and every button is at least 44 px tall.
- R-17 / R-36 PASS: the only numbers are the S3 measurements (7.7 s, 2.4 s, 120 s timeout) and the sample timer seconds, which are labelled as sample.
- R-18 PASS: no testimonials.
- R-23 PASS: no logo or avatar; the app name is text, and speakers are the words "คุณ" and "Codex".
- R-24 PASS: no navigation. The S4 scope is one window.
- R-25 PASS: every text pair is at least 4.5:1 (table above; lowest 4.80).
- R-26 PASS: every control has a behavior in the mockup. Send goes to waiting, Stop to stopped, retry actions to starting or waiting, Enter sends, Escape stops, and Send stays disabled while the box is empty.
- R-27 PASS: starting (loading), empty, waiting, stream, stopped, and 4 error screens per direction.
- R-28 PASS: no FAQ.
- R-32 PASS: the text box, Send, Stop, and error actions are native elements in visual order; focus ring is `:focus-visible` with 2 px outline at 13:1 or more; Escape stops.
- R-33 PASS: no patch scripts; each mockup is written directly.
- R-34 PASS: one theme per direction, no toggle (themes are out of S4 scope).
- R-35 PASS (static): not an app, so it was checked by code reading plus rendering every state headless. Send → `?state=waiting`; Stop → `?state=stopped`; Escape in waiting or stream → stopped; Enter with text → waiting; Shift+Enter → new line (default); error actions → `starting` (not_installed, not_signed_in, process_died) or `waiting` (timeout); B's dot ring only runs while working.
- R-37 PASS: Design Read and dials are declared for each direction. The owner's brief ("not like a generic AI chat", liked the strong identity of Nib) is the direction.
- R-38 PASS: sample text is labelled on every screen.
- R-39 PASS: `button` and `label[for]` show `cursor: pointer` and disabled controls show `not-allowed`; the text box has a visible label (A, B: "ข้อความถึง Codex", C: "ถึง Codex" in the margin); hover, active, and disabled states differ by more than color (disabled Send turns into an outline); icons are `aria-hidden` next to text; `lang="th"`, unique `<title>`, `header`/`main`/`footer`, one `h1`; states use `role="status"` and errors `role="alert"`; motion stops under reduced motion, and B's ring stops when the turn ends.
- R-40 PASS: no images or iframes in the mockups; fonts are local files; no third-party scripts; no performance numbers were claimed.

**Block 2, Purpose-Gate: every answer is no**
- R-01: no gradients or glow. R-04: icons are only the stop square (A, C) and the dot ring (B); both mean "stop/working". No sparkle, robot, or orb. R-06: each typeface has a written reason; no monospace (B's digits are drawn dots, not a mono font). R-07: no background grid; B's dot field is the readout itself. R-08: no arrows. R-09: no badges. R-10: no blur. R-12: no shadows. R-13: no glow. R-14: no cards; A's slip is one surface for the whole chat. R-19: A steps once a second only while waiting, B's ring only while working, C has no animation; all match the dials. R-22: no illustrations.

**Block 3, Liveliness: every answer is yes**
- Dials declared: A 2/2/1, B 2/1/2, C 1/2/1, and each mockup matches them (C has no motion; B moves only in the readout and Stop).
- One focal point: the newest answer in every working state. The empty screen leads with its title, and in error states the error is the focus.
- One accent per direction, used only at the moment it names (A: did not finish normally; B: working now; C: pencil note).
- Identity motif: A perforation, tear, and stamp; B dot-matrix readout and timing gutter; C margin notes and sliding text box.

**Block 4, Craftsmanship: every answer is no**
- C-1 to C-5: every decision has a reason above; no dead control; every element maps to an S3 state; all states, 420 px and keyboard use are covered; nothing is invented.
- R-05: not a chat template. There are no bubbles or avatars, and the left/right split is replaced by roll, ledger, or margin. R-11: square corners on purpose (paper, instrument, page); no pills. R-15: actions say what they do (ลองเปิด Codex อีกครั้ง, ส่งข้อความเดิมอีกครั้ง, เปิด Codex ใหม่). R-16: no buzzwords. R-20: swap the name and each one still reads as its own object. R-21: themes are chosen with a reason. R-29: each has 2 core colors, 1 accent, and an error color in B only. R-30: not a ChatGPT, Claude, or OpenBot clone (no centered bubbles, sidebar, or purple). R-31: reasons are written above.

## Decision
2026-12-02: the owner chose "1 เธรด", without mixing (`docs/decisions.md`).
