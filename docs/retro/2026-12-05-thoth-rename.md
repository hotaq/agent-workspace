# Retro: Thoth rename and Finder/Dock launch (2026-12-05)

## What happened

- **The rename preserved saved chats.** The owner chose the Thoth Pylon brand. Keeping the app identifier and executable name let the renamed app list and reopen the same saved test chat, including its original messages. [Brand PR and QA (#73)](https://github.com/hotaq/agent-workspace/pull/73)
- **The `.app` bundle expanded a display-name change into a launch change.** Packaging was needed for the Dock icon. Opening the bundle through Finder or Dock uses the `launchd` environment, whose `PATH` can omit the directories where a Terminal session finds Codex and Node. The Lead split Finder/Dock support into #77 and documented Terminal launch for #73. [Brand PR (#73)](https://github.com/hotaq/agent-workspace/pull/73) · [Finder/Dock PR (#77)](https://github.com/hotaq/agent-workspace/pull/77)
- **A locked Mac held up the rename merge.** Bundle metadata and macOS icon lookups were already available. The agreed evidence still included a real release-window screenshot, which had to wait for the display to unlock. The #77 smoke run supplied that screenshot and showed `Codex · Ready`. The window and bundle icon were verified separately. [Merge note](https://github.com/hotaq/agent-workspace/pull/73)
- **The launcher fix had real Mac evidence.** It resolves Codex and Node from trusted paths, keeps the child environment minimal and avoids starting a login shell. The release smoke test opened `Thoth.app` through LaunchServices and confirmed that a chat could be created and the list loaded. [Launch evidence (#77)](https://github.com/hotaq/agent-workspace/pull/77)
- **Two WebKit flakes delayed unrelated PRs.** On #72 the search fade hit a 69 ms gap against a 55 ms ceiling, then passed at 45 ms on the same commit. #74 allows one CI interval above 55 ms with an 85 ms hard cap. On #73 the 120 ms fade produced one frame sample against a minimum of two, with 113/79 ms gaps. The rerun got four samples. #78 added a bounded warm-up and one clock for frame and event timestamps while keeping the two-sample minimum. The reruns point to CI timing variability, with a measurement issue also possible in the second case. [Gap flake (#74)](https://github.com/hotaq/agent-workspace/pull/74) · [Sample-count flake (#78)](https://github.com/hotaq/agent-workspace/pull/78)

## Numbers

| Measure | Before | After |
|---|---|---|
| Thoth web bundle (#73) | JS 326.38 kB, CSS 20.51 kB | JS 327.07 kB, CSS 20.85 kB |
| Release executable on the same Mac baseline (#77) | 3,817,808 B | 3,851,248 B (+33,440 B), launch lookup median 0.254 ms |
| WebKit gap check (#74) | #72 first run failed at 69 ms | 4/4 runs passed, including one 63 ms interval |
| WebKit sample check (#78) | #73 first run failed with 1 search sample | 4/4 runs passed, with 7–8 search samples and a 42 ms maximum across targets |

## Lessons

1. **Agree on visual evidence before review.** List each required capture and its source in the PR. Use WebKit video for web visuals and bundle metadata for package identity. If a real macOS window or Dock capture is required, book a short unlocked Mac slot before review.
2. **Treat `.app` packaging as a launch change.** State which launch routes the PR supports. Before claiming Finder/Dock support, open the release bundle through LaunchServices with the default GUI environment and verify Codex starts, the chat list loads and a chat opens. Split the launcher fix from branding when those routes have separate acceptance checks.
3. **Keep timing checks strict enough to catch a regression.** On a failure, rerun the same SHA and record the CSS duration, sample count and frame gaps. Warm up the sampler and use one clock for event boundaries. Keep a minimum sample count and hard gap ceiling, and replay the old failure plus a synthetic stall before changing CI tolerance.
