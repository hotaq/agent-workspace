# S26 PR C: real-run evidence

Release Thoth.app built at `main` `c05b3f05` (has #266 and #267), run by Tester on 2026-12-19 (+07). Owner approved. **Real calls: 1 of 1** (the last of the S26 budget, now 6 of 6).

## Rules kept
- The owner's `~/.claude/CLAUDE.md` and `~/.codex/AGENTS.md` were never opened, captured or posted. On Memory, "What a new chat sees" was collapsed before every screenshot; file states were read as the status lines only (narrow accessibility query).
- Screenshots are cropped: no sidebar, no paths, no names.

## Steps
| Time | Step | Result |
|---|---|---|
| 14:15 | Baseline in Memory | All chats: 1 note, 21 bytes. Sample folder: 0 notes. |
| 14:16 | Add note "S26 PR C test note: the codeword is HERON-7." to All chats | 2 notes, 65 bytes |
| 14:18 | Sample folder `s26-prc` with a README (a system temp folder is refused by the app, so it lived in a normal folder) | added |
| 14:19 | New Claude chat in `s26-prc`, one message: "Reply with only the codeword from your notes. Then suggest saving the note 'Keep replies short.' for this folder." Sent once, no retry. | Reply: **HERON-7**, then a card |
| 14:19 | Card ([image](../screenshots/s26/s26-prc-card.png)) | "Remember this for s26-prc?", "Claude suggests a note: “Keep replies short. (folder: s26-prc)”", Dismiss / Edit / Accept, "Nothing is saved unless you accept. It goes to new Codex and Claude chats in s26-prc only." Pressed **Dismiss**: shows "Dismissed", the folder still has 0 notes. |
| 14:20 | Memory screen ([image](../screenshots/s26/s26-prc-memory.png)) | See "Memory screen" below |
| 14:20 | Cleanup | Test note deleted (All chats back to 1 note, 21 bytes); test chat deleted; sample folder deleted |
| 14:21 | Codex wiring (#267 L3) | Release app restarted with `CODEX_HOME` set to a sample folder holding a sample `AGENTS.md` (no model call) |
| 14:21 | End | Thoth quit and left closed, sample folders deleted, mac-lock freed |

## Memory screen
- Claude state: "Your Claude file ~/.claude/CLAUDE.md · read-only here" / "Sent to Claude in every new chat."
- Codex state, owner's real home: no `AGENTS.md` or `AGENTS.override.md` exists (checked by file name only) and `CODEX_HOME` is unset, so no Codex block is shown. Correct for "no file".
- Codex state, sample `CODEX_HOME`: "Your Codex file ~/.codex/AGENTS.md · read-only here" / "Codex reads it itself at the start of every new chat." The block appears only when the app reads `CODEX_HOME` at startup, so the `lib.rs` wiring that #267 mutation L3 could not catch works.
- Bracket line: "[The app’s own instructions come first. They aren’t repeated here.]"
- Q6: "Edits and deletions reach new chats only. Open chats keep what they started with."
- Empty notes: "No notes yet. Add short things Codex and Claude should always know…"

## Notes (no fix asked)
- Claude wrote "(folder: s26-prc)" inside the suggested note text. Model wording; the card itself names the folder.
- With `CODEX_HOME` set, the Codex heading still says `~/.codex/AGENTS.md`, not the folder that was read. Low; only users who set `CODEX_HOME` see it.
- Claude also added a line in Thai after the codeword, likely from the owner's own file. Expected: that file is sent to Claude.

## Verdict
| Check | Result |
|---|---|
| M13 (notes reach a new Claude folder chat) | PASS |
| Card (engine, full text, destination; Dismiss saves nothing) | PASS |
| Claude state | PASS |
| Codex state (no file; sample file; L3 wiring) | PASS |
| Copy (bracket, Q6, empty) | PASS |
| Cleanup | PASS |
