# S33 bot avatars, round 2: tell bots apart by role (mock)

Owner feedback on D2: the avatars differ only by colour, so two bots are hard to tell apart.
The owner's idea: keep the Thoth mark as the base, decorate it by role, and let the mark follow
when the role changes. Colour stays, as the second cue. Sample data only.

Open `index.html` in a browser. It reuses `../D2/d2.css` and adds `d3.css`.

| View | URL |
|---|---|
| Direction A, B or C: list and pinned tiles | `?d=A` / `?d=B` / `?d=C` |
| Settings header and Role picker | `?d=C&v=settings` |
| Sheet: roles, before and after, states, no-colour strip | `?d=C&v=sheet` |
| A, B and C side by side, in colour and grayscale | `?v=compare` |

Shots (1200 and 420 wide): `~/OpenBot/Shared/thoth-qa/bots-avatar2/mock-<d>-<view>-<width>.png`.

## The three directions

- **A, role accessory.** The mark keeps the app's rounded square. A small paper badge at the top
  right holds the role glyph.
- **B, role frame.** The glyph is gone. The rounded square becomes a shape per role, so the outline
  alone tells the role, also in grayscale.
- **C, both.** Shape plus badge.

## Role mapping

| Role | A accessory | B frame |
|---|---|---|
| General (no role) | none, the plain mark | the app's rounded square |
| Code | code brackets | octagon |
| Research | magnifier | circle |
| Writing | pen | arch, the door's own top |
| Planning | calendar | pylon, narrow at the top |
| Data | bars | hexagon, points left and right |
| Study | open book | leaf, two round corners |
| Other (typed) | the role's first letter | the app's rounded square |

- Role is one field: the presets, or typed text through "Other...". It also shows as the tag in
  the list. Tools and models do not drive the mark.
- Change the role and the mark follows. Set it back to General and the mark is plain again.
- The unread count stays at the bottom right, so it never sits on the role badge.

## Pick: C (owner's choice, 2026-12-22)

The build spec is `../../avatars.md`. My reasons for proposing C:

- **A** is the owner's idea as said and keeps the app silhouette. At 28 px the glyph is small, but
  it still reads (see the no-colour strip).
- **B** reads best in grayscale, but runs out of distinct shapes after about seven. A typed role
  and General look the same.
- **C** reads at 28 px with no colour, and a typed role still differs from General by its letter.

## Motion

Blink, hop and the working nod from D2 are kept. The working glow follows the frame shape.
With reduced motion, everything is still (the sheet shows the still state).

## Checks (mock)

- 20 shots, no horizontal overflow at 1200 or 420.
- Every button is 32 px or larger; Role options are 44 px tall. The "Review PR 41 · 4 chats"
  header button from D is now 32 px tall too (it was 28).
- Role is not shown by colour alone: the glyph or the shape carries it.

## Where the ideas come from

| Item on memorabl.es | What it is | What we take | What we change | Used in |
|---|---|---|---|---|
| [Microsoft Agent Characters](https://memorabl.es/work/microsoft-agent-characters) | One flat face that hops between body shapes (star, drop, cloud, block) | Keep one face, change the outline to tell versions apart | Our ibis mark is the face; the shape is fixed per role, not a hop between shapes; Thoth tokens; no artwork copied | B and C frames |

For the A accessory badge, none fit: the badge idea comes from the owner.
