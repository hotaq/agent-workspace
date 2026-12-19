#!/usr/bin/env python3
# S28 probe (Codex 0.169.0), PR 3b: can a Codex FOLDER chat (S10 process: granular approvals, aw_folder profile, 53 features off) have the 3
# memory tools as dynamicTools, with the folder settings still read back as Safe? 0 real model calls: same lab as s28-codex-dynamic-tools-probe.py
# (fake HOME + CODEX_HOME in a temp folder, a FAKE Responses API on loopback, a proxy sink that records outside hosts and forwards nothing).
# The folder process's args are the app's (workspace/config.rs `folder_args`): the feature list is read from that file, the settings are copied.
# Prints method names, key names, tool names and fixed markers only.  Run:
#   python3 -I docs/probes/s28-codex-folder-probe.py [--only start|call|items|resume|mcp|stdin]
import importlib.util, json, os, re, signal, subprocess, sys, tempfile, threading, time, queue

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("base", os.path.join(HERE, "s28-codex-dynamic-tools-probe.py"))
B = importlib.util.module_from_spec(spec)
spec.loader.exec_module(B)

CONFIG_RS = open(os.path.join(HERE, "../../src-tauri/src/workspace/config.rs")).read()
FEATURES_OFF = re.findall(r'"([a-z0-9_]+)"', re.search(r"FEATURES_OFF: \[&str; \d+\] = \[(.*?)\n\];", CONFIG_RS, re.S).group(1))
GRANULAR = {"sandbox_approval": False, "rules": False, "skill_approval": False, "request_permissions": True, "mcp_elicitations": True}
SETTINGS = [
    "approval_policy={granular={sandbox_approval=false, rules=false, skill_approval=false, request_permissions=true, mcp_elicitations=true}}",
    'approvals_reviewer="user"', 'web_search="cached"', "project_doc_max_bytes=0", "allow_symlinked_codex_home=false",
    'shell_environment_policy.inherit="core"', "sandbox_workspace_write.network_access=false",
    "sandbox_workspace_write.writable_roots=[]", "sandbox_workspace_write.exclude_slash_tmp=true",
    "sandbox_workspace_write.exclude_tmpdir_env_var=true", "notify=[]", "hooks={}", "allow_login_shell=false",
    'history.persistence="none"', "check_for_update_on_startup=false", "features.request_permissions_tool=true", 'default_permissions="aw_folder"',
]
WS = '{"."="write", "**/*.env"="deny", "**/*.env.*"="deny"}'


def log(*a):
    B.log(*a)


class Folder(B.Codex):
    """The folder process: the app's args, the fake model on top, `experimentalApi` on (as `folder_initialize_params`)."""

    def __init__(self, root, model, sink):
        self.experimental = True
        home, chome = os.path.join(root, "home"), os.path.join(root, "codex-home")
        self.cwd = os.path.join(root, "project")
        priv = os.path.join(root, "private")
        for d in (home, chome, self.cwd, priv):
            os.makedirs(d, exist_ok=True)
        deny = ",".join(f'"{os.path.join(home, d)}"="deny"' for d in (".ssh", ".codex", ".aws"))
        profile = f'permissions={{aw_folder={{extends=":workspace", filesystem={{":tmpdir"="read", ":slash_tmp"="read", {deny}, ":workspace_roots"={WS}}}, network={{enabled=false}}}}}}'
        args = ["codex", "app-server", "--listen", "stdio://"]
        for f in FEATURES_OFF:
            args += ["--disable", f]
        for s in SETTINGS + [profile, 'model="fake-model"', 'model_provider="fake"',
                             f'model_providers.fake={{name="fake", base_url="http://127.0.0.1:{model.port}/v1", wire_api="responses", requires_openai_auth=false}}']:
            args += ["-c", s]
        env = {"PATH": B.NODE_PATH, "HOME": home, "CODEX_HOME": chome, "LANG": "en_US.UTF-8", "TMPDIR": root,
               "HTTPS_PROXY": f"http://127.0.0.1:{sink.port}", "HTTP_PROXY": f"http://127.0.0.1:{sink.port}",
               "ALL_PROXY": f"http://127.0.0.1:{sink.port}", "NO_PROXY": "127.0.0.1,localhost"}
        self.p = subprocess.Popen(args, cwd=priv, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                  text=True, bufsize=1, start_new_session=True)
        self.q, self.id, self.seen = queue.Queue(), 0, []
        threading.Thread(target=self._read, daemon=True).start()

    def start(self, tools=True):
        p = {"cwd": self.cwd, "approvalPolicy": {"granular": GRANULAR}, "approvalsReviewer": "user", "ephemeral": False,
             "developerInstructions": "MARKER-DEV-1 folder chat. Keep every answer short."}
        if tools:
            p["dynamicTools"] = B.TOOLS
        return self.request("thread/start", p)

    def resume(self, tid):
        return self.request("thread/resume", {"threadId": tid, "cwd": self.cwd, "approvalPolicy": {"granular": GRANULAR}, "approvalsReviewer": "user", "excludeTurns": True})


