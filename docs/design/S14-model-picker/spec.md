# S14 model + thinking picker: screen spec (direction C, in the text box)

Owner, 2026-12-06: pick **C**, a quiet button in the text box before the context ring (Engineering Lead's question; directions in `README.md`).

The owner also asked that the Thinking choice look like the Memory page's scope switch (`.mem .scope`, S11): quiet 28 px words, with the chosen one on `--sel` and no border.

Engineering Lead's rules:
- The choice is per chat and applies from the next turn.
- A new chat starts with the last pick.
- Show only the efforts the model supports.
- S14 is Codex only; leave room for S15 providers.
- `--accent` and the UI font, with 28 px box buttons.

Codex 0.169.0 facts:
- `model/list` gives each model and its supported efforts.
- `turn/start` takes `model` and `effort` on every turn.

Mock: `mock/pick.html?d=C` (on the real `tokens.css` and `app.css`; the new rules are in `mock/pick.css`). Sample model names only.

| State | 1200 px | 420 px |
|---|---|---|
| Closed | `shots/C-closed-1200.png` | `shots/C-closed-420.png` |
| Menu open | `shots/C-open-1200.png` | `shots/C-open-420.png` |
| Working with text (Stop + Steer) | `shots/C-working-text-1200.png` | `shots/C-working-text-420.png` |
| Long model name | `shots/C-long-1200.png` | (only the effort shows) |

## Order in the box (every state)

**text · picker · ring · buttons.**
- Ready: text · picker · ring · Send
- Working: text · picker · ring · Stop
- Working with text: text · picker · ring · Stop (soft) · Steer
- Asking with text: text · picker · ring · Stop (soft) · Send
- Stopping: text · picker · ring · Stop (and Steer)

The ring is left out while it has no number (context-ring spec). The picker is there in every phase once there is a model list.

## The picker button (`.pick-in`)

- **Size and look:** 28 px high (`--round`), 8 px sides, round ends (`--r-round`), no fill. Text is `--ink-2`, `--text-small`, the UI font, with a ▾ chevron.
  - Hover and while open: `--hover-strong` fill and `--ink` text.
  - Keyboard focus: the app's focus fill and the 1 px line inside (#90).
- **Label:** "{model} · {Effort}", for example "gpt-5-codex · High".
  - Use the model's `displayName` from `model/list` when it has one, else its id.
  - If the model supports no efforts, show the model only.
- **Long names:** the model part ends in "…" at **160 px** (`max-width: 160px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap`). The effort part never shrinks.
- **At 560 px and less** (the app's narrow breakpoint), show **the effort only** ("High ▾"). If the model supports no efforts, show the model with the same 160 px "…".
- **`title` and `aria-label`** always hold the full text: "Model: {model}, thinking: {Effort}. Change model".
  - The button has `aria-haspopup="menu"` and `aria-expanded`.

## The text keeps its room (the #97 lesson)

- **Minimum width:** the text area keeps `min-width: 160px`.
  - At 420 px in the fullest state (picker + ring + Stop + Steer), the mock measures 223 px of text. The picker is 57 px there because it shows the effort only.
  - At 1200 px with a long name it measures 383 px.
- **Height:** the box must **work out its height again whenever the text area's width changes**, not only when the text changes. Use the same `ResizeObserver` as #97's fix. The width changes when:
  - the picker label changes (another model or effort)
  - the ring appears
  - the buttons change with the phase
  - the window is resized
- **If the picker can't fit,** for example with a very long effort word: the picker gives way and shows the effort only, before the text area would go under 160 px.

## The menu (`.menu.wide.pick-menu`)

- **Position:** it opens **upward** from the box, with its right edge at the box's right edge, 8 px above the box.
  - Width 280 px, and never wider than the window minus 2 × `--side`.
  - Max height `min(360px, 60vh)`, and it scrolls inside if there are many models.
- **Top part:**
  - Label: "Model · from the next message" (`.menu-label`).
  - One `.mi.two` row per model (`role="menuitemradio"`, `aria-checked`), with ✓ at the right of the current one.
  - Under each name, Codex's description from `model/list` in `--ink-2` small text. Leave it out if Codex gives none; never invent one.
  - Long names wrap here; they're never cut.
- **S15 room:** when another provider comes, add a `.menu-label` group heading per provider in the same list ("Codex", then others). There's no new control.
- **Then** a line (`hr`) and the label "**Thinking**".
- **Effort row:** a row of quiet words, `role="radiogroup"`, each `role="radio"`, with only the chosen model's efforts, in Codex's order, on one line. The owner's reference is memorabl.es' category bar (2026-12-06): the words sit on nothing, and **one round `--sel` pill sits behind the chosen word and slides to a new pick**. See `effort-row.png`: High chosen · mid-slide to Low · Low · hover on Medium (text only) · keyboard focus on High.
  ```css
  .effort { position: relative; display: flex; padding: 0 var(--s1) var(--s1); }
  .effort-pill { position: absolute; left: 0; top: 0; width: var(--pill-w, 0); height: var(--control-small); translate: var(--pill-x, 0) 0; border-radius: calc(var(--control-small) / 2); background: var(--sel); pointer-events: none; transition: translate var(--t-move) var(--ease-out), width var(--t-move) var(--ease-out); }
  .effort button { position: relative; height: var(--control-small); display: inline-flex; align-items: center; padding: 0 var(--s2); border-radius: calc(var(--control-small) / 2); background: transparent; color: var(--ink-2); font: var(--w-regular) var(--text-ui) / var(--lh-1) var(--font-ui); transition: color var(--t-fast) var(--ease-out); }
  .effort button:hover, .effort button[aria-checked="true"] { color: var(--ink); }
  ```
  - **The pill:** one `<span class="effort-pill" aria-hidden="true">` first in the row. Set `--pill-x` and `--pill-w` from the checked button's `offsetLeft` and `offsetWidth` in a layout effect, on open and on every pick.
  - **No slide on open:** the pill starts under the checked word. It only moves when the pick changes while the menu is open.
  - **Hover** brightens the word only. A fill under a word means "chosen", so hover adds none.
  - **Keyboard focus** keeps the app rule: `--sel` fill on the focused word plus the 1 px line inside it.
  - **Reduced motion:** the app's rule turns transitions off, so the pill jumps.
  - **Fit:** five words ("Minimal Low Medium High XHigh") fit the 280 px menu on one line (measured 272 px in WebKit). If a model has more, the menu widens to fit the row, since 280 px is its `min-width`; at 420 px it still fits inside the screen.
  - Word: Codex's effort value with a capital first letter (Low, Medium, High…). Put Codex's description of the effort, if any, in the `title`.
  - If the model supports no efforts, hide the line, the label and the row.

## Choosing

- **Effort when you pick a model:**
  - If the model supports the current effort, keep it.
  - Otherwise use the model's default effort from `model/list`. If there's none, use its first effort.
- **Picking a model** checks it at once and **keeps the menu open**, with focus on its effort row (the chosen effort), so model + effort is one trip.
- **Picking an effort** closes the menu, and focus goes back to the **text area**: you were about to type.
- **When it applies:** the next `turn/start` (and a steer's next turn) carries `model` + `effort`. A turn already running keeps what it started with; the label says "from the next message".
- **Saving:** the pick is saved for this chat, and it is also "the last pick" that a new chat starts with.
- **A model that's gone:** if the saved model isn't in `model/list` any more, use the list's default model (and its default effort). Don't show an error.

## No list yet, or it failed

Codex keeps the last `model`/`effort` a thread was given: a later `turn/start` without them keeps them; it does not go back to Codex's default (Dev's probe on 0.169.0, PR #101). So there are two values, and the picker must never show one as the other:
- **The pick:** what the chat will send with its next message. It's saved per chat and can be newer than the thread's value (picked while a turn runs, or picked and then the list failed before the next message).
- **In use:** what the thread really runs on: `model` + `reasoningEffort` from `thread/read`. If `thread/read` has none, or the chat has no thread yet, there is no in-use value.

With a list, the picker shows the pick (as above). **Without a list (not answered yet, or failed), it shows only the in-use value, never an unsent pick:**
- **In use is known:** the picker shows it, for example "gpt-5-codex · High", but **it can't be opened** (`aria-disabled="true"`, the quiet disabled look: `--ink-2` text and no hover fill).
  - Its `title` and `aria-label`: "Model: {model}, thinking: {Effort}. Couldn't load the models, so this chat keeps them." Before the list has answered, it ends "Loading the models." instead.
- **In use is not known** (a new chat, a chat before its first turn, a chat made before S14, or `thread/read` failed): no picker. The box looks as it does today.
- **Sending:** `turn/start` sends no `model`/`effort`. Codex keeps the in-use value (the one shown) or uses its default (no picker shown).
- **An unsent pick** that differs from in use stays saved but isn't shown or sent. When the list comes and has it, the picker shows it again and the next message sends it; if the list doesn't have it, it falls back to the list default as above.
- **A new chat** made while the list has failed carries no pick over: it can't be checked against a list that didn't come.
- **Retrying:** ask again the next time a chat starts, Codex restarts, or the picker's chat gets focus after a minute. There's no Try again button. When the list comes, the picker appears or turns live in place, and the box works out its height again (see above).
- **Never** show a model the list didn't give for a new choice, and never send a model id that wasn't in the latest list.

## Keyboard and focus

- **In the tab order:** text area → picker → the buttons. The ring is not focusable.
- **Opening:** Enter, Space or ArrowUp on the picker opens the menu, with focus on the checked model. A click opens it too.
- **In the menu:**
  - ArrowUp/Down moves through the model rows and then into the effort row. Left/Right moves inside the effort row.
  - Home and End go to the first and last item.
  - Enter or Space picks.
- **Esc closes the menu only** (`preventDefault` and `stopPropagation` on the menu's keydown), and focus goes back to the picker. **It must never reach the box's Esc**, which stops a running turn or dismisses a card.
  - This is the folder menu's rule (S10). Test it while a turn is running: Esc in the open menu → the turn keeps running.
- **Tab or a click outside** closes the menu without choosing.
- The picker is never disabled by the phase: you may pick while Codex works, and the pick applies from the next turn.

## Tests (for Dev)

- **Order:** in each phase, `.box` children are text · `.pick-in` · `.ctx`? · buttons.
- **Width:**
  - At 420 × 480, working with text, the text area is ≥ 160 px.
  - Picking a model with a long name, or the ring appearing, reflows a typed two-line draft to its full height (the #97 case).
- **Label:**
  - At 1200 px it shows "{model} · {Effort}". A long name ends in "…" with the picker ≤ 160 px + the effort.
  - At 420 px it shows the effort only.
  - `aria-label` has the full name.
- **Menu:**
  - Only the model's efforts show.
  - A model pick keeps the menu open and moves focus to the effort row.
  - An effort pick closes it, and focus goes to the text area.
  - Esc closes only: no `chat_stop` while a turn runs.
- **List states:** with no list (not yet, or failed), the picker shows only the thread's in-use value from `thread/read`, with `aria-disabled`, and its menu won't open; with no in-use value, no picker. `turn/start` has no `model`. An unsent pick is never shown as in use.
  - A saved model that isn't in the list falls back to the default.
- **Sending:** the next `turn/start` sends the picked `model` + `effort`. The running turn is unchanged.
