# S11 Memory: screen spec (direction 1, a list of notes)

Owner picks, 2026-12-05 (story `docs/stories/S11-memory.md`, PR #86):
- B, an app memory.
- Both scopes: All chats, plus one set per work folder.
- Suggestions come as a card, with Dismiss as the default.
- Screen direction 1.
- Text-only chats get the All chats notes too.

Lead rulings:
- Edits reach new chats only.
- `~/.codex/AGENTS.md` and `AGENTS.override.md` are shown read-only in "What Codex sees".
- A folder's own AGENTS.md is a later idea, not part of S11.

Look: system B tokens only. `mock/mem.css` holds the new rules, ready to move into `app.css`. The mock (`mock/memory.html?s=<state>`) links the app's real `web/src/tokens.css` and `app.css`. Sample data only.

| State | 1200 px | 420 px |
|---|---|---|
| Where it opens (bottom-bar icon, folder chip menu) | `shots/entry-1200.png` | `shots/entry-420.png` |
| All chats (main) | `shots/main-1200.png` | `shots/main-420.png` |
| Folder tab | `shots/folder-1200.png` | `shots/folder-420.png` |
| Text-only chat (one tab) | `shots/textonly-1200.png` | `shots/textonly-420.png` |
| Empty | `shots/empty-1200.png` | `shots/empty-420.png` |
| Editing a note | `shots/edit-1200.png` | `shots/edit-420.png` |
| Secret refused | `shots/refused-1200.png` | `shots/refused-420.png` |
| Scope full | `shots/full-1200.png` | `shots/full-420.png` |
| Note deleted, Undo | `shots/deleted-1200.png` | `shots/deleted-420.png` |
| Save failed | `shots/error-1200.png` | `shots/error-420.png` |
| What Codex sees (open) | `shots/preview-1200.png` | `shots/preview-420.png` |
| Suggestion card in the chat | `shots/suggest-1200.png` | `shots/suggest-420.png` |
| Suggestion, Edit | `shots/suggest-edit-1200.png` | `shots/suggest-edit-420.png` |

## Where it opens

- **Bottom-bar icon:** a 📄 Memory icon (`.icon`, 32 px) sits in the list's bottom bar, between New chat and 🔍. Tooltip and label: "Memory".
  - It opens the page on the **All chats** tab, or on the folder tab when the open chat is a folder chat.
  - While the page is open, the icon shows the selected fill (`aria-current="page"`).
- **Folder chip menu:** "Memory for {folder}…" is the last item in the folder chip's menu, after a line. It opens the page on that folder's tab.
  - After a chat's first message the chip is plain text with no menu, so in that state the bottom-bar icon is the way in.
- **420 px:** the icon is in the drawer's bottom bar; opening the page closes the drawer.

## The page

- **Place:** it takes the chat pane's place, like a chat, in the 680 px column. The header says "Thoth · Memory" with × (32 px) at the right.
  - × or Esc (when no field is open) closes it and returns to the chat that was open, with focus on the Memory icon.
- **Title:** "Memory" in the display face, then one line: "Codex reads these notes at the start of every new chat. Only you write them."
- **Tabs:** "All chats" and "📁 {folder}" (`role="tablist"`, 28 px, the list's quiet switch). Arrow keys move between the tabs.
  - A text-only chat shows only "All chats".
  - The folder tab is the open chat's folder. Folders without an open chat aren't listed in S11 (later idea).
- **Notes:** one note per line, with a 1 px line between notes (`ul.notes`).
  - ✎ Edit and × Delete are 28 px `.ib` icons. They show on hover and on keyboard focus inside the note (opacity, so nothing moves).
  - Their labels are "Edit note" and "Delete note".
- **Add a note:** a quiet `.act` (28 px) under the list. It opens an empty edit field at the end of the list.
- **Meter line,** under the notes, small text in `--ink-2`:
  - A 96 × 4 px bar plus "{bytes} of 8,192 bytes" for this scope (cap M4).
  - Then, always: "Edits reach new chats only. Open chats keep the notes they started with."

## Editing a note

- The note turns into the app's text field: a lighter 1 px line, no ring. Under it: "{n} / 500", then Cancel (quiet) and Save. Buttons are 28 px, 8 px apart.
- **Keys:** Enter saves (a note is one line; a pasted newline becomes a space), Esc cancels, Tab reaches Cancel, then Save.
- **After saving or cancelling:** focus goes back to the note's ✎. For a new note that was cancelled, it goes to "Add a note".
- **Save is disabled when:**
  - the field is blank
  - it is over 500 characters (the count turns `--ink`)
  - the scope would go over 8 KiB
- **Secret refused** (`secret_detected`, M3):
  - The field's line turns `--err` (`aria-invalid`).
  - Under it, as `role="alert"`: "This looks like a key or token, so it wasn’t saved. Keep secrets out of memory: Codex would read it in every chat."
  - The text stays in the field so you can fix it; nothing is written.
- **Scope full:**
  - The meter turns `--ink` and adds "· full: shorten or delete a note to add one".
  - "Add a note" is disabled (quiet disabled look).
  - The 16 KiB total cap uses the same line with "all memory is full".
- **Save failed:** a red note under the list, "Couldn’t save the note: {reason}", plus a quiet "Try again", as in S12's `.row-err`. The note keeps your text.

## Deleting a note

- × removes the note at once and leaves a line in its place: "Note deleted." plus "Undo" (28 px).
  - Focus moves to Undo.
  - Undo puts the note back where it was.
  - The line stays until the page closes or the tab changes; then the deletion is final.
- No confirm dialog: a note is one short line, and Undo is safer and faster.

## What Codex sees

- A closed toggle (28 px) labelled "What Codex sees in a new chat in {folder}", or "…in a text-only chat". It shows the exact text the app sends, read-only, in mono, with a 1 px box:
  1. **Sent by the app:** the S10 folder rules first (M6; one bracketed line, not repeated here), then the header, then All chats notes, then this folder's notes.
  2. **Also sent: your Codex file ~/.codex/AGENTS.md (read-only here),** shown only when the file exists. `AGENTS.override.md` gets its own block in the same way.
- The header wording in the mock is sample text. Security writes the real one (M6).

## Suggestion card (only when Codex suggests; M5)

- **Where:** in the chat after the reply. It is the S10 card (`.ask-card`): 📄 "Remember this for {folder}?" (or "…for all chats?"), the suggested text as a quote, then the buttons.
- **Buttons, in order:** Dismiss (filled, default, focused when the card comes), Edit, Accept (quiet).
  - Dismiss shows its ring only after a key press (`data-ring`, `focus.ts`), as on the S10 and S12 defaults.
  - Esc = Dismiss.
- **Edit:** the quote turns into the text field (same caps and secret check). The buttons become Dismiss · Save note.
- **Note line:** "Nothing is saved unless you accept. It goes to new chats in {folder}."
- **After any answer:** the card leaves one log line, as S10 does ("Saved to memory" / "Dismissed"), and focus goes back to the box.

## Copy (English UI)

| Key | Text |
|---|---|
| title | Memory |
| lead | Codex reads these notes at the start of every new chat. Only you write them. |
| tabAll | All chats |
| add | Add a note |
| empty | No notes yet. Add short things Codex should always know, for example “Reply in Thai unless I write in English.” |
| bytes | {n} of 8,192 bytes |
| newOnly | Edits reach new chats only. Open chats keep the notes they started with. |
| full | full: shorten or delete a note to add one |
| secret | This looks like a key or token, so it wasn’t saved. Keep secrets out of memory: Codex would read it in every chat. |
| saveFailed | Couldn’t save the note: {reason} |
| deleted | Note deleted. |
| undo | Undo |
| sees | What Codex sees in a new chat in {folder} |
| codexFile | Also sent: your Codex file ~/.codex/AGENTS.md (read-only here) |
| chipItem | Memory for {folder}… |
| cardTitle | Remember this for {folder}? |
| cardNote | Nothing is saved unless you accept. It goes to new chats in {folder}. |

## Not in S11

- A list of every folder that has memory (for folders with no open chat).
- A folder's own AGENTS.md as an opt-in (with SHA-256 pinning).
