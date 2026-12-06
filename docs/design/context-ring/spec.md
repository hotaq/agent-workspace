# Context ring: replaces the spinner in the text box

Owner, 2026-12-06: take out the spinner beside Stop and show how much of the context is used. The owner had read the spinner as context. Engineering Lead's scope:
- a ring in the spinner's place, the size of `--round`
- it fills to the share used and never spins
- it shows whenever there is data
- UI colours (`--accent` #7a7aff) and the UI font; no brand colours

Owner, 2026-12-06, after the first mock: "the buttons are too big". The 20 px ring looked small and loose beside 32 px buttons. Picked option 1 of `options-size.png`: **the box's round buttons (Send, Stop, Steer and the ring) go from 32 to 28 px**, and the box from 40 to 36 px.

Image: `context-ring.png` (from `mock/ring.html`, on the app's real `tokens.css` and `app.css`). Sample numbers only.

## Look

- **Buttons:** `--round` becomes **28px** in `tokens.css`. Send, Stop, Stop (soft) and Steer all follow it. Their icons stay 16 px (`--icon`).
  - The text area's padding goes from 6 px to **4 px** above and below, so one line still sits in the middle: 4 + 20 + 4 = 28. The box becomes 36 px.
  - The queue strip's ↳ and ✕ stay 32 px: they use `--control`, not `--round`.
- **Slot:** 28 × 28 px (`--round`), no fill and no circle behind it, so it doesn't read as a button (the old spinner sat on a `--soft` disc).
- **Ring:**
  - 24 px across, with a 3 px line, centred in the slot, so it weighs about the same as the 28 px buttons beside it.
  - The track is `--soft`. The filled part is `--accent`, clockwise from 12 o'clock.
- **Warning:** at **80 % or more** the filled part turns `--err`. There is one step only, with no colour in between.
- **Rounding:** the share is rounded to a whole percent, with at least 1 % once any token is used, so a new chat never looks empty when it isn't.
- **Gap:** the box's own gap (`--s1`, 4 px) to the next button. With the 2 px of empty slot around the 24 px ring, that is 6 px to the button's edge, close to the 4 px between buttons.
- **No motion:** the ring jumps to the new value with no transition. So reduced motion looks exactly the same, and there is nothing to switch off. It is the only change in the box when a reply streams.

## Where it shows

- **Order in the box:** text, ring, then the buttons that are already there:
  - Ready: ring · Send
  - Working: ring · Stop
  - Working with text: ring · Stop (soft) · Steer
  - Asking with text: ring · Stop (soft) · Send
  - Stopping: ring · Stop (and Steer)
- **Every phase** shows the ring once the chat has a number, Ready included. It is the chat's state, not "Codex is busy"; the header status already says Working.
- **No data:** no ring and no empty slot. The box looks exactly as it does today without the spinner.
  - This covers a new chat before its first reply, a saved chat until Codex reports usage, and a failed start.
  - When the number comes, the ring appears in place. The text field gets 32 px narrower, which is fine because the text wraps.
- **420 px:** the same, and it fits: the 372 px box keeps about 240 px for text with three items.

## Words

- `title` and `aria-label`: **"Context {p}% used · {used} of {max} tokens"**, for example "Context 42% used · 108k of 258k tokens".
  - Numbers are rounded to thousands with "k". Use "M" with one decimal from 1,000,000 up (for example "1.2M").
  - At 80 % and up, the words stay the same; only the colour changes.
- **Element:** `<span class="ctx" role="img" aria-label="…" title="…" style="--used: {p}" data-high?>`. It is not focusable and not a button.
  - Mouse hover shows the `title`. A screen reader reads it when it reaches the box.
  - Don't announce changes (no live region): it would interrupt every reply.

## CSS (for `app.css`; tokens only, so the token test passes)

Remove `.spin`, `.spin::after` and `@keyframes spin`. The steps' small `.spin-s` stays.

Add these two tokens to `tokens.css`:
```css
--round: 28px; /* was 32: Send, Stop, Steer and the context ring in the text box (owner 2026-12-06; the box is 36) */
--ctx-size: 24px; /* the context ring in its --round slot */
--ctx-line: 3px;
```

In `app.css`, change the textarea's `padding: 6px var(--s1) 6px var(--s2)` to `4px var(--s1) 4px var(--s2)`, then add these rules (also in `mock/ctx.css`):
```css
.ctx { --ctx-fill: var(--accent); width: var(--round); height: var(--round); flex: none; display: inline-grid; place-items: center; }
.ctx::before { content: ""; width: var(--ctx-size); height: var(--ctx-size); border-radius: var(--r-round);
  background: conic-gradient(var(--ctx-fill) calc(var(--used, 0) * 1%), var(--soft) 0);
  -webkit-mask: radial-gradient(farthest-side, transparent calc(100% - var(--ctx-line)), currentColor calc(100% - var(--ctx-line)));
  mask: radial-gradient(farthest-side, transparent calc(100% - var(--ctx-line)), currentColor calc(100% - var(--ctx-line))); }
.ctx[data-high] { --ctx-fill: var(--err); }
```

Update these comments, which name the spinner:
- `app.css` line 2 (the motion list)
- the comment above `.spin`
- `--round` in `tokens.css`

## Contrast

- `--accent` on `--bg`: about 4.9:1. `--err` on `--bg`: about 7.6:1.
- Both are above 3:1 for a graphic.
- The `--soft` track is only the shape. The fill carries the number, and the label carries it too.

## Tests to change

These tests still expect the spinner; point them at the ring:
- `App.test.tsx` 645 (reduced motion stops the spinner), and 826 / 1266 / 1278 (`["spin", "btn stop"]`)
- `Chats.test.tsx` 564
- `e2e/buttons.e2e.ts` 125 / 164–167

New checks:
- `buttons.e2e.ts`: `SIZE = 32` becomes 28 for the box's round buttons. The queue strip stays 32 (`--control`).
- The box is 36 px high with one line, and the text stays centred.
- With data, `.ctx` is 28 × 28, has its label, and is not focusable.
- `data-high` is set from 80 %.
- No data means no `.ctx`.
- There are no animations in the box.
