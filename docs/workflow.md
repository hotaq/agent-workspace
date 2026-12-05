# How we work

Our own small version of a story-based workflow (idea from the BMAD Method, written our own way). Every piece of work is a **story**: one file, one pull request, one clear "done".

## Where things live
| File | What it holds | Who updates it |
|---|---|---|
| `docs/BRIEF.md` | Why the project exists, what the owner wants | Engineering Lead |
| `docs/plan.md` | The steps (epics) in order | Engineering Lead, owner approves |
| `docs/progress.md` | **One table with every story and its status. Check here first.** | Whoever changes a story's status |
| `docs/stories/S<n>-<name>.md` | One story: goal, acceptance criteria, tasks, numbers, reviews, log | Owner of the current status |
| `docs/decisions.md` | Every decision, who made it, and why | Engineering Lead, same day |
| `docs/ideas.md` | Ideas taken from other projects | Whoever proposes the idea |

## Story status
`draft` → `ready` → `in-progress` → `review` → `done`

| Status | Means | Who moves it on |
|---|---|---|
| draft | Engineering Lead wrote it; the owner has not approved it | Owner says go → `ready` |
| ready | Approved; nobody has started | Dev starts work → `in-progress` |
| in-progress | Dev works on a branch | Dev opens the PR → `review` |
| review | Tester (and Security or UX/UI when needed) check the PR | Engineering Lead merges → `done` |
| done | Merged; screenshot sent to the owner | — |

Also: `blocked` (write why and who can unblock it) and `dropped` (write why).

## Rules
1. **One story at a time.** The next story stays `draft` until the owner has seen the last one.
2. A story file is written before any code. Acceptance criteria must be checkable (a test, a number, or a screenshot).
3. Each status change updates both the story file's log and `docs/progress.md`, in the same PR when possible.
4. Numbers come from CI; Mac-only numbers (memory of the running app) are measured once and noted.
5. Reviewers write their result as a PR comment only (no commits to the branch). A reviewer who works read-only sends the result to the Engineering Lead, who posts it. The Engineering Lead fills the story's "Reviews" rows in the docs PR that closes the story.
6. Only the Engineering Lead merges.

## Roles
| Role | Does |
|---|---|
| Owner | Approves stories, decides open questions, reviews screenshots |
| Engineering Lead | Writes stories, keeps `progress.md` and `decisions.md` current, merges |
| UX/UI | Screens and flows for stories with UI; also writes visual-only code (CSS, tokens, colours, spacing, Thai copy, markup without logic) in its own PRs. Reviewed by Tester + Dev 2 (code) + owner (screenshots); never reviews its own code |
| Dev 2 | Builds the story on a branch, fills in tasks and numbers; owns state, events, logic tests, Rust and app permissions. Mixed work: Dev 2 does the logic first, UX/UI styles it in the next PR |
| Tester | Checks acceptance criteria and numbers; performance regressions count as bugs |
| Security | Reviews stories that touch files, permissions, processes, or outside data |

## Watch WebKit test videos

Open the CI run in GitHub Actions and download `e2e-videos-<attempt>` under **Artifacts**. Unzip it and open a `.webm` file in a browser. Videos are kept for seven days. Tests tagged `@motion` always keep their videos. The other tests keep them on failure.

To record locally, run `npm run e2e -- --project=webkit-motion` and open the videos under `test-results/`. Before triggering an animation, the test waits for two consecutive frame intervals at or below 55 ms, with a 2 s timeout. The log shows each animation's duration, count of at least two sampled frames and gaps, including the partial interval at the end. Local gaps must stay at or below 55 ms. CI allows one gap above 55 ms per animation for runner jitter. Two slow gaps or any gap above 85 ms fail the test. CI runs these tests on one worker after the other WebKit tests. Read the gaps in the log to judge pacing, since the video has its own capture rate.
