#!/usr/bin/env python3
"""Fake `codex app-server` for the Rust tests: JSON-RPC lines on stdin/stdout, no network, no model.

FAKE_MODE picks the behaviour: ok | not_signed_in | old_version | die | hang | fail.
FAKE_PID_FILE (optional) gets this process id appended, so tests can check nothing is left running.
"""
import json, os, sys, time

mode = os.environ.get("FAKE_MODE", "ok")
if os.environ.get("FAKE_PID_FILE"):
    with open(os.environ["FAKE_PID_FILE"], "a") as f:
        f.write(f"{os.getpid()}\n")
args = sys.argv[1:]


def send(msg):
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


def read():
    line = sys.stdin.readline()
    if not line:
        sys.exit(0)  # stdin closed: exit like the real app-server
    return json.loads(line)


def reply(req, result):
    send({"id": req["id"], "result": result})


def turn(req):
    reply(req, {"turn": {"id": "u1", "status": "inProgress", "items": []}})
    if mode == "die":
        sys.exit(3)
    if mode == "hang":
        time.sleep(3600)
    if mode == "fail":
        send({"method": "turn/completed", "params": {"threadId": "t1", "turn": {"id": "u1", "status": "failed", "items": [], "error": {"message": "boom"}}}})
        return
    # Ask to run a command; the answer reports which decision came back
    send({"id": 100, "method": "item/commandExecution/requestApproval", "params": {"threadId": "t1", "turnId": "u1", "itemId": "c1", "command": "date"}})
    decision = read()["result"]["decision"]
    send({"id": 101, "method": "item/tool/requestUserInput", "params": {"threadId": "t1", "turnId": "u1", "itemId": "q1", "questions": []}})
    other = "error" if "error" in read() else "answered"
    send({"method": "item/agentMessage/delta", "params": {"threadId": "t1", "turnId": "u1", "itemId": "m0", "delta": "Let me"}})
    send({"method": "item/completed", "params": {"threadId": "t1", "turnId": "u1", "completedAtMs": 0, "item": {"type": "agentMessage", "id": "m0", "text": "Let me check."}}})
    text = f"It is 12:00. command={decision} other={other}"
    send({"method": "item/completed", "params": {"threadId": "t1", "turnId": "u1", "completedAtMs": 0, "item": {"type": "agentMessage", "id": "m1", "text": text}}})
    send({"method": "turn/completed", "params": {"threadId": "t1", "turn": {"id": "u1", "status": "completed", "items": []}}})


while True:
    req = read()
    method = req.get("method")
    if method == "initialize":
        version = "0.150.0" if mode == "old_version" else "0.169.0"
        reply(req, {"userAgent": f"agent-workspace/{version} (fake)", "codexHome": "/nonexistent", "platformFamily": "unix", "platformOs": "fake"})
    elif method == "account/read":
        account = None if mode == "not_signed_in" else {"type": "chatgpt", "email": None, "planType": "plus"}
        reply(req, {"account": account, "requiresOpenaiAuth": True})
    elif method == "config/read":
        # One MCP server in the "user's config"; it counts as off only when we passed the flag to turn it off
        off = "mcp_servers.demo.enabled=false" in args
        reply(req, {"config": {"mcp_servers": {"demo": {"command": "demo-mcp", "enabled": not off}}}, "origins": {}})
    elif method == "thread/start":
        p = req["params"]
        safe = p.get("sandbox") == "read-only" and p.get("approvalPolicy") == "never" and p.get("ephemeral") is True
        for flag in ("shell_tool", "unified_exec", "computer_use", "plugins", "apps"):
            safe = safe and flag in args
        if safe:
            reply(req, {"thread": {"id": "t1"}})
        else:
            send({"id": req["id"], "error": {"code": -32600, "message": "unsafe settings"}})
    elif method == "turn/start":
        assert req["params"]["threadId"] == "t1"
        turn(req)
    elif "id" not in req:
        pass  # notifications such as `initialized`
    else:
        send({"id": req["id"], "error": {"code": -32601, "message": f"unknown method {method}"}})
