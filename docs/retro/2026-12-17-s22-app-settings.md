# Retro: S22, the app settings file (2026-12-17)

Covers [#239](https://github.com/hotaq/agent-workspace/pull/239) (merged `d0a3c0a1`, 4 commits, +439/−9, 10 files, 3 review rounds).

## What shipped
- **`<app data>/settings.json`**, like Claude Code's `settings.json`: one key today, `sidebarOpen` (wide windows only). Read once at start, no watcher; mode `0600`; atomic write (temp file, then rename); the old file kept as `settings.json.bak`; a link, a file over 64 KiB, a file of another user or not a JSON object is read as "no settings".
- **Web:** `main.tsx` waits for `settings_get` (at most 400 ms, defaults on any error) before the first paint, so the list never flashes open and then closes. The list button, ◫ and ⌘\ write the choice; the narrow drawer never does.
- Bundle +0.57 kB (Tester, CI numbers).

## What went well
- **The scope was small and written first** (one key, no `state.json`, no screen), so the review was about the file, not about what to put in it.
- **The file layer was careful from the start:** `O_NOFOLLOW | O_NONBLOCK`, an `fstat` on the same descriptor, a size cap, unknown keys kept on write. Security's first review: PASS, no High or Medium. Tester's probes: a FIFO in place of the file does not hang.
- **Real-app evidence covered the awkward cases:** close and reopen, 420 ↔ 1200 px, a hand edit, a broken file (the list stays open).
- **Both Tester findings had a probe, then a test:** the `.bak` link and the drawer.

## What cost rounds
- **Round 1: Tester FAIL (S1 medium for Security, F1 medium, 2 Low).**
  - **S1:** the backup was made with `std::fs::copy`, which opens the target and follows a link. A link at `settings.json.bak` made `set()` write the settings into the link's target (probe: `victim.txt`). Fixed in `42b85c18`: `.bak` is made by `rename`, so a link there is replaced, and it is `0600`. This also closed Tester's L1 (a `0644` file gave a `0644` backup).
  - **F1:** the narrow drawer's open and close changed the remembered wide choice in memory, so resizing could undo a saved "closed". Fixed in `f33789a8`: `remember()` returns at once when narrow.
- **Why:** the file was written with no-follow everywhere except the one path that was not thought of as a write (the backup). And the spec said "the drawer never writes" but the first test only checked the file, not the in-memory choice.
- **L2** (leaving Notes or Memory brings the list back even when "closed" is saved; the file is never written) was accepted and put in the story's follow-ups.

## Lesson
- **Rule change (one): for a new file the app writes, the first PR lists every operation on that path, each with its no-follow and mode treatment** (open, temp file, rename, backup, delete), in the PR body. Security's first pass read the main write; the backup was the one operation the list would have shown without a probe.
- For a setting with a "never" in its spec ("the drawer never writes"), the first test checks both what is written **and** what is remembered. (A test habit, not a rule.)

## Numbers
| Measure | Value |
|---|---|
| Review rounds | 3 (Tester FAIL, FAIL, then PASS at `f33789a8`/`a5d08b61`; Security PASS twice) |
| Diff | +439/−9, 10 files, 4 commits |
| Tests | cargo `settings` 11/11 (6 new), web `settings.test.tsx` 7/7 first, 10/10 at the end |
| CI | 3/3 (web, rust, e2e) at merge |
| Bundle | +0.57 kB |

## Follow-ups (in the story)
- L2 above; the settings folder is not created `0700` by `settings.rs` itself (the chat store creates the app-data folder first); the moment between the two renames of a write where no `settings.json` exists.
- Parity item 2 (S23) will want the next keys here (Thinking level: see `docs/stories/S23-claude-thinking.md`, P4).

## Not checked yet
- Nothing open for the PR itself: the real-app run was Dev's (at `7381f2cc`) and Tester's (at the fix SHA), 0 engine calls, and no owner screenshot approval was needed (the look is unchanged). Whether the owner's own Thoth was rebuilt with it is the Lead's step, not recorded here.
