# S33 bot avatars: spec (direction C)

The owner picked direction C on 2026-12-22 (frame shape plus role badge, mock `mock/D3/?d=C` at
189d5026). It replaces the D2 avatars for S33 PR 8. Everything else from D2 stays: the ibis-in-the-door
mark, the 8 bot colours, colour 8 for Default, blink, hop and the working nod.

Reference: `mock/D3/d3.css` (C rules are the `.d3-C` ones), `mock/D2/d2.css` (mark and motion),
shots `~/OpenBot/Shared/thoth-qa/bots-avatar2/mock-C-*.png`. These are mocks; PR 8 needs real-app shots.

## 1. Which role a bot has

The bot keeps its one `role` text field (1 to 24 characters, from the story). No new stored field.

1. Trim the role and compare it, ignoring case, with the preset names below.
2. A match uses that preset. `General` uses the plain mark.
3. Anything else is a typed role: rounded square plus its first letter.
4. Default's role is `General`, so Default is the plain mark in sand (colour 8), like the app icon.

The Role field in bot settings is a combobox: the 7 presets, then "Other..." which lets the owner
type. Each option shows a 28 px avatar of this bot with that role, the name, and one line (see the
mock). Options are 44 px tall. Choosing saves like the other fields; the mark follows at once, in the
settings header, the list and the pin.

## 2. Mapping

| Role | Frame (clip-path on the mark) | Badge glyph (16 px grid, stroke) |
|---|---|---|
| General | `inset(0 round 24%)` (the app's rounded square) | none |
| Code | `polygon(29% 0, 71% 0, 100% 29%, 100% 71%, 71% 100%, 29% 100%, 0 71%, 0 29%)` | code brackets |
| Research | `circle(50%)` | magnifier |
| Writing | `inset(0 round 50% 50% 10% 10%)` | pen |
| Planning | `polygon(17% 0, 83% 0, 100% 100%, 0 100%)` | calendar |
| Data | `polygon(24% 0, 76% 0, 100% 50%, 76% 100%, 24% 100%, 0 50%)` | bars |
| Study | `inset(0 round 50% 8% 50% 8%)` | open book |
| Typed role | `inset(0 round 24%)` | first letter |

- Glyph paths are in `mock/D3/index.html` (`ROLES`). Draw them as our own inline SVG, stroke 2,
  round caps and joins, no icon library.
- First letter: the first grapheme (`Intl.Segmenter`, so a Thai letter keeps its marks), upper-cased
  for Latin. It is text, never HTML (story U1).

## 3. Sizes

| Place | Avatar | Badge |
|---|---|---|
| Sidebar row | 28 px | 13 px |
| Settings header (title line) | 36 px | 16 px |
| Chat header | 24 px | 13 px |
| Answer author in the chat | 40 px | 18 px |
| Pinned tile | 48 px | 21 px |
| Settings Look preview | 56 px | 25 px |
| Role options | 28 px | 13 px |

Badge size is `max(13px, avatar * 0.44)`. The glyph is 76% of the badge; the letter is
`badge * 0.62`, weight 700.

## 4. Badge

- Top right: `top: -3px; right: -4px`. Round, paper fill (`--paper`), glyph or letter in door
  colour (`--door`). The badge has no bot colour, so it reads the same on every colour.
- A 2 px ring in the colour of what is behind it, so the badge cuts cleanly from the frame:
  `--bg` in the list, `--sel` on the current row or pin, `--surface` in menus and cards.
- The badge sits outside the clip-path, so it stays whole on every shape.

## 5. With the unread count

- The unread count stays at the bottom right (as in D), the badge at the top right. They never
  overlap, at any size.
- The "needs you" state keeps its own place in the row (preview text), not on the avatar.

## 6. Motion

| State | What moves | Reduced motion |
|---|---|---|
| Idle | eyes blink about every 7 s, offset per bot | still |
| Hover or keyboard focus on the row or pin | one hop of the head, 450 ms | no hop |
| Working | head nods, 1.8 s; a glow breathes behind the mark | no nod; the glow stays, still, so the state still shows |

- The working glow takes the frame shape: same `clip-path`, `inset: -4px`, bot colour,
  opacity .25 to .75.
- The badge and the frame never move. Changing the role swaps them at once, no morph.
- Use `prefers-reduced-motion: reduce`. A CSS test checks it (story PR 8).

## 7. Access

- The avatar is decoration (`aria-hidden`): name and role tag are always written next to it.
  The role does not depend on colour or shape alone.
- Bot colours are only inside the mark, as in D2.

## 8. Change to the story (for the Lead)

`docs/stories/S33-bots.md`, "Avatars and motion": the line "Colour is the only look difference
besides name and role tag" no longer holds. Proposed text:

> The avatar is the Thoth ibis-in-the-door mark in the bot colour, with a frame shape and a role
> badge set by the role tag (`docs/design/S33-bots/avatars.md`). A typed role shows its first letter
> on the rounded square; General and Default show the plain mark. The role never depends on colour
> alone (name and tag are always shown).
