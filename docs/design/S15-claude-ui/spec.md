# S15 PR 4b-2: Claude text chats, screen spec

Engineering Lead, 2026-12-06. Fixed rules (not open here):
- v1 is Claude **text chats only**: no folder, no tools, no permission cards.
- **Streaming** text, yes. There is no context data, so **no context ring** in Claude chats and no number of any kind.
- If the Claude process ends, its context is gone: the chat must say to start a new one.
  - **Stop** keeps the context. If Stop isn't confirmed within **5 s**, the process is ended and the context is gone.
- A chat idle for **15 minutes** is closed. At most **3** Claude chats run at once.
- Login is the CLI's own, one per account. The app can only ask "signed in or not".
- The model picker (S14) gets a **"Codex" and a "Claude" group** in the same list. No new control.
- Brand colours stay on the header icon and name, and the S14 slider thumb. The UI uses `--accent` and the app fonts.

Mock: `mock/claude.html?s=<state>` on the real `tokens.css` + `app.css`. `mock/claude.css` adds two rules, tokens only. Sample model names, titles and text only.

The open choices for the owner (with a recommendation) are in `README.md`. This spec is written for the recommended ones: **login A, list label B, switching engine A**.

| State (`?s=`) | 1200 px | 420 px |
|---|---|---|
| Picker, signed in, new chat (`menu-in`) | `shots/menu-in-1200.png` | `shots/menu-in-420.png` |
| Picker, not signed in (`menu-out`) | `shots/menu-out-1200.png` | `shots/menu-out-420.png` |
| Picker, downloading (`menu-dl`) | `shots/menu-dl-1200.png` | `shots/menu-dl-420.png` |
| Picker, download failed (`menu-dlfail`) | `shots/menu-dlfail-1200.png` | `shots/menu-dlfail-420.png` |
| Picker in a Codex chat with messages (`menu-chat`) | `shots/menu-chat-1200.png` | `shots/menu-chat-420.png` |
| Sign in (`signin-a`), waiting (`signin-wait`) | `shots/signin-a-1200.png`, `shots/signin-wait-1200.png` | `shots/signin-a-420.png`, `shots/signin-wait-420.png` |
| Context lost (`lost`) | `shots/lost-1200.png` | `shots/lost-420.png` |
| Stop not confirmed (`stopfail`) | `shots/stopfail-1200.png` | `shots/stopfail-420.png` |
| 3 open (`full`) | `shots/full-1200.png` | `shots/full-420.png` |
| Closed after 15 min (`idle`) | `shots/idle-1200.png` | `shots/idle-420.png` |
| Chat list with the label (`list-b`) | `shots/list-b-1200.png` | (the list is a drawer; same rows) |

## 1. The picker's Claude group

The S14 menu, unchanged, with group headings (`.menu-label`) in this order: "Model · from the next message", **"Codex"**, its rows, **"Claude"**, its rows or its one state row, then the line and Thinking.
- The group heading is not focusable. Arrow keys skip it.
- The Thinking slider follows the **checked** model, whichever group it's in. If a Claude model reports no efforts, hide Thinking (S14 rule).
- The picker button reads the same: "{model} · {Effort}". Nothing in the button says the engine. The header status does ("Claude · Ready").

The Claude group shows **one** of these:

