"""Fake Claude CLI for one S34 run; never launches Claude. argv[1] is the case, FAKE_PID_FILE gets this process id."""
import json
import os
import sys
import time

case = sys.argv[1]
with open(os.environ["FAKE_PID_FILE"], "w", encoding="utf-8") as f:
    f.write(str(os.getpid()))


def emit(value):
    print(json.dumps(value), flush=True)


def stream(event):
    emit({"type": "stream_event", "event": event})


def model_request():
    """One model request, the way the CLI streams it"""
    stream({"type": "message_start", "message": {"usage": {"input_tokens": 10, "cache_read_input_tokens": 20, "cache_creation_input_tokens": 30}}})
    stream({"type": "message_delta", "usage": {"output_tokens": 5}})


if not sys.stdin.readline():
    sys.exit(1)
emit({"type": "control_response", "response": {"request_id": "init", "subtype": "success"}})
for raw in sys.stdin:
    message = json.loads(raw)
    if message.get("type") != "user":
        continue
    emit({"type": "system", "subtype": "init", "session_id": os.environ["FAKE_SESSION_ID"], "model": "model-a", "cwd": os.environ["FAKE_CWD"],
          "tools": ["Bash"] if case == "offers_tool" else [], "mcp_servers": [], "plugins": [], "agents": []})
    if case == "hang":
        time.sleep(30)
    if case != "silent":
        model_request()
    if case == "twice":
        model_request()
    if case == "uses_tool":
        stream({"type": "content_block_start", "content_block": {"type": "tool_use"}})
    answer = "read: " + message["message"]["content"]
    stream({"type": "content_block_delta", "delta": {"type": "text_delta", "text": answer}})
    emit({"type": "result", "is_error": False, "result": answer})
