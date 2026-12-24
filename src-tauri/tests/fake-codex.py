#!/usr/bin/env python3
"""Fake `codex app-server` for the Rust tests: JSON-RPC lines on stdin/stdout, no network, no model.

FAKE_MODE picks the behaviour: ok | not_signed_in | old_version | die | hang | noread | fail | secret_rpc |
hooks_on | bad_config | dotted_mcp | no_mcp | chatty | start_hang | slow_start | once_<case> (S34, see `once`).
FAKE_PID_FILE gets this process id and its working folder appended, so tests can check nothing is left behind.
"""
import json, os, queue, sys, threading, time

mode = os.environ.get("FAKE_MODE", "ok")
if os.environ.get("FAKE_PID_FILE"):
    with open(os.environ["FAKE_PID_FILE"], "a") as f:
        f.write(f"{os.getpid()} {os.getcwd()}\n")
args = sys.argv[1:]
here = os.path.realpath(os.getcwd())
SECRET = "SECRET-SENTINEL token=abc123 /Users/someone/.codex/auth.json"
# the working folder must be private and empty
assert oct(os.stat(here).st_mode & 0o777) == "0o700" and os.listdir(here) == [], "work folder not private/empty"


def same_dir(path):
    return path is not None and os.path.realpath(path) == here


def disabled():
    """Features turned off on our command line, the way config/read reports them"""
    off = {args[i + 1] for i, a in enumerate(args[:-1]) if a == "--disable"}
    if mode == "hooks_on":
        off.discard("hooks")
    if mode == "once_goals_on":
        off.discard("goals")
    features = {name: False for name in off}
    if "features.multi_agent_v2.max_concurrent_threads_per_session=1" in args:
        features["multi_agent_v2"] = {"enabled": False, "max_concurrent_threads_per_session": 1}
    return features


def send(msg):
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


inbox = queue.Queue()


def _reader():
    for line in sys.stdin:
        inbox.put(json.loads(line))
    inbox.put(None)  # stdin closed


if mode != "noread":  # noread must stop reading stdin for real, so it reads on the main thread only
    threading.Thread(target=_reader, daemon=True).start()


def read(timeout=None):
    if mode == "noread":
        line = sys.stdin.readline()
        return json.loads(line) if line else os._exit(0)
    msg = inbox.get(timeout=timeout)
    if msg is None:
        os._exit(0)  # stdin closed: exit like the real app-server
    return msg


history = []  # what the user said, turn by turn (one thread)
thread_params = {}  # what thread/start was asked for


def answer(tid, n, text):
    """Stream `text` as pieces, then the full message and the end of the turn"""
    for word in text.split(" "):
        send({"method": "item/agentMessage/delta", "params": {"threadId": "t1", "turnId": tid, "itemId": f"m{n}", "delta": word + " "}})
    send({"method": "item/completed", "params": {"threadId": "t1", "turnId": tid, "completedAtMs": 0, "item": {"type": "agentMessage", "id": f"m{n}", "text": text}}})
    send({"method": "turn/completed", "params": {"threadId": "t1", "turn": {"id": tid, "status": "completed", "items": []}}})


def user_item(tid, item_id, text, client_id):
    item = {"type": "userMessage", "id": item_id, "content": [{"type": "text", "text": text}], "clientId": client_id}
    send({"method": "item/started", "params": {"threadId": "t1", "turnId": tid, "startedAtMs": 0, "item": item}})


def no_turn(msg):
    send({"id": msg["id"], "error": {"code": -32600, "message": "no active turn to steer " + SECRET}})


