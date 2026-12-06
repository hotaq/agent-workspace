"""Synthetic offline stream fixture; never launches Claude."""
import json
import os
import sys
import time

mode = sys.argv[1]

def emit(value):
    print(json.dumps(value), flush=True)

def init(tools=()):
    emit({"type": "system", "subtype": "init", "session_id": "01234567-89ab-cdef-0123-456789abcdef", "model": "model-a", "cwd": os.environ["FAKE_CWD"], "tools": list(tools), "mcp_servers": [], "plugins": [], "agents": []})

if not sys.stdin.readline():
    sys.exit(1)
emit({"type": "control_response", "response": {"request_id": "init", "subtype": "success"}})
if mode == "stuck":
    time.sleep(30)
for turn, _ in enumerate(sys.stdin, start=1):
    if mode == "missing":
        time.sleep(30)
    if mode == "dead" or (mode == "dead-second" and turn == 2):
        sys.exit(1)
    if mode == "early":
        emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "private"}}})
        continue
    if turn == 1:
        init(["Bash"] if mode == "tools" else [])
    elif mode == "repeat-ok":
        init()
    elif mode == "repeat-bad":
        init(["Bash"])
    emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": f"hello-{turn}"}}})
    if mode == "late-init":
        init()
    if mode == "tool-middle":
        emit({"type": "stream_event", "event": {"type": "content_block_start", "content_block": {"type": "tool_use"}}})
    if mode == "stream-delay":
        time.sleep(1)
    emit({"type": "result", "is_error": False, "result": f"hello-{turn}"})
