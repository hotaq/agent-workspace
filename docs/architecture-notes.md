# Architecture notes from reading OpenBot

What we learned by reading OpenBot's source (a local clone at commit 5bc376e). This is a summary of ideas in our own words. **No code was copied**, and none may be: OpenBot uses the PolyForm Noncommercial license.

Points marked *(skimmed)* were only read briefly and need a closer look before we design our own version.

## 1. The model loop is not hand-written
OpenBot does not write its own "call the model, run tools, call again" loop. It hands that to the Claude Agent SDK (and to provider drivers for other model vendors). Its own code is the layer around the loop.

**For us:** start on an existing agent SDK too, and spend our effort on the layer around it.

## 2. A mailbox per agent, drained one turn at a time
Messages for an agent (from the user, from other agents, from timers) go into a queue with separate lanes. A scheduler takes one item at a time and runs one turn of the agent, so two turns of the same agent never overlap.

**For us:** a simple queue per agent plus one worker is enough for the MVP. Lanes and priorities can come later.

## 3. The prompt is assembled from parts
Each turn's instructions are built from the agent's profile, its instruction file, saved memories, and the list of skills it can use.

**For us:** keep these as separate files or records, and build the prompt in one place so it is easy to test.

## 4. The app's own tools are offered over MCP
OpenBot's own features (messages to other agents, memory, routines, and so on) reach the model as tools through an MCP server, next to any outside MCP servers.

**For us:** expose our tools the same way, so any MCP-capable SDK can use them.

## 5. A finish check before ending a turn *(skimmed)*
After the agent answers, a second, smaller model call checks whether the request was really finished. The verdict is one of: done, continue, needs the user, blocked, or waiting. If the work is not finished, the agent is told what is missing and keeps going.

**For us:** a cheap way to stop agents from quitting halfway. Worth trying early.

## 6. Memory review and context compaction *(skimmed)*
- Memory review: a background pass reads recent messages and decides what is worth saving as lasting memory.
- Context compaction: when the conversation fills about 80% of the model's context window, older parts are summarized so the work can continue.

**For us:** compaction may come from the SDK; memory review is a later feature.

## Not looked at yet
Routines and scheduling, chat channel bridges, the desktop UI, permissions and approvals.