| Claude is | The group shows | On click |
|---|---|---|
| **Signed in** | one `.mi.two` `menuitemradio` row per Claude model, as Codex's rows (name, then its description if the list gives one) | picks it (S14 rules) |
| **Not signed in** (or not downloaded yet) | one `.mi.two` `menuitem`: "Sign in to use Claude…", small: "Uses your own Claude account" | closes the menu and opens a new chat showing the sign-in card (§2). If Claude isn't downloaded yet, the download starts first |
| **Downloading** | one disabled `.mi.two`: "Downloading Claude…", small: "Sign-in comes next. You can keep using Codex." | nothing (`disabled`, still read by the screen reader) |
| **Download failed** | one `.mi.two.bad` `menuitem`: "Couldn’t download Claude", small: "Check the connection, then click to try again" (no key on the right: at 420 px it wrapped) | starts the download again; the row becomes "Downloading Claude…" |
| **Status unknown** (the check hasn't answered) | no Claude group at all | — |

- **No progress number.** The download size and progress aren't known to the screen; "Downloading…" with no percent is honest. Don't add a bar.
- The download ends with the SHA-256 check (PR 3). A failed check counts as **Download failed**, with the same words. Never show the raw error.
- After a download, if signed in already (an account that signed in before), go straight to the model rows.
- If the status check itself fails, treat it as **Not signed in**. The sign-in card's own check will say more.

### Switching engine in a chat that has messages

A Codex thread can't go on in Claude, or the other way round. So, in a chat that already has a message:
- The **other** engine's rows stay in the list with `.key` "New chat" on the right (`menu-chat`).
- Picking one opens a **new chat** on that model. The text in the box moves with you, and the old chat is left unchanged.
- In a **new, empty chat**, every row is a plain pick: the first message decides the engine.
- `aria-label` of such a row: "{model}, starts a new chat".

### Claude chats in the box and header

- **Box order:** text · picker · buttons. **No ring** (no context data). Don't keep a gap for it.
- **Header status:** "Claude · Starting / Ready / Working / Stopping", as Codex's. On an ended chat, "Claude · Ended" with the error mark (`data-phase="start_error"` look).
- **Placeholder:** "Ask Claude" (and "Ask Claude · Enter to add" while working, as Codex's).
- **Empty chat:** "Ask Claude anything" / "Claude replies with text only. It can’t run commands or read files on this Mac."
- **No folder row** in a Claude chat (no folders in v1).
- **Steer** shows only if Rust says the session supports it. The probe saw a queue, not a steer. Otherwise Enter while working queues (S7), and the Steer button isn't shown.

## 2. Not signed in: the sign-in card

Shown in the empty chat in place of "Ask Claude anything", in the app's `.err` card without the red icon and with an `--edge` border (`.err.calm`, it's a step, not a failure). The header status reads "Claude · Not signed in" with the grey mark:
- **Ready:** title "Sign in to Claude". Body: "Thoth uses your own Claude account. Sign in once in your browser." One button: **"Sign in with browser"** (`.act`).
- **Waiting** (after the click): body: "Finish signing in in your browser. This page updates by itself." The button turns to "Waiting for the browser…" (`aria-disabled="true"`, the existing waiting look), with a quiet **"Cancel"** beside it.
- **Done:** the card goes, and the empty chat says "Ask Claude anything". Focus goes to the text box. The picker now has the Claude rows.
- **Failed or cancelled:** back to Ready, with one line under the body in `--err`: "Sign-in didn’t finish. Try again." Not the CLI's own text.
- **The box** stays disabled with the placeholder "Sign in to Claude to send". No picker and no Send in the box until signed in. (You can still get back to a Codex model with ⌘N or the list.)
- **Focus:** on the card's button when the card shows.

What Rust must give (for Dev): run the pinned CLI's login for the account (it opens the browser), report done / failed / cancelled, and cancel it. The app keeps no key. If only the status check is possible in v1, the owner must pick login B in the README.

## 3. The four chat endings

All are fixed text from `copy/strings.ts`. **Never the raw error.** Each one comes after the last reply in the chat, in the existing `.err` card (red icon and line = error; no icon and an `--edge` line, `.err.calm`, = not an error). Everything already on screen stays.

| Case | Title | Body | Button |
|---|---|---|---|
| **Context lost** (the Claude process ended for any reason other than below) | Claude closed this chat | Claude no longer remembers it. Everything here stays for you to read. Start a new chat to keep going. | New chat |
| **Stop not confirmed in 5 s** | Claude didn’t stop in time | Thoth closed it, so Claude no longer remembers this chat. The partial reply is kept. Start a new chat to keep going. | New chat |
| **3 already open** (sending in a 4th) | 3 Claude chats are already open | Claude runs up to 3 chats at a time. One frees up after 15 minutes without use. Your message is still in the box. | — |
| **Closed after 15 min idle** (no icon, `role="status"`) | Closed after 15 minutes without use | Claude no longer remembers this chat. Everything here stays for you to read. Start a new chat to keep going. | New chat |

- **An ended chat** (lost, stop, idle): the box is disabled with the placeholder "Start a new chat to keep going". There's no picker and no Send.
  - **New chat** opens a new chat on the **same model and effort**. Any text in the old box moves with it, so nothing typed is lost. Focus goes to the new box.
- **Stop, the normal case:** while Stop waits (up to 5 s), show the existing "Stopping…" phase. If it's confirmed, show the usual "Stopped. The partial reply is kept." and the chat goes on.
- **3 open:** the message goes back into the box, unsent, and the chat stays usable. The card goes away the next time a send works. There's no "close another" button in v1 (see the README follow-up).
- **Idle close** happens in the background. The card is there when you come back to the chat. The chat list shows no error mark for it (nothing failed).
- **Reopening an ended chat from the list:** it opens read-only with the same card and disabled box. The chat isn't resumed in v1.
- **Screen reader:** the error cards are `role="alert"`. The idle card is `role="status"`, so coming back to a chat doesn't shout.

## 4. The engine label in the chat list

Recommended **B**: Claude chats show the quiet word **"Claude"** at the row's end (`.row .end`, `--ink-2`). Codex chats show nothing (they're the default and the most).
- It uses the same end slot as Working / Done / Failed. **A state wins:** while a Claude chat works, the row shows "Working", not "Claude".
- Like the state, it hides on hover and on the open row, where the ⋯ sits. The header status names the engine of the open chat.
- The row's `aria-label` ends with ", Claude" for Claude chats.
- The engine comes from the chat index (#117: chat id → engine), so no new data.

## Copy (add to `copy/strings.ts`, English as the app)

- `"Codex"`, `"Claude"` (group headings and the status prefix)
- `"Sign in to use Claude…"` / `"Uses your own Claude account"`
- `"Downloading Claude…"` / `"Sign-in comes next. You can keep using Codex."`
- `"Couldn’t download Claude"` / `"Check the connection, then click to try again"`
- `"New chat"` (row key) and `"{model}, starts a new chat"`
- `"Ask Claude"`, `"Ask Claude anything"`, `"Claude replies with text only. It can’t run commands or read files on this Mac."`
- `"Sign in to Claude"`, `"Thoth uses your own Claude account. Sign in once in your browser."`, `"Sign in with browser"`, `"Finish signing in in your browser. This page updates by itself."`, `"Waiting for the browser…"`, `"Cancel"`, `"Sign-in didn’t finish. Try again."`, `"Sign in to Claude to send"`
- The four endings in the table above, plus `"Start a new chat to keep going"` and status `"Ended"`

## Tests (for Dev)

- **Picker groups:** with Claude signed in, the menu has the headings "Codex" and "Claude" in that order, and Claude's rows are `menuitemradio`. Not signed in: one "Sign in to use Claude…" row. Downloading: one disabled row. Download failed: a row that retries. Status unknown: no Claude heading.
- **Switching engine:** in a Codex chat with a message, the Claude rows carry "New chat". Picking one opens a new chat on that model and moves the box text over. The old chat is unchanged. In an empty chat, both groups pick in place.
- **Claude box:** no `.ctx` element. No folder row. Steer is hidden unless the capability says otherwise.
- **Sign-in:** the button starts the login once (a second click while waiting does nothing). Cancel stops it. On done, the card goes and focus is in the box. A failure shows the fixed line.
- **Endings:** each of the four cases shows its fixed title and body and never the raw error text. Ended chats have a disabled box. New chat keeps model, effort and box text. The 3-open case puts the message back in the box.
- **Stop:** a confirmed Stop keeps the chat usable. With no confirmation at 5 s, the "didn’t stop in time" card shows.
- **List label:** Claude rows end in "Claude". A working Claude row shows "Working" instead. Codex rows have no label.
