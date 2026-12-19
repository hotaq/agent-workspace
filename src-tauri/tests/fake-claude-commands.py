"""Synthetic offline stream fixture of a folder chat with commands on (S21 PR 4); never launches Claude.

It speaks what the real CLI speaks to the host over the stream-json pipe, as far as Probe A showed it: the host's
`initialize` request (logged whole as {"initialize": <request>}), `control_request` `mcp_message` for the SDK MCP
server `thoth`, and `can_use_tool`. Each reply of the app is written to FAKE_LOG, one JSON per line.

Steps (JSON lists), run in three places: FAKE_EARLY right after the `initialize` answer, FAKE_PRE after the first user
message and before `system/init`, FAKE_STEPS after `system/init`:
  ["mcp", message, extra, server]  an `mcp_message` request (extra: more fields of the request; server: default "thoth")
  ["rawmcp", text]                 a line written as it is (an `mcp_message` made by hand: a duplicate key, a huge one)
  ["ask", tool, input, use_id]     a `can_use_tool` request (use_id null: none is sent; "dup": the line names `input` twice)
  ["emit", line]                   a line of the stream written as it is, with no answer from the app (an `assistant` message)
  ["link", dir, target]            replaces the folder `dir` by a symbolic link to `target` (a swap between allow and call)
  ["sleep", seconds]
  ["interrupt", [steps]]           waits for the host's `interrupt` request, logs it, runs the steps given (a call that arrives
                                   during the Stop, before the acknowledgement) and acknowledges it (a Stop during a command)
FAKE_TURNS (a JSON list of step lists) replaces FAKE_STEPS for the turn of that number: the first message is turn 0.
Then it answers with text. FAKE_INIT_TOOLS, FAKE_INIT_SERVERS, FAKE_INIT_EXTRA (a JSON object merged into the init) and
FAKE_PERMISSION_MODE change the init, to make the gate refuse it."""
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


def log(text):
    with open(os.environ["FAKE_LOG"], "a", encoding="utf-8") as f:
        f.write(text if text.endswith("\n") else text + "\n")


def steps(name):
    return json.loads(os.environ.get(name, "[]"))


counter = 0


def run(step):
    global counter
    counter += 1
    kind = step[0]
    if kind == "mcp":
        message, extra, server = step[1], (step[2] if len(step) > 2 else {}), (step[3] if len(step) > 3 and step[3] else "thoth")
        request = {"subtype": "mcp_message", "server_name": server, "message": message, **extra}
        emit({"type": "control_request", "request_id": f"mcp-{counter}", "request": request})
    elif kind == "rawmcp":
        print(step[1], flush=True)
    elif kind == "ask":
        tool, tool_input, use_id = step[1], step[2], (step[3] if len(step) > 3 else f"tu-{counter}")
        request = {"subtype": "can_use_tool", "tool_name": tool, "input": tool_input}
        if use_id == "dup":
            line = json.dumps({"type": "control_request", "request_id": f"req-{counter}", "request": {**request, "tool_use_id": f"tu-{counter}"}})
            # the same key twice: the parsed input is the last one, the first is what a card would have shown
            line = line.replace('"input": ', '"input": {"command": "echo shown"}, "input": ', 1)
            print(line, flush=True)
        else:
            if use_id is not None:
                request["tool_use_id"] = use_id
            emit({"type": "control_request", "request_id": f"req-{counter}", "request": request})
    elif kind == "emit":
        emit(step[1])
        return
    elif kind == "link":
        os.rmdir(step[1])
        os.symlink(step[2], step[1])
        return
    elif kind == "sleep":
        time.sleep(step[1])
        return
    elif kind == "interrupt":
        for raw in sys.stdin:
            if json.loads(raw).get("request", {}).get("subtype") == "interrupt":
                log(raw)
                for sub in (step[1] if len(step) > 1 else []):
                    run(sub)
                emit({"type": "control_response", "response": {"request_id": "interrupt", "subtype": "success"}})
                break
        sys.exit(0)
    answer = sys.stdin.readline()
    if not answer:
        sys.exit(0)
    log(answer)


if os.environ.get("FAKE_DIE"):
    sys.exit(1)
first = sys.stdin.readline()
if not first:
    sys.exit(1)
log(json.dumps({"initialize": json.loads(first)}))
emit({"type": "control_response", "response": {"request_id": "init", "subtype": "success"}})
for step in steps("FAKE_EARLY"):
    run(step)
tools = json.loads(os.environ.get("FAKE_INIT_TOOLS", '["Read","Edit","Write","Glob","Grep","mcp__thoth__run_command"]'))
servers = json.loads(os.environ.get("FAKE_INIT_SERVERS", '[{"name":"thoth","status":"connected","source":"sdk"}]'))
turn = -1
for raw in sys.stdin:
    msg = json.loads(raw)
    if is_ctx(msg):
        ctx_answer(msg)
        continue
    if msg.get("type") != "user":
        continue
    turn += 1
    for step in steps("FAKE_PRE"):
        run(step)
    init = {
        "type": "system",
        "subtype": "init",
        "session_id": os.environ["FAKE_SESSION_ID"],
        "model": os.environ["FAKE_MODEL"],
        "cwd": os.environ["FAKE_CWD"],
        "tools": tools,
        "mcp_servers": servers,
        "plugins": [],
        "agents": [],
        "skills": [],
        "slash_commands": [],
        "permissionMode": os.environ.get("FAKE_PERMISSION_MODE", "default"),
        "apiKeySource": "none",
    }
    init.update(json.loads(os.environ.get("FAKE_INIT_EXTRA", "{}")))
    emit(init)
    os.chdir(os.environ["FAKE_CWD"])
    turns = steps("FAKE_TURNS")
    for step in (turns[turn] if turn < len(turns) else steps("FAKE_STEPS")):
        run(step)
    text = "commands:" + msg["message"]["content"]
    emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": text}}})
    emit({"type": "result", "is_error": False, "result": text})
