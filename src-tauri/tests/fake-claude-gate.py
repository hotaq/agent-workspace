"""Synthetic offline stream fixture; never launches Claude."""
import json
import os
import sys
import time

mode = sys.argv[1]

def emit(value):
    print(json.dumps(value), flush=True)

if not sys.stdin.readline():
    sys.exit(1)
emit({"type": "control_response", "response": {"request_id": "init", "subtype": "success"}})
if mode == "stuck":
    time.sleep(30)
if not sys.stdin.readline():
    sys.exit(1)
if mode == "missing":
    time.sleep(30)
elif mode == "dead":
    sys.exit(1)
elif mode == "early":
    emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "private"}}})
else:
    emit({"type": "system", "subtype": "init", "session_id": "01234567-89ab-cdef-0123-456789abcdef", "model": "model-a", "cwd": os.environ["FAKE_CWD"], "tools": ["Bash"] if mode == "tools" else [], "mcp_servers": [], "plugins": [], "agents": []})
    if mode == "ok":
        emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "hello"}}})
        emit({"type": "result", "is_error": False, "result": "hello"})
    else:
        time.sleep(30)