class Lab(B.Lab):
    def folder(self):
        c = Folder(self.root, self.model, self.sink)
        self.procs.append(c)
        c.handshake()
        return c


def checked(r, c):
    """The app's `check_effective`, and the keys of the reply."""
    res = r.get("result", {})
    ok = (res.get("activePermissionProfile", {}).get("id") == "aw_folder" and res.get("approvalPolicy") == {"granular": GRANULAR}
          and res.get("approvalsReviewer") == "user" and os.path.realpath(res.get("cwd") or "") == os.path.realpath(c.cwd))
    return ok


def config_summary(c):
    cfg = c.request("config/read", {"cwd": c.cwd, "includeLayers": True})["result"]["config"]
    feats = cfg.get("features", {})
    return {"approval_policy_is_granular": cfg.get("approval_policy") == {"granular": GRANULAR}, "default_permissions": cfg.get("default_permissions"),
            "sandbox_mode": cfg.get("sandbox_mode"), "features_off_all_false": all(feats.get(f) is False for f in FEATURES_OFF),
            "request_permissions_tool": feats.get("request_permissions_tool"), "network": cfg["permissions"]["aw_folder"]["network"],
            "mcp_servers": cfg.get("mcp_servers")}


def sc_start():
    """F1: thread/start with dynamicTools in the folder process: accepted? settings reply still ours? config/read the same before and after?"""
    lab = Lab()
    try:
        c = lab.folder()
        before = config_summary(c)
        plain = c.start(tools=False)
        r = c.start(tools=True)
        log("thread/start WITHOUT tools: ok" if "result" in plain else "ERROR " + json.dumps(plain["error"])[:200], "| check_effective:", checked(plain, c))
        log("thread/start WITH dynamicTools:", "ok" if "result" in r else "ERROR " + json.dumps(r["error"])[:200], "| check_effective:", checked(r, c))
        after = config_summary(c)
        log("config/read before == after:", before == after, "|", json.dumps(after))
        log("reply keys same with and without tools:", B.keys(plain.get("result")) == B.keys(r.get("result")))
    finally:
        lab.done()


def sc_call():
    """F2: the model asks memory_save in a folder chat: item/tool/call reaches us (keys), our answer reaches the model; what tools does the model get?"""
    script = lambda n, req: {0: [B.call_item("memory_save", {"text": "MARKER-SAVE-1"}, "call_a")]}.get(n, [B.text_item("done")])
    lab = Lab(script)
    try:
        c = lab.folder()
        tid = c.start()["result"]["thread"]["id"]
        asked = []

        def answer(m):
            p = m["params"]
            asked.append((m["method"], p.get("tool"), p.get("threadId") == tid, bool(p.get("turnId")), p.get("namespace")))
            c.send({"id": m["id"], "result": {"contentItems": [{"type": "inputText", "text": "MARKER-ANSWER-OK"}], "success": True}})
        end, msgs = c.turn(tid, "save something", answer, timeout=40)
        log("turn:", end.get("params", {}).get("turn", {}).get("status") or end, "| server requests:", asked)
        log("tools the model got:", json.dumps([t["name"] for t in B.summarize(lab.model.reqs[0])["tools"]]))
        log("answer reached the model:", "function_call_output:MARKER-ANSWER-OK" in B.summarize(lab.model.reqs[-1])["input"])
        log("item types on the stream:", sorted({m["params"]["item"]["type"] for m in msgs if m.get("method") in ("item/started", "item/completed")}))
    finally:
        lab.done()


