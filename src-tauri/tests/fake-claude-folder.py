"""Synthetic offline stream fixture of a folder chat; never launches Claude.

On the first user message it sends the folder init, then one `can_use_tool` request for each tool request in
FAKE_REQUESTS (a JSON list of [tool, input] or [tool, input, tool_use_id]; a null id sends none); each answer the app
gives is written to FAKE_LOG, one JSON per line; an Edit or Write that is allowed writes its `content` to its
`file_path` (the real tool would); then it answers with text. FAKE_PERMISSION_MODE and FAKE_TOOLS change the init to make the gate refuse it.
FAKE_CTL_LOG records each control request of the app (and a TURN line per message) and the fake answers it success.
FAKE_DIE makes it exit at once, before it answers the app's initialize request (a CLI that does not start)."""
import json
import os
import sys
import time

def emit(value):
    print(json.dumps(value), flush=True)


def ctx_answer(msg):
    """The CLI's answer to the app's `get_context_usage` (S25 PR 1b), shaped like Probe P's: FAKE_CTX is a JSON object for the body,
    "none" for no answer at all, "error" for an error answer. The request is counted in FAKE_CTX_LOG (if set), never in FAKE_CTL_LOG."""
    log = os.environ.get("FAKE_CTX_LOG")
    if log:
        with open(log, "a", encoding="utf-8") as f:
            f.write(json.dumps(msg) + "\n")
    time.sleep(float(os.environ.get("FAKE_CTX_DELAY_SECS", "0")))
    mode = os.environ.get("FAKE_CTX", "")
    if mode == "none":
        return
    if mode == "error":
        emit({"type": "control_response", "response": {"request_id": msg.get("request_id"), "subtype": "error", "error": "no"}})
        return
    body = json.loads(mode) if mode else {"totalTokens": 2796, "maxTokens": 1000000, "rawMaxTokens": 1000000, "autoCompactThreshold": 967000}
    emit({"type": "control_response", "response": {"request_id": msg.get("request_id"), "subtype": "success", "response": body}})


def is_ctx(msg):
    return msg.get("type") == "control_request" and msg.get("request", {}).get("subtype") == "get_context_usage"

if os.environ.get("FAKE_DIE"):
    sys.exit(1)
if not sys.stdin.readline():
    sys.exit(1)
emit({"type": "control_response", "response": {"request_id": "init", "subtype": "success"}})
tools = json.loads(os.environ.get("FAKE_TOOLS", '["Read","Edit","Write","Glob","Grep"]'))
for raw in sys.stdin:
    msg = json.loads(raw)
    if is_ctx(msg):
        ctx_answer(msg)
        continue
    if msg.get("type") == "control_request":
        # a control request of the app (the Thinking level, S23) is not a turn: it is recorded in FAKE_CTL_LOG (if set) and answered
        ctl_log = os.environ.get("FAKE_CTL_LOG")
        if ctl_log:
            with open(ctl_log, "a", encoding="utf-8") as f:
                f.write(raw if raw.endswith("\n") else raw + "\n")
        emit({"type": "control_response", "response": {"request_id": msg.get("request_id"), "subtype": "success"}})
        continue
    if msg.get("type") != "user":
        continue
    if os.environ.get("FAKE_CTL_LOG"):
        with open(os.environ["FAKE_CTL_LOG"], "a", encoding="utf-8") as f:
            f.write("TURN\n")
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
    os.chdir(os.environ["FAKE_CWD"])  # a relative path of a tool is the folder's
    log = os.environ["FAKE_LOG"]
    for n, (tool, tool_input, *rest) in enumerate(json.loads(os.environ.get("FAKE_REQUESTS", "[]"))):
        request = {"subtype": "can_use_tool", "tool_name": tool, "input": tool_input}
        use_id = rest[0] if rest else f"tu-{n}"
        if use_id is not None:
            request["tool_use_id"] = use_id
        emit({"type": "control_request", "request_id": f"req-{n}", "request": request})
        answer = sys.stdin.readline()
        # a message that is not the answer (the app's interrupt after a Stop) is skipped: the app still answers the request
        while json.loads(answer).get("type") == "control_request":
            answer = sys.stdin.readline()
        with open(log, "a", encoding="utf-8") as f:
            f.write(answer if answer.endswith("\n") else answer + "\n")
        if tool in ("Edit", "Write") and json.loads(answer)["response"]["response"]["behavior"] == "allow":
            with open(tool_input["file_path"], "w", encoding="utf-8") as f:
                f.write(tool_input.get("content", "edited"))
    text = "folder:" + msg["message"]["content"]
    emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": text}}})
    emit({"type": "result", "is_error": False, "result": text})
