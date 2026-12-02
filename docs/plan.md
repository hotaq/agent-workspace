# Plan

Milestones are small and each ends with something that runs and is tested. Defaults marked in `decisions.md` can still change when the owner answers the open questions in `BRIEF.md`.

## M1: one agent that finishes a task from the CLI
Goal: `aw run "<task>"` starts one agent, runs it through the Claude Agent SDK until it answers, and prints the answer. `aw chat` keeps a conversation going.

Parts:
1. **Agent folder.** Each agent lives in `~/.agent-workspace/agents/<name>/` with `agent.json` (name, description, model) and `AGENTS.md` (its instructions). `aw init <name>` creates one.
2. **Prompt builder.** A pure function that builds the system prompt from the profile, `AGENTS.md`, saved memories (empty in M1), and the skill list (empty in M1). Unit tested.
3. **Mailbox.** One queue per agent and one worker, so two turns of the same agent never run at the same time. Unit tested, including two messages sent at once.
4. **Model adapter.** A small interface (`runTurn(prompt, messages) → events`) with one real implementation on the Claude Agent SDK and one fake for tests. Tests never call the real model.
5. **Tools.** The SDK's file tools limited to the agent's own folder; shell tools off by default. Our own tools are served over MCP from the start (first one: `current_time`) so later tools plug in the same way.
6. **CLI.** `aw init`, `aw run`, `aw chat`. Exit codes documented.
7. **CI.** GitHub Actions: install, typecheck, unit tests on every PR.

Done when: unit tests pass in CI; one real run on this Mac (`aw run "what time is it?"`) uses the `current_time` tool and answers; numbers in the PR (install size, test time, CLI start time); Tester and Security have signed off.

## M2: memory
Saved memories in SQLite (`node:sqlite`), a `remember` / `recall` tool pair, memories added to the prompt.

## M3: finish check
After an answer, a second short model call decides done / continue / needs the user / blocked. If not done, the agent continues with what is missing.

## M4: routines
Run a saved task on a schedule (cron-like), results written to a log.

## M5: one chat channel
Discord or LINE (owner decides), messages go into the agent's mailbox.

## M6: several agents
Agents can send work to each other through their mailboxes.
