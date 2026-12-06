#!/usr/bin/env python3
# S13 probe: what Codex 0.169.0 sends for context use. Same safe settings as src-tauri/src/codex.rs. Two tiny turns
# on one ephemeral thread; prints the `thread/tokenUsage/updated` payloads (numbers only, no text) and whether
# `thread/start` / `config/read` say the model's context window.
import json, queue, subprocess, tempfile, threading, time

FEATURES_OFF = ["hooks", "shell_tool", "unified_exec", "code_mode_host", "shell_snapshot", "browser_use",
                "browser_use_external", "computer_use", "in_app_browser", "image_generation", "plugins",
                "remote_plugin", "apps", "tool_suggest", "memories"]
SETTINGS = ['sandbox_mode="read-only"', 'approval_policy="never"', 'web_search="disabled"', "notify=[]", "hooks={}",
            "allow_login_shell=false", 'history.persistence="none"', "check_for_update_on_startup=false"]
T0 = time.monotonic()


def log(*a):
    print(f"{time.monotonic() - T0:7.2f}s", *a, flush=True)


args = ["codex", "app-server", "--listen", "stdio://"]
for f in FEATURES_OFF:
    args += ["--disable", f]
for s in SETTINGS:
    args += ["-c", s]
cwd = tempfile.mkdtemp(prefix="s13-probe-")
p = subprocess.Popen(args, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, bufsize=1)
q, ids = queue.Queue(), [0]
threading.Thread(target=lambda: [q.put(json.loads(l)) for l in p.stdout if l.strip().startswith("{")], daemon=True).start()


def send(method, params=None, notify=False):
    m = {"method": method, **({"params": params} if params is not None else {})}
    if not notify:
        ids[0] += 1
        m["id"] = ids[0]
    p.stdin.write(json.dumps(m) + "\n")
    p.stdin.flush()
    return m.get("id")


def request(method, params, timeout=60):
    rid = send(method, params)
    end = time.monotonic() + timeout
    while True:
        m = q.get(timeout=max(0.1, end - time.monotonic()))
        if m.get("id") == rid and "method" not in m:
            return m
        note(m)


def note(m):
    if m.get("method") == "thread/tokenUsage/updated":
        u = m["params"]["tokenUsage"]
        log("tokenUsage/updated turn", m["params"]["turnId"][:8], "last", {k: v for k, v in u["last"].items()},
            "total", u["total"].get("totalTokens"), "modelContextWindow", u.get("modelContextWindow"))


try:
    request("initialize", {"clientInfo": {"name": "agent-workspace", "version": "0.1.0"}})
    send("initialized", notify=True)
    th = request("thread/start", {"approvalPolicy": "never", "sandbox": "read-only", "ephemeral": True, "cwd": cwd})
    res = th.get("result", {})
    log("thread/start keys", sorted(res), "| model", res.get("model"), "| tokenUsage in response:", "tokenUsage" in res or "modelContextWindow" in json.dumps(res))
    tid = res["thread"]["id"]
    cfg = request("config/read", {"includeLayers": False})
    c = cfg.get("result", {}).get("config", {})
    log("config/read model_context_window", c.get("model_context_window"), "model", c.get("model"))
    for i, text in enumerate(["Reply with the single word: ok", "Now reply with the single word: done"], 1):
        send("turn/start", {"threadId": tid, "input": [{"type": "text", "text": text}]})
        while True:
            m = q.get(timeout=120)
            note(m)
            if m.get("method") == "turn/completed":
                log(f"turn {i} completed", m["params"]["turn"].get("status"))
                break
finally:
    p.kill()
    p.wait()
