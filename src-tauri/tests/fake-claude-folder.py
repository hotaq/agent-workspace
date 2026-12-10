"""Synthetic offline stream fixture of a read-only folder chat; never launches Claude.

On the first user message it sends the folder init, then one `can_use_tool` request for each tool request in
FAKE_REQUESTS (a JSON list of [tool, input]); each answer the app gives is written to FAKE_LOG, one JSON per line;
then it answers with text. FAKE_PERMISSION_MODE and FAKE_TOOLS change the init to make the gate refuse it."""
import json
import os
import sys

def emit(value):
    print(json.dumps(value), flush=True)

if not sys.stdin.readline():
    sys.exit(1)
emit({"type": "control_response", "response": {"request_id": "init", "subtype": "success"}})
tools = json.loads(os.environ.get("FAKE_TOOLS", '["Read","Glob","Grep"]'))
for raw in sys.stdin:
    msg = json.loads(raw)
    if msg.get("type") != "user":
        continue
    emit({
        "type": "system",
        "subtype": "init",
        "session_id": os.environ["FAKE_SESSION_ID"],
        "model": os.environ["FAKE_MODEL"],
        "cwd": os.environ["FAKE_CWD"],
        "tools": tools,
        "mcp_servers": [],
        "plugins": [],
        "agents": [],
        "permissionMode": os.environ.get("FAKE_PERMISSION_MODE", "default"),
    })
    log = os.environ["FAKE_LOG"]
    for n, (tool, tool_input) in enumerate(json.loads(os.environ.get("FAKE_REQUESTS", "[]"))):
        emit({"type": "control_request", "request_id": f"req-{n}",
              "request": {"subtype": "can_use_tool", "tool_name": tool, "input": tool_input}})
        answer = sys.stdin.readline()
        with open(log, "a", encoding="utf-8") as f:
            f.write(answer if answer.endswith("\n") else answer + "\n")
    text = "folder:" + msg["message"]["content"]
    emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": text}}})
    emit({"type": "result", "is_error": False, "result": text})
