# Retro: S28, memory the model manages (2026-12-21)
This retro covers the S28 PRs. Merge dates are UTC.

| PR | What | Merged | Merge commit |
|---|---|---|---|
| [#285](https://github.com/hotaq/agent-workspace/pull/285) | story (docs only) | 2026-12-19 | `a837fae7` |
| [#286](https://github.com/hotaq/agent-workspace/pull/286) | mocks, direction A + round 2 states (docs only) | 2026-12-19 | `9bf9e061` |
| [#287](https://github.com/hotaq/agent-workspace/pull/287) | PR 1, model memory store, index and tool handlers | 2026-12-19 | `c9ddf969` |
| [#288](https://github.com/hotaq/agent-workspace/pull/288) | probe, Codex dynamic tools (0 real calls) | 2026-12-19 | `0fee2e1f` |
| [#290](https://github.com/hotaq/agent-workspace/pull/290) | PR 2, Claude wiring for the memory tools | 2026-12-19 | `49c85975` |
| [#291](https://github.com/hotaq/agent-workspace/pull/291) | PR 3, memory tools for Codex text chats (switch off) | 2026-12-19 | `2e1b715f` |
| [#292](https://github.com/hotaq/agent-workspace/pull/292) | PR 3b, memory tools for Codex folder chats (switch off) | 2026-12-19 | `a98390f8` |
| [#293](https://github.com/hotaq/agent-workspace/pull/293) | PR 4, UI and switch on | 2026-12-21 | `236290bf` |

## What shipped
- **Claude and Codex chats can save to memory themselves.** The memory tools are on for both engines.
- **"Saved to memory · Undo" line** in the reply for each save.
- **"from file or web" tag** on a memory that came from a file or a web page, with "Keep as mine".
- **All-chats question as one flat line (owner design A).** It has [Cancel] as the default and [Save]; Esc cancels. Chats with no folder get one muted warning line.
- **The Memory page has a section for memories the model saved.** It also asks "Delete this memory?" before deleting one.
- **Copy:** "note" became "memory" across the app.
- **Hidden characters are stripped from memory text.** This covers invisible format characters, variation selectors, tag characters and Hangul fillers. Line and paragraph separators (and NEL) become a space. Emoji joiners stay only between emoji, and FE0F stays only for emoji presentation (for example ™ and keycaps). A memory that is empty after stripping is refused.

## The real runs
- **5 real engine calls in all.** The budget was 3; the owner approved 2 more for the design A screenshots.
- **The first Claude call found a regression.** The chat closed at once ("Claude closed this chat").
  - Cause: the memory branch of the Claude arguments lacked `--disable-slash-commands`.
  - So init reported 43 slash commands and 15 skills, the folder check refused it and the child was stopped.
  - Fixed in `cb1bf543`.
- **Design A run:** call 1 was Save; the line turned into "Saved to memory for all chats … Undo" and the note was in the store. Call 2 was Cancel; the line showed "Cancelled" and nothing was written.
- **Security's last review was at `cb1bf543`.** The 2 design A commits (`2d354c63`, `d521f93f`) were UI only and merged without a Security re-check. Security skimmed them after merge and found nothing new: Cancel is still the default, Esc cancels, there is no Edit, and Save keeps Rust's text.
- **Cleanup:** both design A calls ran first, then one cleanup. In-app Undo could not be reached (the window was on another Space), so Dev closed the test app and removed the test chat, its two transcript files and the test note by hand. The owner's existing memory was untouched.

## What went well
- **Security and Tester found the same class of hidden-character gaps** (L1, then L2/I3) and both were fixed in the PR, with rejects for memories that are empty after stripping.
- **The owner saw the real app before merge**, which caught the All-chats card that mock shots had passed.
- **Three design options came back in one round** (A, B, C, each at 1200 and 420 px), and the owner picked in one answer.

## What cost time or slipped
- **e2e failed 7/198 at first** because tests still used the old "note" labels. Fixed without weakening asserts.
- **A #293 regression reached the real app** (the slash-commands flag). Unit tests did not cover the memory branch's argument list against the folder init check.
- **The bordered All-chats card passed mock review but the owner rejected it in the real app.** It was too big, its frame looked wrong, and it showed in an odd place. This cost one redesign round and 2 extra real calls.
- **Agents touched the owner's windows twice.** Once, text was typed into the owner's browser by a desktop-scope type. Later, two focus clicks were sent to one screen point after the owner switched to a fullscreen Space; they most likely landed on the owner's browser (not confirmed). No text was typed.
- **Tester failed round 1 of design A on accessibility.** The group had no description link to the note and warning, and one button label was wrong. It was fixed in one round.

## Gaps, stated
- **Steps and text are not yet in real-time order.** Steps still render above the reply text, and a resolved memory line sits at the end of the reply. The next PR fixes this (owner decision 2026-12-21).
- **At 420 px a resolved memory line cuts the note with "…".** This is left for the ordering PR.
- **Follow-ups:**
  - Security I1 (Info, not blocking): the memory row shares Codex's notification channel.
  - Security I2 (Info, not blocking): the backend accepts edited text on a model card.
  - Security I4 (Info, not blocking): Mongolian and Khmer invisible marks.
  - UX/UI: 28 px mini buttons, hover-only icons at 420 px, and the note icon that sits a few px high at 1200 px.
- **#292 L1** was closed by the `0547e99` probe doc.

## Lessons
- **Rule (one):** each engine branch that adds CLI arguments needs a test that its init still passes the folder check. A real call should not be the first place this shows up.
- **Habit:** for any new confirm UI, show the owner a real-app shot before the review round closes, not after.
- **Habit:** use only background input sent to the agent's own app pid. Never use desktop-scope clicks or typing while the owner is on the machine.

## Numbers
| Measure | Value |
|---|---|
| Real engine calls | 5 (budget 3 + 2 owner-approved) |
| Bundle JS, design A change | 459.43 → 459.18 kB (gzip 142.84 → 142.82) |
| Bundle CSS, design A change | 63.83 → 64.70 kB (gzip 11.62 → 11.76) |
| vitest at merge | 915/915 |
| Review rounds on design A | Tester 2, UX/UI 2 + real-app check |
