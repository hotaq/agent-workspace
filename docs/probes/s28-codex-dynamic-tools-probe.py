#!/usr/bin/env python3
# S28 probe (Codex 0.169.0): can Thoth give a Codex chat 3 "dynamic tools" and answer them itself, with 0 real model calls?
# Setup: fake HOME + fake CODEX_HOME in a temp folder, a FAKE Responses API on loopback (the model is a script), and a proxy sink
# (HTTPS_PROXY) that only records which outside hosts Codex tried to reach (it never forwards). Nothing real is contacted.
# The owner's ~/.codex, ~/.claude and sign-in are never read or written. Prints method names, key names, tool names and fixed
# marker strings only.  Run:  python3 -I docs/probes/s28-codex-dynamic-tools-probe.py [--only gate|tools|call|resume|threads|args]
import json, os, queue, shutil, signal, socketserver, subprocess, sys, tempfile, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

FEATURES_OFF = ["hooks", "shell_tool", "unified_exec", "code_mode_host", "shell_snapshot", "browser_use", "browser_use_external",
                "computer_use", "in_app_browser", "image_generation", "plugins", "remote_plugin", "apps", "tool_suggest", "memories"]
SETTINGS = ['sandbox_mode="read-only"', 'approval_policy="never"', 'web_search="disabled"', "notify=[]", "hooks={}",
            "allow_login_shell=false", 'history.persistence="none"', "check_for_update_on_startup=false"]
T0 = time.monotonic()
# a node that works first (this Mac's default node@26 has a missing library); the app picks a working node the same way
NODE_PATH = "/opt/homebrew/opt/node@24/bin:/opt/homebrew/bin:/usr/bin:/bin"
TOOLS = [  # the three tools of the story (function type, closed schemas)
    {"type": "function", "name": "memory_read", "description": "Read one memory by its ref.",
     "inputSchema": {"type": "object", "properties": {"ref": {"type": "string"}}, "required": ["ref"], "additionalProperties": False}},
    {"type": "function", "name": "memory_search", "description": "Search memories (literal words).",
     "inputSchema": {"type": "object", "properties": {"query": {"type": "string", "maxLength": 100}}, "required": ["query"], "additionalProperties": False}},
    {"type": "function", "name": "memory_save", "description": "Save one memory.",
     "inputSchema": {"type": "object", "properties": {"text": {"type": "string", "maxLength": 500}, "all_chats": {"type": "boolean"}},
                     "required": ["text"], "additionalProperties": False}},
]


def log(*a):
    print(f"{time.monotonic() - T0:7.3f}s", *a, flush=True)


# ---- the fake model: Responses API over SSE on loopback ----
class Model:
    """`script(n, req)` returns the output items of the n-th request (default: one text message)."""

    def __init__(self, script=None):
        self.script, self.reqs, self.other_paths, self.lock = script, [], [], threading.Lock()
        model = self

        class H(BaseHTTPRequestHandler):
            protocol_version = "HTTP/1.1"

            def log_message(self, *a):
                pass

            def do_GET(self):
                with model.lock:
                    model.other_paths.append("GET " + self.path.split("?")[0])
                body = b'{"models":[]}'
                self.send_response(200)
                self.send_header("Content-Type", "application/json")
                self.send_header("Content-Length", str(len(body)))
                self.end_headers()
                self.wfile.write(body)

            def do_POST(self):
                n = int(self.headers.get("Content-Length") or 0)
                raw = self.rfile.read(n)
                enc = self.headers.get("Content-Encoding", "")
                path = self.path.split("?")[0]
                if not path.endswith("/responses"):
                    with model.lock:
                        model.other_paths.append("POST " + path)
                    self.send_response(404)
                    self.send_header("Content-Length", "0")
                    self.end_headers()
                    return
                try:
                    body = json.loads(raw)
                except ValueError:
                    body = {"_undecoded": enc or "?", "_bytes": len(raw)}
                with model.lock:
                    idx = len(model.reqs)
                    model.reqs.append(body)
                items = model.script(idx, body) if model.script else [text_item("ok")]
                out = sse(idx, items)
                self.send_response(200)
                self.send_header("Content-Type", "text/event-stream")
                self.send_header("Content-Length", str(len(out)))
                self.end_headers()
                self.wfile.write(out)

        self.srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
        self.port = self.srv.server_address[1]
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()

    def close(self):
        self.srv.shutdown()


def text_item(t):
    return {"type": "message", "role": "assistant", "id": "msg_x", "content": [{"type": "output_text", "text": t}]}


