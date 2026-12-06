# S13 model + thinking picker: three directions (for the owner to pick)

Sample data only. The model names and their one-line notes are placeholders; the real list, and each model's efforts, come from Codex `model/list`. Built on the app's real `tokens.css` and `app.css` with the 28 px box buttons. The new parts are in `mock/pick.css`.

- `compare.png`: each direction with its menu open, at 1200 and 420 px.
- `shots/<A|B|C>-<closed|open>-<1200|420>.png`: each state.
- Live: `mock/pick.html?d=A|B|C&open=1`.

## The same in all three

- **One menu:** the model (a radio list, ✓ on the current one, one line under each), then "Thinking" with only the efforts that model supports. The selected effort is `--sel` with an `--accent` line.
- **Label:** "Model · from the next message". A change applies from the next turn, per chat. A new chat starts with the last pick.
- **Keys:** the menu works like the folder menu (arrows, Esc, Tab closes it).
- **Later providers (S14):** these can be a group label in the same list ("Codex", "Claude"); no new control is needed.

## A · a chip beside the folder chip (recommended)

- `⚙ gpt-5-codex · High ▾` sits in the row above the box, after `📁 demo-app` (and the MCP chip). The menu opens upward, like the folder menu.
- **Why:**
  - It sits beside what a chat runs with (the folder, the MCP servers), using the same chip and menu, so there is nothing new to learn.
  - It's in view where you type, and the box stays as it is.
- **Cost:** the row is a little longer. At 420 px it wraps under the folder chip when the folder name is long.

## B · in the chat header

- `gpt-5-codex · High ▾` sits in the header, before the status. At 420 px it shows only "High" to save room.
- **Why:** the box area stays clean.
- **Cost:**
  - It's far from where you type.
  - It competes with the chat name and the status, and at 420 px the model name is hidden.

## C · inside the text box

- A quiet `gpt-5-codex · High ▾` sits in the box before the context ring. At 420 px it shows only "High".
- **Why:** it's right where you send.
- **Cost:**
  - It takes room from the text, and the box now holds four things (text, picker, ring, button).
  - At 420 px the model name is hidden.

## Not drawn: a Settings page

The app has no Settings page yet, and a default buried there wouldn't show which model this chat uses. If the owner wants one later, it could hold "the model for new chats", while one of A/B/C stays the per-chat control.
