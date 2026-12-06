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
emit({"type": "control_response", "response": {"request_id": "init", "subtype": "error" if mode == "control-error" else "success"}})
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
    if mode.startswith("interrupt-") and turn == 1:
        init()
        emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "started"}}})
        request = json.loads(sys.stdin.readline())
        if request.get("type") != "control_request" or request.get("request", {}).get("subtype") != "interrupt":
            sys.exit(2)
        if mode == "interrupt-timeout":
            time.sleep(30)
        else:
            request_id = "wrong" if mode == "interrupt-wrong-id" else request.get("request_id")
            subtype = 42 if mode == "interrupt-malformed" else "error" if mode == "interrupt-rejected" else "success"
            result = {"type": "result", "subtype": "error_during_execution", "is_error": True, "errors": ["discard"]}
            if mode == "interrupt-result-first":
                emit(result)
            emit({"type": "control_response", "response": {"request_id": request_id, "subtype": subtype}})
            if mode == "interrupt-delayed-result":
                time.sleep(5.3)
            if mode == "interrupt-flood":
                for _ in range(4097):
                    emit({"type": "stream_event", "event": {"type": "message_delta"}})
                time.sleep(30)
            if subtype == "success" and mode not in ("interrupt-wrong-id", "interrupt-result-first"):
                emit(result)
        continue
    if mode == "descendant" and turn == 1:
        if os.fork() == 0:
            time.sleep(1)
            with open(os.environ["FAKE_MARKER"], "w", encoding="utf-8") as marker:
                marker.write("alive")
            os._exit(0)
        init(["Bash"])
        time.sleep(30)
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
