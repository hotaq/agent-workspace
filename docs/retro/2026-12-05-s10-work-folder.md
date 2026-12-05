# Retro: S10 work folder and approvals (2026-12-05)

## What happened

- **Codex's scoped permissions gave the owner useful control.** The owner chose edits and commands inside the selected folder, with approval for eligible paths outside it. Probes on Codex 0.169.0 showed that ordinary command approval removed the sandbox, and that interrupting a turn left its command running. A grant for an exact path kept the sandbox in place. Those results led to scoped cards and explicit command cleanup. An MCP probe later resolved the question of prompts without a turn ID before cards shipped. [Plan and probes (#68)](https://github.com/hotaq/agent-workspace/pull/68) · [Engine (#72)](https://github.com/hotaq/agent-workspace/pull/72) · [MCP probe (#76)](https://github.com/hotaq/agent-workspace/pull/76)
- **Reviews caught risks while the work was still split by layer.** The plan and folder checks landed separately. Security cleared the plan and engine on round two, and passed the screens and the history/MCP PR on round one. The extra checks covered paths beneath denied folders, approvals tied to the right turn, and the names and statuses the UI receives for MCP. [Folder checks (#67)](https://github.com/hotaq/agent-workspace/pull/67) · [Engine approvals (#75)](https://github.com/hotaq/agent-workspace/pull/75) · [Screens (#76)](https://github.com/hotaq/agent-workspace/pull/76) · [History and MCP (#80)](https://github.com/hotaq/agent-workspace/pull/80)
- **Four large delivery PRs reached the two-round review cap.** The Lead had to rule on what to fix before merge or move forward in #72 (Stop tracking), #75 (signals and turn ownership), #76 (approval status, command output and list timing) and #80 (interrupted commands in history). Review replies and rulings crossed, which made it harder to track which changes were still due before the next push. [#72](https://github.com/hotaq/agent-workspace/pull/72) · [#75](https://github.com/hotaq/agent-workspace/pull/75) · [#76](https://github.com/hotaq/agent-workspace/pull/76) · [#80](https://github.com/hotaq/agent-workspace/pull/80)
- **The brief misstated the owner's approval-card choice.** The owner chose to keep typing while a card waits. Sending the message declines the request and passes the message to Codex as the reason. The Lead's brief gave the team a different instruction, so the design and implementation had to be reconciled with the original pick. [Owner decision](../decisions.md) · [Screens (#76)](https://github.com/hotaq/agent-workspace/pull/76)
- **The shared Mac and the pause interrupted real-app checks.** A locked screen held up window evidence while CI and probes could still run. When the owner paused the round, the team parked the MCP design and left PR 4 unstarted. The real #76 card was captured in a throwaway folder, and PR 4 started only after the Lead confirmed its scope. [Real-app check (#76)](https://github.com/hotaq/agent-workspace/pull/76) · [PR 4 scope (#80)](https://github.com/hotaq/agent-workspace/pull/80)

## Numbers

| Measure | Before | After |
|---|---|---|
| Release binary, engine approvals (#75) | 3,420,640 B | 3,586,656 B (+166,016 B) |
| Release binary, screen and native folder dialog (#76, separate build pair) | 3,586,640 B | 3,769,456 B (+182,816 B) |
| Final CI web bundle (#80) | JS 352.03 kB, CSS 26.91 kB | JS 357.77 kB, CSS 28.36 kB |
| Final CI tests (#80) | Web 367, Rust 193 passed + 1 ignored, WebKit 25 | Web 382, Rust 200 passed + 1 ignored, WebKit 27 |
| New folder chat on warm Codex 0.169.0, one MCP server (#80) | 3.2 s | 1.7 s |

CI compares the #80 base with its merged head. The reported ~60 s first start after a reboot was not measured. [Base CI](https://github.com/hotaq/agent-workspace/actions/runs/47509827837) · [Final CI](https://github.com/hotaq/agent-workspace/actions/runs/47514619717) · [Warm-start probe and open follow-ups](../stories/S10-work-folder.md#open-follow-ups)

## Lessons

1. **Probe permission and process behavior before choosing the design.** On the pinned Codex version, check what a grant permits, what remains blocked and what actually exits on Stop. Link the probe to the decision and carry each relevant case into the engine's tests.
2. **Give each large PR its own acceptance boundary.** Before coding, split work by what can be accepted independently. Put the owner's exact interaction in the story and turn it into a test before handing it off. For an approval card, test typing, sending to decline, and where the message goes.
3. **Make the PR the handoff record.** Post one SHA, the remaining blocks and the Lead's rulings in one PR comment before starting the next round. Name the evidence that needs an unlocked Mac and its owner. At a pause, record that checkpoint and wait for an explicit restart before picking up deferred work.