def sc_items():
    """F3: what the stream shows when the folder model runs a command, writes a file, or uses a built-in tool (the taint list); the model's tool names come from its own request."""
    state = {}

    def script(n, req):
        names = [t["name"] for t in B.summarize(req)["tools"]]
        state["names"] = names
        state["types"] = [(t.get("type"), t.get("name")) for t in req.get("tools", [])]
        shell = next((x for x in ("shell_command", "exec_command", "shell") if x in names), None)
        if n == 0 and shell:
            args = {"cmd": "echo MARKER-CMD > out.txt; cat out.txt"} if shell == "exec_command" else {"command": "echo MARKER-CMD > out.txt; cat out.txt"}
            return [B.call_item(shell, args, "call_s")]
        if n == 1 and "view_image" in names:
            return [B.call_item("view_image", {"path": "out.txt"}, "call_v")]
        if n == 2:
            return [{"type": "web_search_call", "id": "ws_1", "status": "completed", "action": {"type": "search", "query": "MARKER-Q"}}]
        if n == 3 and "request_user_input" in names:
            return [B.call_item("request_user_input", {"questions": [{"id": "q", "header": "h", "question": "q?", "options": [{"label": "a", "description": "a"}]}]}, "call_u")]
        return [B.text_item("done")]
    lab = Lab(script)
    try:
        c = lab.folder()
        tid = c.start()["result"]["thread"]["id"]

        def answer(m):
            log("SERVER REQUEST", m["method"], "keys", B.keys(m["params"]))
            c.send({"id": m["id"], "error": {"code": -32601, "message": "declined by probe"}})
        end, msgs = c.turn(tid, "do things", answer, timeout=60)
        log("turn:", end.get("params", {}).get("turn", {}).get("status") or end, "| model tools (type, name):", state.get("types"))
        seen = {}
        for m in msgs:
            if m.get("method") in ("item/started", "item/completed"):
                it = m["params"]["item"]
                seen.setdefault(it["type"], set()).add(m["method"].split("/")[1])
        log("item types on the stream:", {k: sorted(v) for k, v in seen.items()})
        log("notification methods:", sorted({m.get("method") for m in msgs if m.get("method")}))
    finally:
        lab.done()


def sc_resume():
    """F4: a new folder process resumes the thread (no dynamicTools in resume): tools kept, call arrives, settings reply ours?"""
    def script(n, req):
        last = (req.get("input") or [{}])[-1]
        text = " ".join(c.get("text", "") for c in last.get("content", []) if isinstance(c, dict))
        return [B.call_item("memory_search", {"query": "x"}, f"call_{n}")] if "second" in text else [B.text_item("done")]
    lab = Lab(script)
    try:
        c = lab.folder()
        tid = c.start()["result"]["thread"]["id"]
        c.turn(tid, "first")
        c.close()
        c2 = lab.folder()
        r = c2.resume(tid)
        log("thread/resume:", "ok" if "result" in r else "ERROR " + json.dumps(r["error"])[:200], "| check_effective:", checked(r, c2))
        seen = []

        def answer(m):
            seen.append((m["method"], m["params"].get("tool"), m["params"].get("threadId") == tid))
            c2.send({"id": m["id"], "result": {"contentItems": [{"type": "inputText", "text": "MARKER-ANSWER-OK"}], "success": True}})
        end, _ = c2.turn(tid, "second", answer)
        s = B.summarize(lab.model.reqs[-2])
        log("after resume: turn", end.get("params", {}).get("turn", {}).get("status"), "| memory tools sent to the model:", [t["name"] for t in s["tools"] if (t["name"] or "").startswith("memory_")], "| server requests:", seen)
    finally:
        lab.done()

MCP_SERVER = r"""
import json, sys
# a fake local MCP server (stdio): one resource, no tools; prints nothing but protocol lines
for line in sys.stdin:
    m = json.loads(line)
    i, method = m.get("id"), m.get("method")
    if i is None:
        continue
    if method == "initialize":
        r = {"protocolVersion": m["params"].get("protocolVersion", "2025-06-18"), "capabilities": {"resources": {}, "tools": {}}, "serverInfo": {"name": "demo", "version": "0"}}
    elif method == "resources/list":
        r = {"resources": [{"uri": "demo://r1", "name": "r1", "mimeType": "text/plain"}]}
    elif method == "resources/read":
        r = {"contents": [{"uri": "demo://r1", "mimeType": "text/plain", "text": "MARKER-RESOURCE-TEXT"}]}
    elif method == "tools/list":
        r = {"tools": []}
    elif method == "resources/templates/list":
        r = {"resourceTemplates": []}
    else:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": i, "error": {"code": -32601, "message": "no"}}) + "\n"); sys.stdout.flush(); continue
    sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": i, "result": r}) + "\n"); sys.stdout.flush()
"""