def slow_turn(tid, n):
    """A piece every 20 ms for up to 10 s, until turn/interrupt arrives. turn/steer is handled like Codex 0.169.0
    (docs/probes/s7-steer-probe.log); a steer's text picks a test case: "ends first", "late reply", "no echo",
    "other turn", "no reply", "odd error", "die"; any other text is accepted, shown and answered in a new agent message."""
    steers, finish_at, ticks = [], None, ""
    for _ in range(500):
        if finish_at is None:
            ticks += "tick "
            send({"method": "item/agentMessage/delta", "params": {"threadId": "t1", "turnId": tid, "itemId": f"m{n}", "delta": "tick "}})
        elif time.monotonic() >= finish_at:
            break
        try:
            msg = read(timeout=0.02)
        except queue.Empty:
            continue
        method, p = msg.get("method"), msg.get("params", {})
        if method == "turn/interrupt" and p == {"threadId": "t1", "turnId": tid}:
            reply(msg, {})
            send({"method": "turn/completed", "params": {"threadId": "t1", "turn": {"id": tid, "status": "interrupted", "items": []}}})
            return
        if method != "turn/steer":
            continue
        assert p["threadId"] == "t1" and p["input"][0]["type"] == "text", p
        text = p["input"][0]["text"]
        if p.get("expectedTurnId") != tid:
            send({"id": msg["id"], "error": {"code": -32600, "message": f"expected active turn id `{p.get('expectedTurnId')}` but found `{tid}`"}})
        elif text == "ends first":  # the turn ends before the steer arrives
            finish(tid, n, ticks, [])
            no_turn(msg)
            return
        elif text == "late reply":  # the reply comes after the turn ended, with no item: the steer was not used
            finish(tid, n, ticks, [])
            reply(msg, {"turnId": tid})
            return
        elif text == "other turn":  # a reply that names another turn (never seen; the app must not trust it)
            reply(msg, {"turnId": "other"})
        elif text == "no echo":  # accepted, never shown
            reply(msg, {"turnId": tid})
            finish(tid, n, ticks, [])
            return
        elif text == "no reply":
            pass
        elif text == "odd error":
            send({"id": msg["id"], "error": {"code": -32603, "message": SECRET}})
        elif text == "die":
            os._exit(3)
        else:
            reply(msg, {"turnId": tid})
            user_item(tid, f"s{len(steers) + 1}", text, p.get("clientUserMessageId"))
            steers.append(text)
            # time for a second steer; "take your time" keeps the turn going 2 s (a steer must return when shown)
            finish_at = finish_at or time.monotonic() + (2.0 if text == "take your time" else 0.2)
    finish(tid, n, ticks, steers)


def finish(tid, n, ticks, steers):
    """Ends the slow turn: the ticks as one agent message, then one more answering the steers, if any.
    Like Codex 0.169.0, the message a steer cut off is never completed: only its deltas came."""
    if not steers:
        send({"method": "item/completed", "params": {"threadId": "t1", "turnId": tid, "completedAtMs": 0, "item": {"type": "agentMessage", "id": f"m{n}", "text": ticks.strip() or "slow answer"}}})
    if steers:
        answer(tid, f"{n}s", "steered: " + " + ".join(steers))
    else:
        send({"method": "turn/completed", "params": {"threadId": "t1", "turn": {"id": tid, "status": "completed", "items": []}}})


def reply(req, result):
    send({"id": req["id"], "result": result})


def once(req):
    """S34: one run. The answer says what was sent; the case after `once_` adds what a run must refuse."""
    case, p, tid = mode[len("once_"):], req["params"], "u1"
    reply(req, {"turn": {"id": tid, "status": "inProgress", "items": []}})
    if case == "hang":
        time.sleep(3600)

    def note(method, thread="t1", **params):
        send({"method": method, "params": {"threadId": thread, "turnId": tid, **params}})

    def item(kind, thread="t1", **fields):
        note("item/completed", thread, completedAtMs=0, item={"type": kind, "id": "x1", **fields})

    def usage(n):
        note("thread/tokenUsage/updated", tokenUsage={"last": {"inputTokens": n}})

    user_item(tid, "i1", p["input"][0]["text"], None)
    item("reasoning")
    if case == "tool":
        note("item/started", startedAtMs=0, item={"type": "commandExecution", "id": "c1"})
    if case == "other_thread":
        item("agentMessage", "t2", text="hi")
    if case == "new_thread":
        send({"method": "thread/started", "params": {"thread": {"id": "t2"}}})
    if case == "asks":
        send({"id": 7, "method": "item/tool/call", "params": {"threadId": "t1", "turnId": tid, "tool": "x", "arguments": {}}})
    sent = {"text": p["input"][0]["text"], "model": p.get("model"), "effort": p.get("effort"), "schema": p.get("outputSchema"),
            "instructions": thread_params.get("developerInstructions")}
    if case != "no_answer":
        item("agentMessage", text=json.dumps(sent))
    if case == "two_answers":
        item("agentMessage", text="again")
    if case != "no_usage":
        usage(1234)
    if case == "two_requests":
        usage(99)
    status = "failed" if case == "failed" else "completed"
    if case == "late_thread":
        item("agentMessage", "t2", text="hi")
    send({"method": "turn/completed", "params": {"threadId": "t1", "turn": {"id": tid, "status": status, "items": []}}})