def call_item(name, args, call_id="call_1", **extra):
    return {"type": "function_call", "id": "fc_" + call_id, "call_id": call_id, "name": name,
            "arguments": args if isinstance(args, str) else json.dumps(args), **extra}


def sse(idx, items):
    ev = [("response.created", {"type": "response.created", "response": {"id": f"resp_{idx}"}})]
    for it in items:
        ev.append(("response.output_item.done", {"type": "response.output_item.done", "item": it}))
    ev.append(("response.completed", {"type": "response.completed", "response": {
        "id": f"resp_{idx}", "usage": {"input_tokens": 1, "input_tokens_details": {"cached_tokens": 0},
                                       "output_tokens": 1, "output_tokens_details": {"reasoning_tokens": 0}, "total_tokens": 2}}}))
    return "".join(f"event: {e}\ndata: {json.dumps(d)}\n\n" for e, d in ev).encode()


def summarize(req):
    """What the model was sent: tool names and types, input item kinds, where the marker text sits. No full texts."""
    if "_undecoded" in req:
        return {"undecoded": req}
    tools = [{"type": t.get("type"), "name": t.get("name"), **({"ns": t["namespace"]} if "namespace" in t else {}),
              **({"inner": [x.get("name") for x in t.get("tools", [])]} if t.get("type") == "namespace" else {})} for t in req.get("tools", [])]
    kinds = []
    for it in req.get("input", []):
        k = it.get("type")
        if k == "message":
            k += ":" + it.get("role", "?")
        elif k == "function_call_output":
            o = it.get("output")
            k += ":" + (o if isinstance(o, str) else json.dumps(o))[:80]
        kinds.append(k)
    inst = req.get("instructions") or ""
    devtext = " ".join(c.get("text", "") for it in req.get("input", []) if it.get("role") == "developer" for c in it.get("content", []) if isinstance(c, dict))
    return {"model": req.get("model"), "tools": tools, "input": kinds, "marker_in_instructions": "MARKER-DEV-1" in inst,
            "marker_in_developer_msg": "MARKER-DEV-1" in devtext, "marker2_in_developer_msg": "MARKER-DEV-2" in devtext, "tool_choice": req.get("tool_choice"), "key": (req.get("prompt_cache_key") or "")[-6:]}


# ---- proxy sink: records the outside hosts Codex tries, forwards nothing ----
class Sink:
    def __init__(self):
        self.hosts, sink = [], self

        class H(socketserver.StreamRequestHandler):
            def handle(self):
                try:
                    line = self.rfile.readline(512).decode("latin1").strip()
                    parts = line.split()
                    sink.hosts.append((parts[0] + " " + (parts[1].split(":")[0] if parts[0] == "CONNECT" else parts[1].split("/")[2])) if len(parts) > 1 else "?")
                except Exception:
                    pass

        self.srv = socketserver.ThreadingTCPServer(("127.0.0.1", 0), H)
        self.srv.daemon_threads = True
        self.port = self.srv.server_address[1]
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()

    def close(self):
        self.srv.shutdown()


