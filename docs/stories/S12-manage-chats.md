# S12: Manage chats

Status: done · Owner: Engineering Lead · Plan step: saved chats

## Goal

Rename, archive, restore or permanently delete a saved text or folder chat from the app. Close the S10 follow-ups that can be verified on the current Mac.

## Rust first

- Probe Codex 0.169.0 `thread/name/set`, `thread/archive`, `thread/unarchive` and `thread/delete` on saved throwaway threads in an isolated Codex store. Check names and archived filtering in `thread/list`, restoration, deletion, and what happens when a thread is still open. Save the probe in `docs/probes/`.
- Make Tauri commands call those RPCs for app-owned chats only. Validate the thread ID in Rust. Use the app's private chats directory to establish ownership of text chats and the private folder-chat record for folder chats. Keep Codex as the source for titles: prefer a nonblank `name`, then fall back to the first nonblank line of `preview`.
- Serialize chat management with open and send. A chat with a turn in flight reports busy. On successful archive or deletion, release the open conversation and clear its approval cards and session grants. On RPC failure, retain the chat entry and its record, and drop any stale connection after Archive or Delete. Keep the archive flag in the private folder record for defaults. Use Codex's archive state for both lists. Delete removes the record entry. Keep the existing 0700 directory, 0600 file and atomic write. An archive preserves the transcript in Codex.

## Screen

- The owner picked direction A. Each row has a ⋯ menu and the same actions on right-click. F2 or the menu renames, and Enter still opens the active chat. The Archived · N row opens a view with Unarchive and Delete. The Delete prompt opens under the row and names the chat. ⌘⌫ on a focused row always opens that prompt. Cancel is focused by default, Enter on Cancel or Esc dismisses it, and Tab cycles through Cancel and Delete.
- A renamed chat keeps its selection. After successful archive or deletion, take the chat off the list, move focus to a neighboring row, and switch to New chat if it was open. Show failures with enough information to retry.

## S10 follow-ups

- Refresh the MCP chip when the folder chat's Codex restarts. Keep its previous status while the refresh is pending.
- Restore the Blocked line on reopen if its data fits the existing bounded, private record. Document the live-only limit if it needs a separate store or cannot reliably attach to its turn.
- Measure the reported ~60 s first start only if there is a reproducible check that needs no reboot of the owner's Mac. Until then keep it unmeasured, separate from S10's warm 3.2 → 1.7 s result.

## Acceptance criteria

- [x] Real Codex probe verifies rename, archive, listing, unarchive and delete with isolated throwaway threads only.
- [x] Rename survives reopening and appears in text and folder lists. Older unnamed chats still show their preview.
- [x] Archive moves a saved chat to the archived list and keeps its transcript. Unarchive returns it to the active list. Delete removes it. Archive and Delete release an open chat cleanly, and the folder record uses the same permission and atomic-write checks.
- [x] Rust rejects non-app threads and busy chats. Failed RPCs preserve the local chat record. Archive and Delete release a stale connection so the next open can resume it. Tests cover ownership, existing records and concurrent open/send.
- [x] The chosen screen works with mouse and keyboard. Cancel or Esc on the Delete prompt leaves the thread unchanged. Mouse dismissal keeps focus without drawing a ring until a key press, and keyboard dismissal shows the ring immediately.
- [x] MCP status refreshes when Send starts a replacement folder-chat process. The reopen behavior of Blocked lines and the status of the cold-start measurement are recorded.

## Open follow-ups

- Blocked lines appear live only. The Codex history has no item to restore on reopen.
- The reported first start after a reboot remains unmeasured.
- Send again after a timeout hides the MCP chip while the new status loads.
- Add the first-key ring assertion after a group-heading click to the permanent WebKit suite.

See the [S12 retro](../retro/2026-12-05-s12-manage-chats.md) for the evidence and review history.

## PRs

1. Story and owner decision (#82).
2. Rust commands, isolated Codex probe and tests (#83).
3. MCP restart refresh (#84).
4. Saved-chat screen (#85) and mouse focus-ring fix (#88).
