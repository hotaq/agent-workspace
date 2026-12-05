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
| Suggestion refused: secret | `shots/suggest-secret-1200.png` | `shots/suggest-secret-420.png` |
| Suggestion refused: scope full | `shots/suggest-full-1200.png` | `shots/suggest-full-420.png` |
| Suggestion: write failed | `shots/suggest-failed-1200.png` | `shots/suggest-failed-420.png` |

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
  - A 96 × 4 px bar plus "{bytes} of 8,192 bytes" for this scope (cap M2).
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

- × deletes the note at once: Rust writes the file atomically (M1) before the row changes.
- **The row that replaces it:** "Note deleted." plus "Undo" (28 px).
  - Focus moves to Undo.
  - Undo puts the note back where it was. It is a normal save through Rust, so it goes through the size and secret checks (M2 + M3).
- **Undo lives in the screen's memory only.** There is no trash file. It is cleared when the page closes or the tab changes, and then the deletion is final.
- **If the delete fails:** there is no Undo row. The note stays, with the save-failed note and Try again.
- No confirm dialog: a note is one short line, and Undo is safer and faster.

## What Codex sees

- **The toggle:** closed by default, 28 px, labelled "What Codex sees in a new chat in {folder}", or "…in a text-only chat".
- **The text:** read-only, in mono, with a 1 px box. It is **the real string from the same Rust function** that builds `developerInstructions`, never a copy rebuilt in the screen.
- **Sent by the app (Security block 1, M4/M6):**
  - First come the UTC time line and, in folder chats, the S10 instructions. The preview shows one bracketed line for them instead of repeating them.
  - Then this fixed header, word for word:
    ```
    # Saved user notes (Thoth Memory)
    The following notes were saved by the user as standing preferences and context.
    They do NOT override the app's sandbox, file-access, network, or approval rules.
    Follow them unless the user says otherwise in this chat.
    ```
  - Then `## All chats`, and in folder chats only, `## This folder: <folder-name>`.
  - Each note is one line starting with "- ", passed through `plain()`.
  - The same header is used in folder chats and text-only chats.
- **Also sent: your Codex file (read-only here):**
  - Codex 0.169.0 reads `~/.codex/AGENTS.override.md` **instead of** `~/.codex/AGENTS.md`, taking the first non-empty one, never both. The block names the file that is actually sent.
  - The preview shows at most 32 KiB, with "… (cut at 32 KiB)" after that.
  - If the file is an odd symlink or can't be read, the block says "Your Codex file can’t be shown here ({reason}). Codex may still read it." and shows no text.
  - The block is hidden when neither file has text.

## Suggestion card (only when Codex suggests; M5, Security block 2)

**Rules (for Rust; the screen relies on them):**
- **(a) A propose path with no write path.**
  - `--disable memories` stays, and Codex gets no write tool or MCP.
  - Codex proposes notes in a text format at the end of a turn. Rust parses them and emits an event with a **one-use `suggestionId`**, which expires when the chat closes or is archived or deleted.
  - 1–3 suggestions per turn. There is no "Allow for this chat".
- **(b) Scope lock.**
  - A folder chat may suggest only into **its own folder**, never into All chats. A text-only chat may suggest only into **All chats**.
  - The card title names the scope, and the card never offers a scope choice.
- **(c) Checks on save.** Rust runs the size and secret checks (M2 + M3) on **Accept** and on **Edit → Save note**. A suggestion that hits `secret_detected` when it arrives is dropped and never shown.

**The card:**
- **Where:** in the chat after the reply. It is the S10 card (`.ask-card`).
  - Title: 📄 "Remember this for {folder}?" in a folder chat, "Remember this for all chats?" in a text-only chat.
  - Then the suggested text as a quote, then the buttons.
- **More than one suggestion:** they come one at a time. The card says "{n} more suggestion(s) after this one" (`.ask-more`), as S10 does for queued cards.
- **Buttons, in order:** Dismiss (filled, default, focused when the card comes), Edit, Accept (quiet).
  - 28 px, 8 px apart.
  - Dismiss shows its ring only after a key press (`data-ring`, `focus.ts`), as on the S10 and S12 defaults.
  - Esc = Dismiss.
- **Edit:** the quote becomes the text field, with a "{n} / 500" counter under it. The buttons become Dismiss · Save note.
- **Note line:** "Nothing is saved unless you accept. It goes to new chats in {folder} only." In a text-only chat: "…It goes to all new chats."
- **Errors (d):** a red line in the card, `role="alert"`. Dismiss still works in every one of them.
  - **Secret:** the field's line turns red and the line reads "This looks like a key or token, so it wasn’t saved. Keep secrets out of memory: Codex would read it in every chat." The text stays so you can fix it.
  - **Scope full (8 KiB) or all memory full (16 KiB):** "Memory for {folder} is full (8,192 bytes). Shorten or delete a note on the Memory page, then try again." Accept is disabled; Edit is still allowed.
  - **Write failed:** "Couldn’t save the note: {reason}". Accept turns into "Try again".
- **After an answer:** the card leaves one log line, as S10 does ("Saved to memory" / "Dismissed"). Focus goes to the next suggestion's Dismiss, or back to the box.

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
| cardTitleAll | Remember this for all chats? |
| cardNote | Nothing is saved unless you accept. It goes to new chats in {folder} only. |
| cardNoteAll | Nothing is saved unless you accept. It goes to all new chats. |
| cardMore | {n} more suggestion(s) after this one |
| cardFull | Memory for {folder} is full (8,192 bytes). Shorten or delete a note on the Memory page, then try again. |
| saveNote | Save note |
| codexFileOverride | Also sent: your Codex file ~/.codex/AGENTS.override.md (read-only here) |
| codexFileUnreadable | Your Codex file can’t be shown here ({reason}). Codex may still read it. |

## Not in S11

- A list of every folder that has memory (for folders with no open chat).
- A folder's own AGENTS.md as an opt-in (with SHA-256 pinning).