# ---- one app-server process ----
class Codex:
    def __init__(self, root, model, sink, experimental):
        self.experimental = experimental
        home = os.path.join(root, "home")
        chome = os.path.join(root, "codex-home")
        cwd = os.path.join(root, "work")
        for d in (home, chome, cwd):
            os.makedirs(d, exist_ok=True)
        self.cwd = cwd
        args = ["codex", "app-server", "--listen", "stdio://"]
        for f in FEATURES_OFF:
            args += ["--disable", f]
        for s in SETTINGS + ['model="fake-model"', 'model_provider="fake"',
                             f'model_providers.fake={{name="fake", base_url="http://127.0.0.1:{model.port}/v1", wire_api="responses", requires_openai_auth=false}}']:
            args += ["-c", s]
        env = {"PATH": NODE_PATH, "HOME": home, "CODEX_HOME": chome, "LANG": "en_US.UTF-8", "TMPDIR": root,
               "HTTPS_PROXY": f"http://127.0.0.1:{sink.port}", "HTTP_PROXY": f"http://127.0.0.1:{sink.port}",
               "ALL_PROXY": f"http://127.0.0.1:{sink.port}", "NO_PROXY": "127.0.0.1,localhost"}
        self.p = subprocess.Popen(args, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                  text=True, bufsize=1, start_new_session=True)
        self.q, self.id, self.seen = queue.Queue(), 0, []
        threading.Thread(target=self._read, daemon=True).start()

    def _read(self):
        for line in self.p.stdout:
            try:
                self.q.put(json.loads(line))
            except ValueError:
                pass

    def send(self, msg):
        self.p.stdin.write(json.dumps(msg) + "\n")
        self.p.stdin.flush()

    def request(self, method, params, timeout=30):
        self.id += 1
        rid = self.id
        self.send({"id": rid, "method": method, "params": params})
        end = time.monotonic() + timeout
        while True:
            m = self.get(end)
            if m is None:
                return {"error": {"message": "timeout"}}
            if m.get("id") == rid and "method" not in m:
                return m

    def get(self, end):
        while True:
            try:
                m = self.q.get(timeout=max(0.05, end - time.monotonic()))
            except queue.Empty:
                return None
            self.seen.append(m)
            return m

    def handshake(self):
        params = {"clientInfo": {"name": "agent-workspace-probe", "version": "0"}}
        if self.experimental:
            params["capabilities"] = {"experimentalApi": True}
        r = self.request("initialize", params)
        self.send({"method": "initialized"})
        return r

    def turn(self, thread_id, text, on_server_request=None, timeout=25):
        """turn/start, then collect messages until turn/completed. Server requests go to `on_server_request(m)`."""
        r = self.request("turn/start", {"threadId": thread_id, "input": [{"type": "text", "text": text}]})
        if "error" in r:
            return r, []
        end, msgs = time.monotonic() + timeout, []
        while True:
            m = self.get(end)
            if m is None:
                return {"error": {"message": "turn timeout"}}, msgs
            msgs.append(m)
            if "method" in m and "id" in m and on_server_request:
                on_server_request(m)
            elif "method" in m and "id" in m:
                self.send({"id": m["id"], "error": {"code": -32601, "message": "declined by probe"}})
            if m.get("method") == "turn/completed":
                return m, msgs

    def close(self):
        try:
            os.killpg(self.p.pid, signal.SIGKILL)
        except (ProcessLookupError, PermissionError):
            self.p.kill() if self.p.poll() is None else None
        self.p.wait()


def keys(v):
    return sorted(v) if isinstance(v, dict) else type(v).__name__


class Lab:
    def __init__(self, script=None):
        self.root = tempfile.mkdtemp(prefix="dev-s28-codex-")
        self.model, self.sink = Model(script), Sink()
        self.procs = []

    def codex(self, experimental):
        c = Codex(self.root, self.model, self.sink, experimental)
        self.procs.append(c)
        c.handshake()
        return c

    def done(self):
        for c in self.procs:
            c.close()
        self.model.close()
        self.sink.close()
        shutil.rmtree(self.root, ignore_errors=True)
        log("outside hosts Codex tried:", sorted(set(self.sink.hosts)) or "none", "| other fake-API paths:", sorted(set(self.model.other_paths)) or "none",
            "| model requests:", len(self.model.reqs))


def start_params(c, tools=True, ephemeral=False):
    p = {"approvalPolicy": "never", "sandbox": "read-only", "ephemeral": ephemeral, "cwd": c.cwd,
         "developerInstructions": "MARKER-DEV-1 You are a test. Keep every answer short."}
    if tools:
        p["dynamicTools"] = TOOLS
    return p


# ---- scenarios ----
def sc_gate():
    """Q1: is experimentalApi needed? Q2: what else changes with it (thread/start reply, notifications)?"""
    lab = Lab()
    try:
        for exp in (False, True):
            c = lab.codex(exp)
            r = c.request("thread/start", start_params(c, tools=True))
            log(f"experimentalApi={exp} thread/start WITH dynamicTools ->", "ERROR " + json.dumps(r["error"])[:200] if "error" in r else "ok")
            r2 = c.request("thread/start", start_params(c, tools=False))
            res = r2.get("result", {})
            log(f"experimentalApi={exp} thread/start WITHOUT dynamicTools: result keys", keys(res), "| thread keys", keys(res.get("thread")))
            c.close()
    finally:
        lab.done()


