#!/usr/bin/env python3
# S19 probe (Codex 0.169.0): the real order and timing of thread/compact/start. Same safe args as src-tauri/src/codex/protocol.rs.
# ONE model call at most: sample items go in with thread/inject_items (no model call), then ONE thread/compact/start. No turn/start.
# Uses the owner's existing Codex sign-in through the CLI itself; this script never opens ~/.codex. Logs method names, item types,
# statuses and numbers only (no text, no account data). Needs --run-with-owner-approval.
import json, os, queue, shutil, subprocess, sys, tempfile, threading, time

FEATURES_OFF = ["hooks", "shell_tool", "unified_exec", "code_mode_host", "shell_snapshot", "browser_use",
                "browser_use_external", "computer_use", "in_app_browser", "image_generation", "plugins",
                "remote_plugin", "apps", "tool_suggest", "memories"]
SETTINGS = ['sandbox_mode="read-only"', 'approval_policy="never"', 'web_search="disabled"', "notify=[]", "hooks={}",
            "allow_login_shell=false", 'history.persistence="none"', "check_for_update_on_startup=false"]
T0 = time.monotonic()
SENT = {"thread/compact/start": 0, "turn/start": 0}
LIMIT = {"thread/compact/start": 1, "turn/start": 0}  # the owner's budget: 1 real Codex call


def log(*a):
    print(f"{time.monotonic() - T0:7.3f}s", *a, flush=True)


def numbers(v, path=""):
    """Only the numbers of a JSON value, as path=value (token counts, context window)."""
    if isinstance(v, bool):
        return []
    if isinstance(v, (int, float)):
        return [f"{path}={v}"]
    if isinstance(v, dict):
        return [x for k, w in v.items() for x in numbers(w, f"{path}.{k}" if path else k)]
    return []


class Codex:
    def __init__(self, cwd, mcp_off=()):
        args = ["codex", "app-server", "--listen", "stdio://"]
        for f in FEATURES_OFF:
            args += ["--disable", f]
        for s in SETTINGS:
            args += ["-c", s]
        for name in mcp_off:
            args += ["-c", f"mcp_servers.{name}.enabled=false"]
        self.p = subprocess.Popen(args, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, text=True, bufsize=1)
        self.q, self.id = queue.Queue(), 0
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.p.stdout:
            try:
                self.q.put((time.monotonic(), json.loads(line)))
            except ValueError:
                pass

    def send(self, method, params=None, notify=False):
        if method in SENT:
            SENT[method] += 1
            if SENT[method] > LIMIT[method]:
                raise SystemExit(f"budget: refusing a second {method}")
        msg = {"method": method}
        if params is not None:
            msg["params"] = params
        if not notify:
            self.id += 1
            msg["id"] = self.id
        self.p.stdin.write(json.dumps(msg) + "\n")
        self.p.stdin.flush()
        return msg.get("id")

    def request(self, method, params, timeout=60):
        rid = self.send(method, params)
        end = time.monotonic() + timeout
        while True:
            _, m = self.q.get(timeout=max(0.1, end - time.monotonic()))
            if m.get("id") == rid and "method" not in m:
                return m

    def close(self):
        self.p.kill()
        self.p.wait()


def show(t, m, base):
    meth, p = m.get("method"), m.get("params", {})
    rel = f"+{t - base:7.3f}s"
    if meth is None:
        log(rel, "RESPONSE id", m.get("id"), "ERROR" if "error" in m else "ok", json.dumps(m.get("error") or m.get("result"))[:200])
        return None
    tid = (p.get("turnId") or (p.get("turn") or {}).get("id") or "")[-6:]
    if meth in ("item/started", "item/completed"):
        it = p.get("item", {})
        log(rel, meth, "turn", tid, "item", it.get("type"), (it.get("id") or "")[-6:])
    elif meth in ("turn/started", "turn/completed"):
        tu = p.get("turn", {})
        log(rel, meth, "turn", tid, "status", tu.get("status"), "error" if tu.get("error") else "")
        return tu.get("status") if meth == "turn/completed" else None
    elif meth == "thread/tokenUsage/updated":
        log(rel, meth, "turn", tid, " ".join(numbers(p.get("tokenUsage", p))))
    elif meth.startswith(("account/", "mcpServer", "rateLimits", "codex/event")):
        log(rel, meth, "(payload not logged)")
    else:
        log(rel, meth, "turn", tid, "keys", ",".join(sorted(p)))
    return None


def main():
    if "--run-with-owner-approval" not in sys.argv:
        raise SystemExit("needs --run-with-owner-approval (one real Codex call)")
    cwd = tempfile.mkdtemp(prefix="dev-s19-codex-")
    c = Codex(cwd)
    init = c.request("initialize", {"clientInfo": {"name": "agent-workspace", "version": "0.1.0"}})
    log("initialize", init["result"]["userAgent"].split(" ")[0])
    c.send("initialized", notify=True)
    cfg = c.request("config/read", {"cwd": cwd})["result"]["config"]
    on = [n for n, s in (cfg.get("mcp_servers") or {}).items() if s.get("enabled", True)]
    if on:
        c.close()
        log("restarting with MCP servers off:", len(on))
        c = Codex(cwd, on)
        c.request("initialize", {"clientInfo": {"name": "agent-workspace", "version": "0.1.0"}})
        c.send("initialized", notify=True)
    th = c.request("thread/start", {"approvalPolicy": "never", "sandbox": "read-only", "ephemeral": False, "cwd": cwd,
                                    "developerInstructions": "You are a test. Keep every answer to one word."})
    tid = th["result"]["thread"]["id"]
    log("thread/start ok (id not logged)")
    items = [{"type": "message", "role": role, "content": [{"type": "input_text" if role == "user" else "output_text", "text": text}]}
             for role, text in [("user", "Sample note one: the sky is blue."), ("assistant", "Noted."),
                                ("user", "Sample note two: grass is green."), ("assistant", "Noted.")]]
    r = c.request("thread/inject_items", {"threadId": tid, "items": items})
    log("inject_items", "ERROR " + json.dumps(r["error"])[:200] if "error" in r else "ok (no model call)")
    # drain whatever came before the compaction
    while True:
        try:
            show(*c.q.get(timeout=1.5), T0)
        except queue.Empty:
            break
    log("== thread/compact/start (the one real call)")
    base = time.monotonic()
    rid = c.send("thread/compact/start", {"threadId": tid})
    status, done_at = None, None
    while time.monotonic() - base < 150:
        try:
            t, m = c.q.get(timeout=1.0)
        except queue.Empty:
            if done_at and time.monotonic() - done_at > 5:
                break
            continue
        s = show(t, m, base)
        if s:
            status, done_at = s, time.monotonic()
    log("last status:", status, "| budget used:", dict(SENT))
    c.close()
    shutil.rmtree(cwd, ignore_errors=True)
    print("THREAD_ID_FOR_CLEANUP", tid, file=sys.stderr)


if __name__ == "__main__":
    main()
