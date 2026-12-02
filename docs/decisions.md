# Decisions

Date | Who decided | Decision | Why | Reference

| Date | Who | Decision | Why | Ref |
|---|---|---|---|---|
| 2026-12-02 | Owner | Build our own agent bot like OpenBot and keep adding good ideas from others; not a full clone | Owner's goal | BRIEF |
| 2026-12-02 | Owner (via Lucifer) | Private GitHub repo `hotaq/agent-workspace`; license chosen later | Easy to make public later | PR #1 |
| 2026-12-02 | Engineering Lead, **default until the owner confirms** | TypeScript on Node 24 (ESM), no native dependencies | The Claude Agent SDK is TypeScript-first; the team already works in TS; Node 24 has built-in SQLite (`node:sqlite`) | plan.md |
| 2026-12-02 | Engineering Lead, **default until the owner confirms** | CLI first; chat channel later (Discord proposed) | Smallest thing that can be tested end to end | plan.md |
| 2026-12-02 | Engineering Lead, **default until the owner confirms** | Claude only, through the Claude Agent SDK; sign-in from the existing Claude login or `ANTHROPIC_API_KEY` in the environment, never stored in the repo | Smallest setup; other models can be added behind the same adapter | plan.md |
| 2026-12-02 | Engineering Lead, **default until the owner confirms** | All data stays on this computer under `~/.agent-workspace/` | Private by default | plan.md |
