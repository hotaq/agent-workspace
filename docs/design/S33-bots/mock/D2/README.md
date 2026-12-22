# S33 Bots, direction D2 (mock)

Round 2 of D, from the owner's review. Mock only, sample data, no app code. Open `index.html?v=<view>`; shots are in `~/OpenBot/Shared/thoth-qa/bots/mock-D2-<view>-{1200,420}.png`.

| View | Shows |
|---|---|
| `main` | Pins row, folders, unread rows in bold, a working bot (Research) and a needs-you bot (Bug triage), focus ring on a row |
| `menu` | A row's ⋯ menu with 3 pins already: "Pin to top" is off and says why; "Move to folder" open |
| `nopins` | No pins, so there is no top row. A row's menu offers "Pin to top" |
| `pin1` | The result: one pinned bot on top |
| `unpin` | A pinned bot's menu (right-click or long-press): "Unpin" |
| `foldermenu`, `rename`, `delfolder` | A folder's ⋯ menu, rename in place, delete asks first |
| `drag` | Dragging Trip planner onto Study: the source row fades, the lifted row follows the pointer, the folder lights up and says "Move to Study" |
| `unread`, `unread0` | The Unread tab with bots, and empty |
| `anim` | Avatar states; also `mock-D2-anim.mp4`, `.gif` and `-frame1..3.png` |

## Decisions

- **Avatars:** the Pylon mascot (the ibis in the gate's door, from `docs/design/brand/thoth-pylon/mascot-*.svg`). The gate takes the bot colour. Colour 8 is the brand sand, which Default uses so it looks like the app icon. Brand colours appear only inside avatars, an exception the owner allowed; the rest of the UI keeps its tokens. Colour is the only difference between bots, because the name and tag always sit next to the avatar.
- **Motion:** CSS only, using transform and opacity.
  - Idle: a blink every 7 s, staggered per bot.
  - Hover or focus: one hop, 0.45 s.
  - Working: the head nods and a glow breathes, 1.8 s.
  - Needs you: a blue door frame, still.
  - Unread: a badge, still.
  - With `prefers-reduced-motion`, nothing moves and working keeps a still glow.
- **More than 3 pins: a limit, not scrolling.** With 3 pinned, "Pin to top" is off and says "3 of 3 pinned. Unpin one first." Why:
  - The top row stays one glance.
  - A sideways-scrolling row hides pins.
  - On touch, a sideways scroll fights the list's own scroll and swipes.
  - Three tiles fit at 420.
- **Menus:**
  - Rows and folders get a ⋯ button that shows on hover, on focus, or while its menu is open. Right-click, long-press on touch, or the menu key open the same menu.
  - Pins have no ⋯ because the tile is too narrow and the button would cover the avatar. Pins use right-click, long-press or the menu key. Bot settings also keeps the "Pin to the top" switch.
- **Folders:**
  - "New folder" is a single quiet row at the end of the list.
  - "Move to folder" in the menu is the keyboard and touch fallback for drag, and it includes "New folder…".
  - Deleting a folder moves its bots to Unassigned and deletes no bot or chat.
- **Unread tab:** a flat list of the bots with unread replies, with no pins or folders. The tab count is the number of bots.
