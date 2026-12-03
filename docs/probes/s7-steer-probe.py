#!/usr/bin/env python3
# S7 probe: what turn/steer does in Codex 0.169.0. Same safe settings as src-tauri/src/codex.rs (safe_args,
# thread/start params). Logs method names, ids, item types, statuses, error messages and short text only.
import json, os, queue, subprocess, sys, tempfile, threading, time

FEATURES_OFF = ["hooks", "shell_tool", "unified_exec", "code_mode_host", "shell_snapshot", "browser_use",
                "browser_use_external", "computer_use", "in_app_browser", "image_generation", "plugins",
                "remote_plugin", "apps", "tool_suggest", "memories"]
SETTINGS = ['sandbox_mode="read-only"', 'approval_policy="never"', 'web_search="disabled"', "notify=[]", "hooks={}",
            "allow_login_shell=false", 'history.persistence="none"', "check_for_update_on_startup=false"]
T0 = time.monotonic()


def log(*a):
    print(f"{time.monotonic() - T0:7.2f}s", *a, flush=True)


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
                self.q.put(json.loads(line))
            except ValueError:
                pass

    def send(self, method, params=None, notify=False):
        msg = {"method": method}
        if params is not None:
            msg["params"] = params
        if not notify:
            self.id += 1
            msg["id"] = self.id
        self.p.stdin.write(json.dumps(msg) + "\n")
        self.p.stdin.flush()
        return msg.get("id")

    def next(self, timeout=60):
        return self.q.get(timeout=timeout)

    def request(self, method, params, timeout=60):
        rid = self.send(method, params)
        end = time.monotonic() + timeout
        while True:
            m = self.next(max(0.1, end - time.monotonic()))
            if m.get("id") == rid and "method" not in m:
                return m

    def close(self):
        self.p.kill()
        self.p.wait()


def short(s, n=60):
    s = (s or "").replace("\n", "⏎")
    return s if len(s) <= n else s[:n] + "…"


def show(m, turn_ids):
    """One line per interesting message; returns the turn status when a turn completes."""
    meth, params = m.get("method"), m.get("params", {})
    if meth is None:
        log("RESPONSE id", m.get("id"), "result" if "result" in m else "ERROR", json.dumps(m.get("result", m.get("error")), ensure_ascii=False)[:300])
        return None
    tid = params.get("turnId") or (params.get("turn") or {}).get("id")
    tag = turn_ids.get(tid, tid)
    if meth == "item/agentMessage/delta":
        return None  # counted elsewhere
    if meth in ("item/started", "item/completed"):
        it = params.get("item", {})
        extra = short(it.get("text") or json.dumps(it.get("content", ""), ensure_ascii=False)) if it.get("type") in ("agentMessage", "userMessage") else ""
        log(meth, "turn", tag, "item", it.get("type"), it.get("id", "")[:12], extra)
    elif meth in ("turn/started", "turn/completed"):
        t = params.get("turn", {})
        log(meth, "turn", tag, "status", t.get("status"), json.dumps(t.get("error"))[:200] if t.get("error") else "")
        if meth == "turn/completed":
            return t.get("status")
    elif not meth.startswith(("account/", "thread/tokenUsage", "mcpServer", "codex/event", "rateLimits")):
        log("event", meth, "turn", tag)
    return None


def run_turn(c, thread_id, text, turn_ids, label, on_first_delta=None, after_s=None):
    """turn/start; calls on_first_delta(turn_id) at the first delta (or after_s seconds); runs until turn/completed."""
    rid = c.send("turn/start", {"threadId": thread_id, "input": [{"type": "text", "text": text}]})
    turn_id, fired, deltas, items, started = None, False, 0, {}, time.monotonic()
    while True:
        m = c.next(120)
        if m.get("id") == rid and "method" not in m:
            turn_id = m["result"]["turn"]["id"]
            turn_ids[turn_id] = label
            log(f"turn/start ok → {label}")
            continue
        if m.get("method") == "item/agentMessage/delta":
            p = m["params"]
            deltas += 1
            items.setdefault(p["itemId"], []).append(p["delta"])
            if p.get("turnId") != turn_id:
                log("delta from another turn", turn_ids.get(p.get("turnId"), p.get("turnId")))
        due = turn_id and not fired and on_first_delta and (deltas > 0 if after_s is None else time.monotonic() - started > after_s)
        if due:
            fired = True
            on_first_delta(turn_id)
        status = show(m, turn_ids)
        if status:
            log(f"{label}: {deltas} deltas in {len(items)} agent message item(s):",
                " | ".join(short("".join(v), 80) for v in items.values()))
            return turn_id, status


def steer(c, thread_id, expected, text):
    return c.send("turn/steer", {"threadId": thread_id, "expectedTurnId": expected,
                                 "input": [{"type": "text", "text": text}]})


def main():
    cwd = tempfile.mkdtemp(prefix="dev2-s7-")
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
    thread = c.request("thread/start", {"approvalPolicy": "never", "sandbox": "read-only", "ephemeral": True, "cwd": cwd})
    tid = thread["result"]["thread"]["id"]
    turns = {}

    log("== A: steer while the turn streams")
    a, _ = run_turn(c, tid, "Count from 1 to 40, one number per line, nothing else.", turns, "A",
                    on_first_delta=lambda t: log("steer sent, id", steer(c, tid, t, "Change of plan: stop counting now and reply only with the word STEERED.")))

    log("== B: steer after turn A has completed (old expectedTurnId)")
    show(c.request("turn/steer", {"threadId": tid, "expectedTurnId": a, "input": [{"type": "text", "text": "late"}]}), turns)

    log("== C: steer with a wrong expectedTurnId while turn C streams")
    run_turn(c, tid, "Count from 1 to 30, one number per line, nothing else.", turns, "C",
             on_first_delta=lambda t: log("bad steer sent, id", steer(c, tid, "not-a-turn", "ignored")))

    log("== D: interrupt, then steer at once")
    def interrupt_then_steer(t):
        log("interrupt sent, id", c.send("turn/interrupt", {"threadId": tid, "turnId": t}))
        log("steer sent, id", steer(c, tid, t, "Also say STEERED."))
    run_turn(c, tid, "Count from 1 to 40, one number per line, nothing else.", turns, "D", on_first_delta=interrupt_then_steer)

    log("== E: two steers in a row, then is the next turn normal?")
    run_turn(c, tid, "Count from 1 to 40, one number per line, nothing else.", turns, "E",
             on_first_delta=lambda t: (steer(c, tid, t, "Stop and say ONE."), steer(c, tid, t, "Then also say TWO.")))
    run_turn(c, tid, "Reply with the word NEXT only.", turns, "F")

    # drain late messages for a moment
    end = time.monotonic() + 2
    while time.monotonic() < end:
        try:
            show(c.next(0.3), turns)
        except queue.Empty:
            pass
    c.close()
    os.rmdir(cwd) if not os.listdir(cwd) else log("cwd not empty, left:", os.listdir(cwd))
    log("done")


if __name__ == "__main__":
    main()
