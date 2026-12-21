# S32 Pin a memory: directions A, B, C (mock)

Static HTML built from `web/src/styles/tokens.css` and `app.css`, plus `mock/pin.css` for the new rules only. The data is sample data only.
Open `mock/index.html?d=A|B|C&s=normal|hover|focus|pinned|limit|confirm|tagged`. The shots are in `shots/{d}-{s}-{1200|420}.png`, all mock.

These rules are the same in every direction:
- Only the owner pins. A scope (All chats or a folder) holds at most 5 pins, counting your memories and the model's together.
- A pin reaches new chats only: "Edits, deletions and pins reach new chats only."
- The lead sentence gains one line: "Pin one to put it in every new chat."
- Pinning a memory tagged "from file or web" asks first, in the row, like the model memory's Delete confirm.
  - The row shows the full text and the tag.
  - It says what pinning means: "Pin this? New chats in demo-app will read it first and count as having read outside content, so what they save is tagged too."
  - Cancel has focus, and Esc cancels.
  - Pinning an untagged memory asks nothing.
- Pin and Keep as mine are always two separate steps. A pinned tagged memory keeps its tag and stays in the "May come from file or web content" section.

| | A: pin in place | B: pinned group on top | C: row menu |
|---|---|---|---|
| Control | A pin icon button beside ✎ × | A pin icon button beside ✎ × | ✎ × become one ⋯ menu: Pin to every new chat or Unpin, Edit, Delete |
| Pinned row | Stays in place, and its filled pin shows without hover | Moves to "Pinned · N of 5" at the top, with "Others · read when it helps" below | Stays in place, and its source line starts with a small pin and "Pinned ·" |
| Count | "N of 5 pinned" in the meter row | In the group header | "N of 5 pinned" in the meter row |
| 5 pins reached | Every other pin button is disabled, and the meter row says "5 of 5 pinned. Unpin one to pin another." | Every other pin button is disabled, and the header says "5 of 5 · Unpin one to pin another." | The menu item is disabled, with "5 pinned here. Unpin one to pin another." above it, and the meter row says the same |
| Buttons per row (hover, or ≤ 560 px / touch) | 3 (28 px drawn, 32 px target) | 3 | 1 |
| Touch | 3 buttons 36 px apart, so not 44 px each | Same as A | One ⋯ button can get a full 44 px target |

Checks on every shot (WebKit, 1200 and 420 px):
- No horizontal overflow.
- Icon buttons are 28 px drawn with a 32 px target (`.mem .note .ib::after`).
- Focus shows as a ring, or as the `--sel` fill in a menu.
- Buttons have an aria-label. The pin button is a toggle (`aria-pressed`).
