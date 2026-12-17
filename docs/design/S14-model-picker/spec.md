# S14 model + thinking picker: screen spec (direction C, in the text box)

Owner, 2026-12-06: pick **C**, a quiet button in the text box before the context ring (Engineering Lead's question; directions in `README.md`).

The owner also asked that the Thinking choice look like the Memory page's scope switch (`.mem .scope`, S11): quiet 28 px words, with the chosen one on `--sel` and no border.

Engineering Lead's rules:
- The choice is per chat and applies from the next turn.
- A new chat starts with the last pick.
- Show only the efforts the model supports.
- S14 is Codex only; leave room for S15 providers.
  - **Claude too (S23, 2026-12-17):** a Claude chat uses this same pill, menu and slider, with Claude's own list (`claude_models_list`) and levels. Words: Low, Medium, High, Extra high, Max (one map for both engines). In a Claude chat that has started, the model rows are locked (with the line "This chat stays on <model>. Start a new chat to use another.") and the slider is live.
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

- **Size and look:** 28 px high (`--round`), 8 px sides, round ends (`calc(var(--round) / 2)`: `--r-round` is 50 % and draws an ellipse on a wide button), no fill. Text is `--ink-2`, `--text-small`, the UI font, with a ▾ chevron.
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
- **Then** a line (`hr`) and the head row: "**Thinking**" on the left (`--ink-2`), the chosen effort on the right (`--ink`), as `.menu-label.gate-head`.
- **Effort slider:** a stepped slider, one stop per effort the chosen model supports, in Codex's order.
  - Owner, 2026-12-06: "like memorabl.es' Garden Slider, stepped, but in our logo". The owner picked option A over rising bars; a row of pylons was tried and dropped as odd.
  - **Look:** a 4 px track, `--brand-stone` up to the pick and `--soft` after it, with a 6 px dot at each stop (stone up to the pick, `--edge` after it). **The thumb is the Thoth mark** (the pylon with the ibis, 22 px), standing on the track at the pick.
  - See `effort-gate.png` (top: 3 efforts, bottom: 5; picked · mid-move · lowest · highest, with keyboard focus) and `effort-gate.gif`.
  ```html
  <div class="menu-label gate-head"><span id="gate-l">Thinking</span><span class="gate-v">High</span></div>
  <div class="gate" role="slider" tabindex="0" aria-labelledby="gate-l" aria-valuemin="0" aria-valuemax="{n-1}" aria-valuenow="{v}" aria-valuetext="High" style="--n:{n};--v:{v}">
    <span class="gate-tr" aria-hidden="true"></span>
    <!-- one per effort: --i is its index; data-on when i <= v; title = the effort word -->
    <span class="gate-tk" title="Low" style="--i:0" data-on></span>
    <span class="gate-th" aria-hidden="true"><svg viewBox="0 0 64 64"><!-- Brand.tsx Mark: stone path + cap + door + ibis --></svg></span>
  </div>
  ```
  ```css
  .gate-head { display: flex; justify-content: space-between; }
  .gate-v { color: var(--ink); }
  .gate { --x: calc(11px + (100% - 22px) * var(--v) / (var(--n) - 1)); position: relative; height: var(--control); margin: 0 var(--s1) var(--s1); border-radius: var(--r-s); cursor: pointer; touch-action: none; }
  .gate-tr { position: absolute; left: 11px; right: 11px; top: 50%; height: 4px; margin-top: -2px; border-radius: 2px; background: var(--soft); }
  .gate-tr::before { content: ""; display: block; width: calc(100% * var(--v) / (var(--n) - 1)); height: 100%; border-radius: inherit; background: var(--brand-stone); transition: width var(--t-move) var(--ease-out); }
  .gate-tk { position: absolute; top: 50%; left: calc(11px + (100% - 22px) * var(--i) / (var(--n) - 1)); width: 6px; height: 6px; translate: -50% -50%; border-radius: var(--r-round); background: var(--edge); }
  .gate-tk[data-on] { background: var(--brand-stone); }
  .gate-th { position: absolute; top: 50%; left: var(--x); width: 22px; height: 22px; translate: -50% -78%; transition: left var(--t-move) var(--ease-out); pointer-events: none; }
  .gate-th svg { display: block; width: 100%; height: 100%; }
  .gate-th .stone { fill: var(--brand-stone); }
  .gate-th .door { fill: var(--bg); }
  .gate-th .ibis { fill: var(--brand-ibis); }
  ```
  - **Pointer:** a press anywhere on the row jumps to the nearest stop (`round((x - 11) / (width - 22) * (n - 1))`). Dragging with the pointer captured snaps from stop to stop. Releasing picks it and nothing else: the menu stays open and the slider keeps focus (owner, 2026-12-09; before, releasing closed the menu).
  - **Keys** (on the focused slider): Left/Down one step lower, Right/Up one higher, Home lowest, End highest. Each step picks at once and updates `aria-valuenow` and `aria-valuetext`.
  - **Motion:** the mark and the stone fill move together (`--t-move`). There's no motion on open. In reduced motion, the app's rule turns transitions off, so it jumps.
  - **Focus:** the app's 1 px line inside the slider's box (`--r-s`).
  - **Brand colours:** this is the one place outside the header that uses `--brand-stone` and `--brand-ibis` (the owner asked for the logo here). They're existing tokens, so the token test passes. The head row's word and `aria-valuetext` carry the value.
  - **Words:** Codex's effort value with a capital first letter (Low, Medium, High…). Codex's description of the effort, if any, goes in that dot's `title`.
  - **One effort:** show the head row only (the word is the answer), with no slider. **No efforts:** hide the line, the head row and the slider.
  - **Fit:** any number of stops fits the 280 px menu; with 5, the stops are about 62 px apart.

## Choosing

- **Effort when you pick a model:**
  - If the model supports the current effort, keep it.
  - Otherwise use the model's default effort from `model/list`. If there's none, use its first effort.
- **Picking a model** checks it at once and **keeps the menu open**, with focus on the effort slider, so model + effort is one trip.
- **Picking an effort** doesn't close the menu, since you may step again. **Enter** on the slider closes it, and focus goes back to the **text area**: you were about to type. Releasing a press or a drag only picks the effort: the menu stays open and focus stays on the slider (owner's decision, 2026-12-09; this replaces "letting go of a press is done"). Esc, a click outside, a second click on the model button, or a click on a Claude model row close it too (a Codex model row keeps it open, for the slider).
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
- **Until the chat has said what it has** (its pick and what its thread uses), there is no picker: a default shown before that could be taken for the chat's own value. A reply that says there is nothing counts as said.
- **One list for the whole window:** Rust keeps one latest list for every chat, so a failed ask in one chat takes the picker's list away in all of them.
- **Never** show a model the list didn't give for a new choice, and never send a model id that wasn't in the latest list.

## Keyboard and focus

- **In the tab order:** text area → picker → the buttons. The ring is not focusable.
- **Opening:** Enter, Space or ArrowUp on the picker opens the menu, with focus on the checked model. A click opens it too.
- **In the menu:**
  - ArrowUp/Down moves through the model rows; Tab moves to the effort slider, where the arrow keys step (see above).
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
  - A model pick keeps the menu open and moves focus to the effort slider (`role="slider"`, `aria-valuetext` = the effort).
  - Arrow keys step without closing, and so does releasing a drag; Enter closes it, and focus goes to the text area.
  - Esc closes only: no `chat_stop` while a turn runs.
- **List states:** with no list (not yet, or failed), the picker shows only the thread's in-use value from `thread/read`, with `aria-disabled`, and its menu won't open; with no in-use value, no picker. `turn/start` has no `model`. An unsent pick is never shown as in use.
  - A saved model that isn't in the list falls back to the default.
- **Sending:** the next `turn/start` sends the picked `model` + `effort`. The running turn is unchanged.