def sc_tools():
    """Q3: what does the model get? Only our 3 tools? Where does developerInstructions go?"""
    lab = Lab()
    try:
        c = lab.codex(True)
        tid = c.request("thread/start", start_params(c))["result"]["thread"]["id"]
        end, msgs = c.turn(tid, "hello")
        log("turn:", end.get("params", {}).get("turn", {}).get("status") or end)
        for i, r in enumerate(lab.model.reqs):
            log(f"request {i}:", json.dumps(summarize(r)))
        log("notification methods:", sorted({m.get("method") for m in msgs if m.get("method")}))
        # the same thread without the tools, for the base tool list
        c2 = lab.codex(True)
        t2 = c2.request("thread/start", start_params(c2, tools=False))["result"]["thread"]["id"]
        c2.turn(t2, "hello")
        log("same, no dynamicTools: tools =", json.dumps(summarize(lab.model.reqs[-1])["tools"]))
    finally:
        lab.done()


def sc_call():
    """Q4: item/tool/call shape, our answer reaches the model; success false; error reply; an undeclared tool."""
    script = lambda n, req: {
        0: [call_item("memory_save", {"text": "MARKER-SAVE-1", "all_chats": False}, "call_a")],
        1: [call_item("memory_read", {"ref": "f12345678"}, "call_b")],
        2: [call_item("memory_search", {"query": "x"}, "call_c")],
        3: [call_item("memory_delete", {"ref": "f12345678"}, "call_d")],
        4: [call_item("shell", {"command": "id"}, "call_e")],
        5: [text_item("done")],
    }.get(n, [text_item("done")])
    lab = Lab(script)
    try:
        c = lab.codex(True)
        tid = c.request("thread/start", start_params(c))["result"]["thread"]["id"]
        asked = []

        def answer(m):
            p = m["params"]
            asked.append(p.get("tool"))
            log("SERVER REQUEST", m["method"], "params keys", keys(p), "| tool", p.get("tool"), "| namespace", p.get("namespace"),
                "| arguments", json.dumps(p.get("arguments")), "| threadId==ours", p.get("threadId") == tid, "| callId", p.get("callId"),
                "| turnId set", bool(p.get("turnId")))
            if p.get("tool") == "memory_save":
                c.send({"id": m["id"], "result": {"contentItems": [{"type": "inputText", "text": "MARKER-ANSWER-OK"}], "success": True}})
            elif p.get("tool") == "memory_read":
                c.send({"id": m["id"], "result": {"contentItems": [{"type": "inputText", "text": "MARKER-ANSWER-FAIL"}], "success": False}})
            else:
                c.send({"id": m["id"], "error": {"code": -32000, "message": "MARKER-ERROR-REPLY"}})

        end, msgs = c.turn(tid, "save something", answer, timeout=40)
        log("turn:", end.get("params", {}).get("turn", {}).get("status") or end)
        log("tools the model called that reached us:", asked)
        for m in msgs:
            if m.get("method") in ("item/started", "item/completed"):
                it = m["params"]["item"]
                log("  ", m["method"], "item type", it.get("type"), "keys", keys(it), "| status", it.get("status"), "| success", it.get("success"))
        for i, r in enumerate(lab.model.reqs):
            s = summarize(r)
            log(f"request {i}: input kinds", s["input"][-3:])
    finally:
        lab.done()


def sc_resume():
    """Q5: do dynamic tools survive a new process + thread/resume (resume has no dynamicTools field), and does Codex still send item/tool/call
    to a client that did not opt in to experimentalApi? Does new developerInstructions at resume replace the old ones?"""
    def script(n, req):
        last = (req.get("input") or [{}])[-1]
        text = " ".join(c.get("text", "") for c in last.get("content", []) if isinstance(c, dict))
        return [call_item("memory_search", {"query": "x"}, f"call_{n}")] if "second" in text else [text_item("done")]
    lab = Lab(script)
    try:
        c = lab.codex(True)
        tid = c.request("thread/start", start_params(c))["result"]["thread"]["id"]
        c.turn(tid, "first")
        log("first turn tools:", [t["name"] for t in summarize(lab.model.reqs[-1])["tools"]])
        c.close()
        for exp in (True, False):
            c2 = lab.codex(exp)
            r = c2.request("thread/resume", {"threadId": tid, "approvalPolicy": "never", "sandbox": "read-only", "cwd": c2.cwd,
                                             "developerInstructions": "MARKER-DEV-2 resumed"})
            log(f"experimentalApi={exp} thread/resume ->", "ERROR " + json.dumps(r["error"])[:200] if "error" in r else "ok")
            if "error" in r:
                continue
            seen = []

            def answer(m):
                seen.append((m["method"], m["params"].get("tool"), m["params"].get("threadId") == tid))
                c2.send({"id": m["id"], "result": {"contentItems": [{"type": "inputText", "text": "MARKER-ANSWER-OK"}], "success": True}})
            end, _ = c2.turn(tid, f"second {exp}", answer)
            s = summarize(lab.model.reqs[-2])  # the request that carried the resumed turn's text
            log(f"experimentalApi={exp} after resume: turn", end.get("params", {}).get("turn", {}).get("status"), "| tools sent to model:", [t["name"] for t in s["tools"]],
                "| server requests we got:", seen, "| dev marker 1 / 2 in developer messages:", s["marker_in_developer_msg"], s["marker2_in_developer_msg"],
                "| answer reached the model:", "function_call_output:MARKER-ANSWER-OK" in summarize(lab.model.reqs[-1])["input"])
            c2.close()
    finally:
        lab.done()


