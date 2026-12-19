# Retro: S26, memory in Claude chats (2026-12-19)
This retro covers eight merged PRs, all merged on 2026-12-19 (UTC):

| PR | What | Merge commit |
|---|---|---|
| [#259](https://github.com/hotaq/agent-workspace/pull/259) | story and probe | `b1dd93d2` |
| [#261](https://github.com/hotaq/agent-workspace/pull/261) | probe error print | `cd4e8f5a` |
| [#262](https://github.com/hotaq/agent-workspace/pull/262) | probe credential helper | `f450ba10` |
| [#263](https://github.com/hotaq/agent-workspace/pull/263) | PR 1, Rust | `83bbd1a3` |
| [#264](https://github.com/hotaq/agent-workspace/pull/264) | PR 2, suggestion cards | `61c4dad4` |
| [#266](https://github.com/hotaq/agent-workspace/pull/266) | PR 3, Memory screen | `6484ae50` |
| [#267](https://github.com/hotaq/agent-workspace/pull/267) | L8, injected Codex home | `c05b3f05` |
| [#268](https://github.com/hotaq/agent-workspace/pull/268) | PR C, real-app run | |

[#265](https://github.com/hotaq/agent-workspace/pull/265) was the UX/UI half of PR 3. It was closed as superseded by #266, which carries its commit.

## What shipped
- **Claude chats get the owner's notes, plus the owner's `~/.claude/CLAUDE.md`, as a system-prompt file.** This was owner verdict A, via `--append-system-prompt-file`.
  - The file is 0600, has a random name, and is created with `O_EXCL|O_NOFOLLOW`. It is deleted when the process exits, and leftovers are swept at launch.
  - A fresh file is written on every spawn, resume included.
  - The owner's file is read with `O_DIRECTORY|O_NOFOLLOW` + `openat` (Security L3). It is not sent if it is a link, is writable by others, is over 32 KiB, or looks like a secret.
  - The CLI's auto memory is off (`CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`).
- **Claude chats propose notes on the S11 card** (`chat://suggestion`). The scope comes from the folder stored in the Claude session. Stop or release expires the cards. The card names the engine, shows the full note and says where it goes (Security I27).
- **The Memory screen (owner direction A)** has one disclosure: the app's text, the Codex file, then the Claude file.
  - Each file shows one state line: sent, missing, empty, link, permissions, unreadable, too long, or secret.
  - A Claude file that is not sent never crosses IPC.
  - The copy is neutral to the engine. It includes the Q6 line: "Edits and deletions reach new chats only."
- **No test reads the real `~/.codex`** (#267, Security L8). `memory_preview` uses the folder the app injects at launch.

## The probe, and what changed
- **The P1 probe passed (PELICAN and CONDOR).** None of the decoys appeared, so the CLI does not read `CLAUDE.md` or `@` imports on its own. That is why the app reads and sends the owner's file itself.
- **The P2 probe (resume with changed notes) kept the session's first snapshot.** This matches Q6: edits reach new chats only.
- **Probe run 1 returned empty answers, for an unknown reason.** #261 added a masked error print (three Security rounds: L4/L5, then L6, then PASS). The next call showed `401 OAuth token revoked` on the app's account, and the owner signed in again.
  - We then found that the probe ran the real `security` binary.
  - #262 put the app's stub on PATH and denied running `/usr/bin/security` (L7). Security found nothing in the code that would read, change or delete the owner's own login (code reading only; Keychain was not opened, and the shared device-keys item was not fully ruled out).
  - The cause of the revocation is not proven.

## What went well
- **The owner chose the screen from two mock directions in one round** (A: both files at once; B: an engine switch). Then the owner approved the real-app shots with one copy fix ("…come first. They aren’t repeated here.").
- **Reviews found and closed real leaks before they shipped:**
  - #266 round 1: UX/UI flagged it, and Security confirmed that PR 3 closed an older path (since #263) where the text of a `CLAUDE.md` that is not sent (e.g. secret-looking) went to the web view even though the UI didn't show it. Now: text only when the state is `sent`.
  - #266 round 3, L9: a set-but-wrong `THOTH_DEV_CLAUDE_HOME` silently fell back to the owner's real `~/.claude`. Fixed: if the variable is set, there is never a fallback. UX/UI's real-app shots were taken only after the fix (at `54c1f810`).
  - I36 (Security asked for a release check): Dev's `cargo check --release` showed the debug hook string 0 times in the release library and 2 times in the debug control.
- **The real run proved what mocks could not:**
  - A new Claude chat in a folder answered `HERON-7` from a Memory note (M13).
  - The real card showed "Remember this for s26-prc?", the full note and "in s26-prc only". It was dismissed, so nothing was saved.
  - Relaunching with a sample `CODEX_HOME` showed the Codex state. This closed #267's surviving mutation (the launch wiring) without another call.
- **The owner's files stayed private.** The release run read only the state lines, collapsed the preview before shots, and posted no file text.

## What cost time or slipped
- **The probe used the real `security` binary** until #262. Any probe that runs the CLI must start from the app's own sandbox and helper set, not from a bare process.
- **My own condition caused L9.** I wrote that a wrong path is "otherwise ignored", and Dev built exactly that: ignored meant falling back to the real home. For a hook that swaps a private path, state the failure behaviour ("set but invalid: read nothing") in the brief.
- **Two PRs for one screen.** UX/UI opened draft #265 and Dev opened #266 on top of it. Closing #265 cost little, but one PR from the start, with UX/UI committing first, is the plan next time.
- **Dev ran tests for about 40 s while Tester held mac-lock,** because a failed `take` went unchecked. Nothing broke. Since then, everyone checks that `take` succeeded.
- **The release app cannot show the Memory states** without the owner's real file. Shots needed a debug-only hook and a separate identifier. That meant 3 extra Security rounds on #266 (5 in total).

## Gaps, stated
- **Not seen live:** the Claude states other than the owner's real one, which the release run saw as a state line only. They were seen in the debug build with sample homes (14 shots).
- **The heading said `~/.codex/AGENTS.md` even when `CODEX_HOME` points elsewhere** (Tester, low). Fixed afterwards: the preview names the folder that was read (`codexDir`).
- **Claude added "(folder: s26-prc)" into the note text it proposed.** This is the model's wording, not an app bug. The card's own destination line is correct.
- **Pre-existing, not from S26:** two processes refreshing the token at the same time could revoke one of them.
- **Flaky test:** `runtime::command::sandbox_tests::several_fast_writers_hit_the_output_limit…` is still flaky.

## Lessons
- **Rule (one):** a debug or test hook that redirects a private path must fail closed. If set but invalid, read nothing. Give it a test for set+invalid, set+valid and unset, and a release-build check that the hook is absent.
- **Habit:** when a real run would show the owner's private file, ask the owner first how to handle it. Then check state lines through accessibility, not by screenshot.
- **Habit:** one PR per screen. UX/UI commits the look first on the branch, then Dev adds the logic on the same branch.
- **Habit:** a probe that runs a CLI gets the same PATH stubs and exec denies as the app.

## Numbers
| Measure | Value |
|---|---|
| PRs merged | 8, plus 1 closed draft |
| Size (merged code PRs) | #263 +816/-66 (14 files), #264 +366/-57 (10), #266 +352/-86 (13), #267 +26/-4 (5) |
| Real Claude calls | 6 of 6, after the owner raised the cap: probe 2, diagnostic 1, probe re-run 2, real-app run 1 |
| Security rounds | #259 3, #261 3, #262 3, #263 2, #264 1, #266 5, #267 1 |
| Mutations caught (Tester) | #264 14 of 16 (P13, P15 closed in #266); #266 10 of 11 (the survivor is equivalent); #267 2 of 3 (the launch wiring, closed by the real run) |
| Tests (author) | lib 882 to 883 pass, 5 ignored (real call); vitest 866; e2e memory (WebKit) 11 |
| Shots | 14 real-app (debug, sample homes) + 4 MOCK card (web view) + 2 release-run crops |
| CI | 3/3 (web, rust, e2e WebKit) at each merge |
