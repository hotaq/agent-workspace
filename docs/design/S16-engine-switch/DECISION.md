# S16 engine switch: decision

**Owner's pick: C, revised to C v2 (approved 2026-12-09).** The engine (provider) is chosen inside the model menu,
from a vertical column of provider logos on the left of the model list. No new button in the text box, no rail.

## What C v2 is

- The picker button shows the current provider's logo before the model name.
- The menu has a column of 32 px logo buttons on the left (one per provider, `role=tablist`, vertical). The list on the
  right shows the models of the selected provider. Thinking stays pinned at the bottom of the menu (as in #138); only the
  list and the column scroll.
- Logos are the providers' real marks (OpenAI for Codex, Claude for Claude), in `currentColor`, used only to say which
  provider a model comes from. Source and license: `logos/SOURCE.md`.
- Hovering or focusing a logo shows its name to the **right** of the logo, never over the logo above or below it.
- The column's bottom edge fades **only while it can still scroll down**. With two providers it never fades.
- Not set up (for example Claude signed out): a dot on its logo; its list has the one row that sets it up.
- Locked (a started chat, or a chat with a folder for Claude): the logo is dimmed (`aria-disabled`), a click does nothing,
  and one line under the list says why ("To use Claude, start a new chat.").
- A Claude chat keeps its engine: the button is a plain label with the Claude logo and the model name.
- With only one provider (the browser build), the menu is unchanged from S14: no column, no logo.
- The rules (which provider is locked and why, what each one shows) live in `web/src/features/model-picker/providers.ts`;
  the menu only draws them. Adding a provider is one entry there plus its logo.

## Why not A or B

- **A · engine rail** (a 40 px column at the window's left edge, each button opens a new chat on that engine): adds a
  permanent column to every screen for a choice made once per chat. At 420 px it can only live inside the chat list
  drawer, so it is hidden while chatting. It also reads as a global mode, when the engine is per chat.
- **B · icon pair in the text box** (two 28 px buttons before the model picker): puts two more controls in the box, which
  already has the picker, the context ring and Send/Stop. At 420 px the model name is squeezed out, and its tooltip clipped
  at the right edge.
- **C** puts the engine where the model is already chosen, adds no chrome, works the same at 1200 and 420 px, and explains
  the lock where people look for it. v1 used tabs at the top of the menu and our own line icons; the owner asked for the
  real logos (v2) in a vertical column, so more providers fit without widening the menu.

Boards: `Shared/Transfers/S16-engine-switch/` (board-A/B/C, C-v2/).