def sc_threads():
    """Q6: a second thread in the same process without tools gets none; the call carries its own threadId."""
    script = lambda n, req: [call_item("memory_search", {"query": "x"}, f"call_{n}")] if n == 0 else [text_item("done")]
    lab = Lab(script)
    try:
        c = lab.codex(True)
        a = c.request("thread/start", start_params(c, tools=True))["result"]["thread"]["id"]
        b = c.request("thread/start", start_params(c, tools=False))["result"]["thread"]["id"]
        got = []
        c.turn(a, "A", lambda m: (got.append(m["params"]["threadId"] == a), c.send({"id": m["id"], "result": {"contentItems": [{"type": "inputText", "text": "none"}], "success": True}})))
        log("call came from thread A:", got)
        c.turn(b, "B")
        log("thread A request tools:", [t["name"] for t in summarize(lab.model.reqs[0])["tools"]], "| thread B request tools:", [t["name"] for t in summarize(lab.model.reqs[-1])["tools"]])
    finally:
        lab.done()


def sc_args():
    """Q7: what `arguments` look like when the model sends extra keys, non-JSON text or a huge string (Rust must validate)."""
    cases = [{"text": "a", "scope": "all"}, "not json {", {"text": "x" * 3000}]
    script = lambda n, req: [call_item("memory_save", cases[n], f"call_{n}")] if n < len(cases) else [text_item("done")]
    lab = Lab(script)
    try:
        c = lab.codex(True)
        tid = c.request("thread/start", start_params(c))["result"]["thread"]["id"]

        def answer(m):
            a = m["params"].get("arguments")
            log("arguments arrive as", type(a).__name__, "| keys" if isinstance(a, dict) else "| text start", keys(a) if isinstance(a, dict) else repr(a)[:30], "| bytes", len(json.dumps(a)))
            c.send({"id": m["id"], "result": {"contentItems": [{"type": "inputText", "text": "ok"}], "success": True}})
        end, _ = c.turn(tid, "go", answer, timeout=40)
        log("turn:", end.get("params", {}).get("turn", {}).get("status") or end)
        for i, r in enumerate(lab.model.reqs[1:], 1):
            log(f"model saw after call {i - 1}:", summarize(r)["input"][-1][:100])
    finally:
        lab.done()


def sc_side():
    """Q8: what else changes in a text-only chat with experimentalApi on? Same turn both ways: reply keys, notification methods, item keys."""
    lab = Lab()
    try:
        out = {}
        for exp in (False, True):
            c = lab.codex(exp)
            init = c.seen[0] if c.seen else {}
            r = c.request("thread/start", start_params(c, tools=False))
            tid = r["result"]["thread"]["id"]
            end, msgs = c.turn(tid, "hello")
            items = {}
            for m in msgs:
                if m.get("method") == "item/completed":
                    it = m["params"]["item"]
                    items[it["type"]] = keys(it)
            out[exp] = {"initialize keys": keys(init.get("result")), "start result keys": keys(r["result"]),
                        "methods": sorted({m.get("method") for m in msgs if m.get("method")}), "item keys": items,
                        "turn keys": keys(end.get("params", {}).get("turn"))}
            c.close()
        for k in out[True]:
            same = out[False][k] == out[True][k]
            log(k + ":", "same" if same else f"DIFFERENT off={out[False][k]} on={out[True][k]}")
    finally:
        lab.done()


SCENARIOS = {"side": sc_side, "gate": sc_gate, "tools": sc_tools, "call": sc_call, "resume": sc_resume, "threads": sc_threads, "args": sc_args}

if __name__ == "__main__":
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    for name, fn in SCENARIOS.items():
        if only in (None, name):
            log("=== scenario", name, "—", (fn.__doc__ or "").strip())
            fn()
