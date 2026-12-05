# Thoth: the Pylon brand (owner's pick, 2026-12-05)

The app's shown name is **Thoth**. The repo, folders, package names and the app identifier (`dev.hotaq.agentworkspace`) stay as they are, so the app-data folder and saved chats stay.

**Why it fits:** a temple gate (a pylon: two sloping towers and a door) is the app's own promise. Codex works freely inside your folder and stops at the door to ask you.

## Palette (2 core + 1 accent)

| Colour | Hex | Use |
|---|---|---|
| sand | `#d6b685` | the gate |
| ink | `#201d19` | the icon tile |
| paper | `#f3ead6` | the ibis |
| blue | `#7d92ff` | only the door frame when Codex needs you (mascot) |

The brand palette and face are used **only** in the icon and the header's name and mark (K-1, K-2). The rest of the UI keeps its tokens (#7a7aff, its own font).

## Type

Futura (ships with macOS). Its plain geometry matches the pylon's sloped, flat-topped shapes. In the app it is the token `--font-name`, used only by the header's name.

## Files

| File | What it is | Used in the app |
|---|---|---|
| `icon-1024.svg`, `3-icon-1024.png` | the macOS icon; `src-tauri/icons/*` is made from the PNG with `npx tauri icon` | yes, the app icon |
| `mark-dark.svg`, `mark-light.svg` | the mark alone | yes, redrawn at 16 px in `web/src/Brand.tsx` |
| `logo-dark.svg`, `logo-light.svg` | mark + wordmark (live Futura text: outline it before print use) | no |
| `mascot-{idle,working,needs,error}.svg` | the ibis in the door, one per app state | not yet |

All shapes are drawn new. No hieroglyph, museum piece or logo is traced. The source generator is in the UX/UI brand transfer (`antislop/src/gen.mjs`).
