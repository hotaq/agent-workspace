# Retro: S13 context ring and S14 model + thinking picker (2026-12-06)

## What shipped
- **S13 (#96, #98 spec; #97 code):** the spinner beside Stop is gone; a 24 px ring in the text box shows how much of the model's context the chat has used (red from 80 % of the real share, no number inside, numbers in the tooltip). Buttons in the box went 32 → 28 px, the box 40 → 36 px (owner).
- **S14 (#101, #103 spec; #105, #108 Rust; #107 screen):** pick the model and thinking effort per chat, inside the text box (owner chose direction C). The Thinking slider is a sandstone rail with the Thoth mark as thumb (owner exception to the brand-colour rule). The pick applies from the next message, is checked against Codex's latest `model/list`, and nothing is sent without a list.
- **Process (FLOW 7):** after #97 sat waiting on an idle reviewer, review requests go with a reply expected, results live in the PR, nobody idles while waiting, and a 10-minute PR watch routine pings idle people and merges when everything passes.

## What went well
- Probing Codex before coding (token usage payload, `model/list`, `turn/start` model/effort) meant no spec had to be undone for a missing field.
- Review caught real bugs before merge: stale context reports overwriting new ones, a draft hidden when the ring appeared, a crash when the effort list changed mid-drag, and a pick sent with an already-sent message.
- Security reviews were fast and precise (lock order, fail-closed paths, env allowlist).

## What went wrong
- **Merged specs kept changing.** #96 and #101 were merged while UX/UI was still applying owner picks on the same branch; two follow-up PRs (#98, #103) were needed. → Before merging a spec PR, ask UX/UI whether owner changes are still coming; UX/UI says "final" in the PR.
- **Story numbers collided** (S13 used for both the ring and the picker). → The Engineering Lead assigns the number when the story is opened, in progress.md, before anyone names a folder or branch.
- **Dev stopped mid-task three times** on S14 Rust (the tauri-ipad "report each step" habit). The work moved to Dev 2. → Give agent-workspace tasks as one finished outcome with "do not end the turn until …".
- **Round caps were hit on #97, #105, #107.** Several blocks were edge paths found by reading source (release loops, archive with a replacement thread, list returning mid-drag). → Authors list the async edges (late replies, close/reopen, list failure, restart) in the PR self-check before sending.
- **A probe overran its prompt budget** (up to 11 of 10) when an old script without the confirmation flag ran by mistake. → Scripts that spend real prompts require an explicit flag from the first commit.

## Numbers
- Gzip JS on main: 119.97 kB before S13 → 120.89 kB after S14 (+0.9 kB). CSS 7.76 → 8.16 kB.
- No new dependencies. Rust tests: 263 → 288 (local counts reported in the PRs).

## Not checked yet
- A real run with the real Codex on the Mac after #107 (Tester is doing it with screenshots).
- The Codex auto-compact point (≈90 % per third-party sources) against the ring.