def sc_mcp():
    """L1 (Security): a folder chat whose Codex config has a local MCP server with 1 resource, and a command that waits on stdin: which items do
    list_mcp_resources, read_mcp_resource, exec_command and write_stdin put on the stream (the taint list must see each)?"""
    state = {"names": []}

    def script(n, req):
        names = [t["name"] for t in B.summarize(req)["tools"]]
        state["names"] = names
        raw = json.dumps(req.get("input", []))
        m = re.search(r"session ID (\d+)", raw)
        if n == 0:
            return [B.call_item("list_mcp_resources", {}, "call_l")] if "list_mcp_resources" in names else [B.text_item("done")]
        if n == 1:
            return [B.call_item("read_mcp_resource", {"server": "demo", "uri": "demo://r1"}, "call_r")] if "read_mcp_resource" in names else [B.text_item("done")]
        if n == 2:
            return [B.call_item("exec_command", {"cmd": "read x; echo GOT-$x; sleep 5", "yield_time_ms": 300, "tty": True}, "call_x")]
        if n == 3 and m:
            return [B.call_item("write_stdin", {"session_id": int(m.group(1)), "chars": "MARKER-STDIN\n", "yield_time_ms": 500}, "call_w")]
        return [B.text_item("done")]
    lab = Lab(script)
    try:
        server = os.path.join(lab.root, "demo-mcp.py")
        open(server, "w").write(MCP_SERVER)
        os.makedirs(os.path.join(lab.root, "codex-home"), exist_ok=True)
        open(os.path.join(lab.root, "codex-home", "config.toml"), "w").write(f'[mcp_servers.demo]\ncommand = "/usr/bin/python3"\nargs = ["{server}"]\n')
        c = lab.folder()
        tid = c.start()["result"]["thread"]["id"]

        def answer(m):
            log("SERVER REQUEST", m["method"], "keys", B.keys(m["params"]))
            c.send({"id": m["id"], "result": {"decision": "accept"}} if "requestApproval" in m["method"] else {"id": m["id"], "error": {"code": -32601, "message": "declined by probe"}})
        end, msgs = c.turn(tid, "use the tools", answer, timeout=60)
        log("turn:", end.get("params", {}).get("turn", {}).get("status") or end)
        log("model tool names:", state["names"])
        log("config mcp_servers:", json.dumps(config_summary(c).get("mcp_servers")))
        for m in msgs:
            if m.get("method") in ("item/started", "item/completed"):
                it = m["params"]["item"]
                log("ITEM", m["method"].split("/")[1], it["type"], {k: (v if k in ("tool", "server", "namespace", "status", "processId", "command", "source") else "...") for k, v in it.items() if k != "type"})
        log("ORDER of items:", [(m["method"].split("/")[1][:4], m["params"]["item"]["type"], m["params"]["item"].get("source") or m["params"]["item"].get("tool")) for m in msgs
                               if m.get("method") in ("item/started", "item/completed") and m["params"]["item"]["type"] not in ("userMessage", "agentMessage")])
        log("write_stdin output reached the model (marker echoed by the command):", any("GOT-MARKER-STDIN" in json.dumps(r) for r in lab.model.reqs[-1].get("input", [])))
        outs = [i for i in lab.model.reqs[-1].get("input", []) if i.get("type") == "function_call_output"]
        log("outputs of exec_command and write_stdin (first 160 chars each):", [str(o.get("output"))[:160] for o in outs[2:]])
        log("notification methods:", sorted({m.get("method") for m in msgs if m.get("method")}))
        log("the three calls reached the model's tool outputs:", [x for x in B.summarize(lab.model.reqs[-1])["input"] if "function_call_output" in str(x)][:6])
    finally:
        lab.done()



def sc_stdin():
    """L1: write_stdin as the FIRST call of a fresh folder chat (a session no exec_command of this process started): does it write to anything, and is there an item?"""
    def script(n, req):
        return [B.call_item("write_stdin", {"session_id": 4242, "chars": "MARKER-STDIN\\n", "yield_time_ms": 200}, "call_w")] if n == 0 else [B.text_item("done")]
    lab = Lab(script)
    try:
        c = lab.folder()
        tid = c.start()["result"]["thread"]["id"]
        end, msgs = c.turn(tid, "poke a session", lambda m: c.send({"id": m["id"], "error": {"code": -32601, "message": "declined by probe"}}), timeout=30)
        outs = [i for i in lab.model.reqs[-1].get("input", []) if i.get("type") == "function_call_output"]
        log("turn:", end.get("params", {}).get("turn", {}).get("status"), "| write_stdin answer:", [str(o.get("output"))[:120] for o in outs],
            "| items:", [(m["params"]["item"]["type"]) for m in msgs if m.get("method") == "item/started" and m["params"]["item"]["type"] not in ("userMessage", "agentMessage")])
    finally:
        lab.done()


SCENARIOS = {"start": sc_start, "call": sc_call, "items": sc_items, "resume": sc_resume, "mcp": sc_mcp, "stdin": sc_stdin}
if __name__ == "__main__":
    only = sys.argv[sys.argv.index("--only") + 1] if "--only" in sys.argv else None
    for name, fn in SCENARIOS.items():
        if only in (None, name):
            log("=== scenario", name, "-", (fn.__doc__ or "").strip())
            fn()
