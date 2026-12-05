# S12: Manage chats

Status: in-progress · Owner: Engineering Lead · Plan step: saved chats

## Goal

Rename, archive, restore or permanently delete a saved text or folder chat from the app. Close the S10 follow-ups that can be verified on the current Mac.

## Rust first

- Probe Codex 0.169.0 `thread/name/set`, `thread/archive`, `thread/unarchive` and `thread/delete` on saved throwaway threads in an isolated Codex store. Check names and archived filtering in `thread/list`, restoration, deletion, and what happens when a thread is still open. Save the probe in `docs/probes/`.
- Make Tauri commands call those RPCs for app-owned chats only. Validate the thread ID in Rust. Use the app's private chats directory to establish ownership of text chats and the private folder-chat record for folder chats. Keep Codex as the source for titles: prefer a nonblank `name`, then fall back to the first nonblank line of `preview`.
- Serialize chat management with open and send. A chat with a turn in flight reports busy. On successful archive or deletion, release the open conversation and clear its approval cards and session grants. On RPC failure, keep the chat and its record. Mark archives in the private folder record so they can be restored. Delete removes the record entry. Keep the existing 0700 directory, 0600 file and atomic write. An archive preserves the transcript in Codex.

## Screen

- The owner picked direction A. Each row has a ⋯ menu and the same actions on right-click. F2 or the menu renames, and Enter still opens the active chat. The Archived · N row opens a view with Unarchive and Delete. The Delete prompt opens under the row and names the chat. ⌘⌫ on a focused row always opens that prompt. Cancel is focused by default, Enter on Cancel or Esc dismisses it, and Tab cycles through Cancel and Delete.
- A renamed chat keeps its selection. After successful archive or deletion, take the chat off the list, move focus to a neighboring row, and switch to New chat if it was open. Show failures with enough information to retry.

## S10 follow-ups

- Refresh the MCP chip when the folder chat's Codex restarts. Keep its previous status while the refresh is pending.
- Restore the Blocked line on reopen if its data fits the existing bounded, private record. Document the live-only limit if it needs a separate store or cannot reliably attach to its turn.
- Measure the reported ~60 s first start only if there is a reproducible check that needs no reboot of the owner's Mac. Until then keep it unmeasured, separate from S10's warm 3.2 → 1.7 s result.

## Acceptance criteria

- [ ] Real Codex probe verifies rename, archive, listing, unarchive and delete with isolated throwaway threads only.
- [ ] Rename survives reopening and appears in text and folder lists. Older unnamed chats still show their preview.
- [ ] Archive moves a saved chat to the archived list and keeps its transcript. Unarchive returns it to the active list. Delete removes it. Archive and Delete release an open chat cleanly, and the folder record uses the same permission and atomic-write checks.
- [ ] Rust rejects non-app threads and busy chats. Failed RPCs leave the app state unchanged. Tests cover ownership, existing records and concurrent open/send.
- [ ] The chosen screen works with mouse and keyboard. Cancel or Esc on the Delete prompt leaves the thread unchanged.
- [ ] MCP status refreshes after restart. The reopen behavior of Blocked lines and the status of the cold-start measurement are recorded.

## PRs

1. Story (CI only).
2. Rust, probe and tests (CI, Tester, Security).
3. Owner-approved screen and applicable S10 follow-ups (CI, Tester, Security and UX/UI for the screen). Split the S10 follow-ups if they can be reviewed independently.