def turn(req):
    if mode.startswith("once_"):
        return once(req)
    history.append(req["params"]["input"][0]["text"])
    n = len(history)
    tid = f"u{n}"
    if mode == "start_hang":
        time.sleep(3600)  # took turn/start but never answers it, so the client has no turn id
    if "late id" in history[-1]:
        time.sleep(0.5)  # turn/start answers late: a steer sent meanwhile must wait for the turn id
    reply(req, {"turn": {"id": tid, "status": "inProgress", "items": []}})
    user_item(tid, f"i{n}", history[-1], None)  # like Codex: the turn's own message comes back as an item
    if mode == "die":
        sys.exit(3)
    if mode == "hang":
        time.sleep(3600)
    if mode == "chatty":
        while True:  # pieces forever, the turn never completes
            send({"method": "item/agentMessage/delta", "params": {"threadId": "t1", "turnId": tid, "itemId": "m1", "delta": "la "}})
    if mode == "fail":
        error = {"message": SECRET, "additionalDetails": SECRET, "codexErrorInfo": "usageLimitExceeded"}
        send({"method": "turn/completed", "params": {"threadId": "t1", "turn": {"id": tid, "status": "failed", "items": [], "error": error}}})
        return
    if "slow" in history[-1] or "late id" in history[-1]:
        slow_turn(tid, n)
        return
    if n > 1:
        answer(tid, n, f"Turn {n}. Before this you said: {history[-2]}")
        return
    # First turn: ask to run a command; the answer reports which decision came back
    send({"id": 100, "method": "item/commandExecution/requestApproval", "params": {"threadId": "t1", "turnId": tid, "itemId": "c1", "command": "date"}})
    decision = read()["result"]["decision"]
    send({"id": 101, "method": "item/tool/requestUserInput", "params": {"threadId": "t1", "turnId": tid, "itemId": "q1", "questions": []}})
    other = "error" if "error" in read() else "answered"
    send({"method": "item/agentMessage/delta", "params": {"threadId": "t1", "turnId": tid, "itemId": "m0", "delta": "Let me"}})
    send({"method": "item/completed", "params": {"threadId": "t1", "turnId": tid, "completedAtMs": 0, "item": {"type": "agentMessage", "id": "m0", "text": "Let me check."}}})
    answer(tid, n, f"It is 12:00. command={decision} other={other}")


while True:
    req = read()
    method = req.get("method")
    if method == "initialize":
        if mode == "slow_start":
            time.sleep(1)  # time for the tests to close or replace a chat that is still starting
        version = "0.150.0" if mode == "old_version" else "0.169.0"
        reply(req, {"userAgent": f"agent-workspace/{version} (fake)", "codexHome": "/nonexistent", "platformFamily": "unix", "platformOs": "fake"})
    elif method == "account/read":
        if mode == "probe_no_account" and "mcp_servers.demo.enabled=false" not in args:
            sys.exit(3)  # an MCP-discovery process must never fetch the account
        account = None if mode in ("not_signed_in", "once_signed_out") else {"type": "chatgpt", "email": None, "planType": "plus"}
        reply(req, {"account": account, "requiresOpenaiAuth": True})
    elif method == "config/read":
        if not same_dir(req["params"].get("cwd")):
            send({"id": req["id"], "error": {"code": -32602, "message": "config/read for another folder"}})
            continue
        # One MCP server in the "user's config"; it counts as off only when we passed the flag to turn it off
        off = "mcp_servers.demo.enabled=false" in args
        servers = {"demo": {"command": "demo-mcp", "enabled": not off}}
        if mode == "bad_config":
            servers = ["not", "a", "table"]
        elif mode == "dotted_mcp":
            servers = {"my.server": {"command": "x"}}
        elif mode == "no_mcp":
            servers = {}
        agents = {"enabled": False} if "agents.enabled=false" in args else None
        reply(req, {"config": {"features": disabled(), "agents": agents, "mcp_servers": servers}, "origins": {}})
    elif method == "thread/start":
        p = req["params"]
        if mode == "secret_rpc":
            send({"id": req["id"], "error": {"code": -32603, "message": SECRET}})
            continue
        safe = p.get("sandbox") == "read-only" and p.get("approvalPolicy") == "never" and p.get("ephemeral") is True
        safe = safe and same_dir(p.get("cwd")) and "--disable" in args
        if mode.startswith("once_"):  # a one-off run must also turn off the tool that asks the user
            safe = safe and "tools.experimental_request_user_input.enabled=false" in args
        if safe:
            thread_params.update(p)
            if mode.startswith("once_"):  # like Codex: the thread's own notification, before the reply names it
                send({"method": "thread/started", "params": {"thread": {"id": "t1"}}})
            # like Codex 0.169.0: the effective settings come back with the thread (the app checks them)
            reply(req, {"thread": {"id": "t1"}, "approvalPolicy": "on-request" if mode == "once_loose" else "never", "sandbox": {"type": "readOnly", "networkAccess": False}, "cwd": here})
            if mode == "noread":
                time.sleep(3600)  # stops reading: the turn/start line (64 KB) fills the pipe and the write blocks
        else:
            send({"id": req["id"], "error": {"code": -32600, "message": "unsafe settings"}})
    elif method == "turn/start":
        assert req["params"]["threadId"] == "t1"
        turn(req)
    elif method == "turn/interrupt":
        reply(req, {})  # no turn running: nothing to stop
    elif method == "turn/steer":
        no_turn(req)  # no turn running: nothing to steer
    elif "id" not in req:
        pass  # notifications such as `initialized`
    else:
        send({"id": req["id"], "error": {"code": -32601, "message": f"unknown method {method}"}})
