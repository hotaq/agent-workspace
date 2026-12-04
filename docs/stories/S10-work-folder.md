# S10: Codex works in a folder you pick

Status: draft · Owner: Engineering Lead · PR: — · Plan step: 2 (work folder + approvals)

## Goal
The owner picks a folder for a chat, and Codex can read and edit files and run commands inside it on its own, search the web, and use the owner's MCP servers. Anything outside the folder needs the owner's Allow. Chats without a folder stay text-only, as today.

## Owner decisions (2026-12-04)
- Inside the chosen folder Codex acts without asking (edit files, run commands). It asks (an Allow / Decline card) only to go outside it.
- Commands have no network.
- Web search is on. The owner's MCP servers from their Codex config are on (Security reviews the mechanism; the app shows which servers are on).

## Engineering Lead defaults (change on request)
- The folder belongs to one chat. A new chat offers the last folder used; "No folder" keeps today's text-only mode.
- Folders that are never allowed: `/`, the home folder itself, `~/.ssh`, `~/.codex`, `~/Library`, the app's own data folder, and any folder above them.
- Still off in every chat: hooks, plugins, apps, browser and computer use, image generation, Codex memories, the login-shell snapshot.
- Every command, its output, and every file change shows in the chat as it happens. Nothing runs that the owner can't see afterwards.

## Probe first (Dev 2, real Codex 0.169.0, `docs/probes/s10-*.py`)
1. `thread/start` with `cwd` = the folder, `sandbox` = `workspace-write`, network off, `approvalPolicy` = `on-request`. Check:
   - What does `config/read` report?
   - Does macOS block a write outside the folder and network from a command? Does Codex then ask (approval request shape)?
2. Item events for commands (output streaming, exit code) and file changes (diff), and the order they arrive in.
3. Web search: the setting name, and the item it streams.
4. MCP: how a tool call appears, whether it asks for approval or elicitation, and what `config/read` shows per server.
5. Resume a folder chat after restart: is `cwd` kept? How does the saved-chats list tell folder chats from other Codex threads? Today it keeps only `cwd` = the app folder.
6. Stop during a running command: is the process killed?

## Acceptance criteria
- [ ] New chat: pick a folder or "No folder"; the never-allowed folders are refused with a reason
- [ ] In a folder chat Codex edits a file and runs a command without asking; both show in the chat (command, output, exit code, diff)
- [ ] A write outside the folder or a network use is blocked, or asks with an Allow / Decline card; Decline is the default for Esc and when the chat closes
- [ ] Web search works and shows what it searched
- [ ] The owner's MCP servers are listed for the chat; their tool calls show in the chat
- [ ] Stop ends a running command
- [ ] Text-only chats behave exactly as in S8/S9 (existing tests unchanged)
- [ ] A saved folder chat reopens in the same folder after restart
- [ ] Security review passes on the engine PR

## PRs (FLOW 6E, by layer)
1. Probe + results in this story (Dev 2). Docs: CI + Engineering Lead.
2. Engine (Rust): folder per chat, settings, approval requests forwarded instead of declined, activity events. CI + Tester + Security.
3. Screens: folder picker, activity items, approval card. UX/UI shows the owner 2–3 directions before code (skill `ui-direction-review-with-owner`); Dev 2 does the logic, UX/UI the look. CI + Tester + UX/UI.

## Out of scope
- Network for commands (later, behind its own card)
- Changing a chat's folder after it starts
- Several folders in one chat
- Memory and standing instructions (plan step 3)

## Tasks
- [ ] Dev 2: probe (after #60)
- [ ] Security: review this plan before the engine PR
- [ ] UX/UI: 2–3 directions for picker, activity, card

## Numbers
| Measure | Value | Source |
|---|---|---|

## Reviews
| Reviewer | Result | Commit | Link |
|---|---|---|---|

## Log
- 2026-12-04: created (draft) by Engineering Lead with the owner's three decisions.
