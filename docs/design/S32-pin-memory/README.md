# S32 Pin a memory: direction C (owner pick, 2026-12-21)

The owner picked C from three directions:
- A: a pin icon button beside ✎ ×, rows stay in place.
- B: a pin button, with pinned rows in a group at the top.
- C: one ⋯ row menu.

Only C is kept here.

This is static HTML built from `web/src/styles/tokens.css` and `app.css`. `mock/pin.css` holds the new rules only, and the data is sample data only.
Open `mock/index.html?s=normal|hover|focus|pinned|limit|confirm|tagged`. The shots are in `shots/C-{s}-{1200|420}.png`, and all of them are mock.

## What C looks like
- **One ⋯ button per row** replaces ✎ ×. It shows on hover, and always at ≤ 560 px or on touch, the same as ✎ × today.
  - It opens the app's own menu (`.menu` / `.mi`) with three items: "Pin to every new chat" (or "Unpin" on a pinned row), "Edit" and "Delete".
- **A pinned row stays in place.** Its source line starts with a small filled pin and "Pinned ·".
- **The count goes in the meter row:** "N of 5 pinned". The meter row shows nothing about pins at 0.
- **When 5 pins are reached:**
  - The menu item "Pin to every new chat" is disabled.
  - The reason sits above it: "5 pinned here. Unpin one to pin another."
  - The meter row says "5 of 5 pinned. Unpin one to pin another."
- **The lead sentence gains a line:** "Pin one to put it in every new chat."
- **The footer line becomes:** "Edits, deletions and pins reach new chats only. Open chats keep what they started with."

## Pinning a "from file or web" memory (Security, T-P11)
- Pinning one asks first, in the row, like the model memory's Delete confirm.
- The row shows the full text and the tag, then this line:
  "Pin this? New chats in demo-app will read it first and count as having read outside content, so what they save is tagged too."
- Cancel has focus, and Esc cancels. Pin is the second button.
- Pinning an untagged memory asks nothing.
- Pin and Keep as mine are always two separate steps.
- A pinned tagged memory keeps its tag and stays in the "May come from file or web content" section.

## Checks on every shot (WebKit, 1200 and 420 px)
- No horizontal overflow.
- The ⋯ button is drawn at 28 px with a 32 px target (`.mem .note .ib::after`). With one button per row, it can get a 44 px touch target.
- Focus in the menu shows as the `--sel` fill, and elsewhere as the ring.
- The ⋯ button has `aria-label`, `aria-haspopup="menu"` and `aria-expanded`.
