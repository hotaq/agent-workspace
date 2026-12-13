# S18 Notes: stale draft notice (#183 I4)

## Problem
`NotesPage.beginEdit` drops a shelf draft without a word when its `rev` differs from `note.rev`.
The note changed somewhere else, so the user's unsaved text disappears.

## When it shows
On Edit, the shelf has a draft for this note and `draft.rev !== note.rev`.

## Look
- One `.note-banner` above `.ed-title`, neutral (not an error colour), `role="status"`.
- Text: **`stale.title`** in bold, then `stale.body`.
- Buttons sit in one row under the text: `stale.copy` (`.act`), `stale.discard` (`.act quiet`).
- The editor holds the **new** version of the note.

## Behaviour
| Action | Result |
|---|---|
| Copy draft, success (`copyText`) | Line becomes `stale.copied`; Copy hides; Discard stays |
| Copy draft, failure | Line becomes `stale.copyFailed`; both buttons stay |
| Discard draft | Remove the draft from the shelf; banner goes |
| Save or Cancel | Banner goes; the draft stays on the shelf until Discard |

The draft is never removed without Discard (no data loss).

## Copy
`web/src/copy/notes.ts` → `stale`.

## Shots
Mock only: Playwright WebKit + fake Tauri bridge, banner injected into the DOM, sample data.
Not the Tauri window. 1200 and 420, states now / found / copied / failed:
`~/OpenBot/Shared/team/agent-workspace/I4-stale-draft/`.

## Wiring
Logic in `NotesPage.beginEdit` (keep stale draft, show banner, copy, discard) goes to Dev 2.
