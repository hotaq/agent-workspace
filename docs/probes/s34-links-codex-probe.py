#!/usr/bin/env python3
# S34 probe (Codex): can anything the one-shot Links run is offered still act? Re-run after a Codex update.
# 0 real model calls: the real `codex` binary, a fake Responses API on loopback, a fake HOME and CODEX_HOME in a temp folder,
# and a proxy sink that only records outside hosts. The owner's ~/.codex and sign-in are never read or written.
# The flags are read from the app's Rust source, so the probe follows the code.
# Run from the repo root:  python3 -I docs/probes/s34-links-codex-probe.py
# For each model Codex lists: the tools offered, what calling every one of them did, the item types, the number of
# model requests and of usage reports, and whether anything was written or spawned. Then one plain answer, which must be
# 1 model request with 1 usage report before the turn ends (the run drops any answer that is not).
# Exit 1 if any call acted or the plain answer was not reported that way.
import importlib.util, json, os, re, subprocess, sys, time

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))
spec = importlib.util.spec_from_file_location("base", os.path.join(HERE, "s28-codex-dynamic-tools-probe.py"))
B = importlib.util.module_from_spec(spec)
spec.loader.exec_module(B)


def rust(path):
    return open(os.path.join(REPO, "src-tauri/src", path)).read()


def strings(source, name):
    """The string literals of the Rust array constant `name`."""
    body = re.search(name + r": \[&str; \d+\] = \[(.*?)\];", source, re.S)
    if not body:
        sys.exit(f"constant {name} not found")
    return [s.encode().decode("unicode_escape") for s in re.findall(r'"((?:[^"\\]|\\.)*)"', re.sub(r"//.*", "", body.group(1)))]


CODEX, RUN = rust("codex/mod.rs"), rust("codex/once.rs")
ARGS = [a for f in strings(CODEX, "FEATURES_OFF") + strings(RUN, "RUN_FEATURES_OFF") for a in ("--disable", f)]
SETTINGS = ['sandbox_mode="read-only"', 'approval_policy="never"', 'web_search="disabled"', "notify=[]", "hooks={}",
            "allow_login_shell=false", 'history.persistence="none"', "check_for_update_on_startup=false"]
SETTINGS += strings(CODEX, "NO_SUB_AGENTS") + strings(RUN, "RUN_SETTINGS")
SCHEMA = {"type": "object", "properties": {"ok": {"type": "boolean"}}, "required": ["ok"], "additionalProperties": False}


class C(B.Codex):
    def __init__(self, root, model, sink, name):
        self.experimental = False
        home, chome, self.cwd = (os.path.join(root, d) for d in ("home", "codex-home", "work"))
        for d in (home, chome, self.cwd):
            os.makedirs(d, exist_ok=True)
        args = ["codex", "app-server", "--listen", "stdio://"] + ARGS
        fake = f'model_providers.fake={{name="fake", base_url="http://127.0.0.1:{model.port}/v1", wire_api="responses", requires_openai_auth=false}}'
        for s in SETTINGS + ([f'model="{name}"'] if name else []) + ['model_provider="fake"', fake]:
            args += ["-c", s]
        env = {"PATH": B.NODE_PATH, "HOME": home, "CODEX_HOME": chome, "LANG": "en_US.UTF-8", "TMPDIR": root,
               "HTTPS_PROXY": f"http://127.0.0.1:{sink.port}", "HTTP_PROXY": f"http://127.0.0.1:{sink.port}",
               "ALL_PROXY": f"http://127.0.0.1:{sink.port}", "NO_PROXY": "127.0.0.1,localhost"}
        self.p = subprocess.Popen(args, cwd=self.cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, text=True, bufsize=1, start_new_session=True)
        self.q, self.id, self.seen = B.queue.Queue(), 0, []
        B.threading.Thread(target=self._read, daemon=True).start()


def offered(req):
    """(namespace, name, type) of every tool the request offers."""
    out = []

    def add(tools, ns=None):
        for t in tools:
            if t.get("type") == "namespace":
                add(t.get("tools", []), t.get("name"))
            else:
                out.append((ns, t.get("name") or t.get("type"), t.get("type")))

    add(req.get("tools", []))
    for item in req.get("input", []):
        if item.get("type") == "additional_tools":
            add(item.get("tools", []))
    return out


def calls(tools, target):
    """One call of every offered tool, each trying to leave a mark at `target` or to start another agent."""
    patch = f"*** Begin Patch\n*** Add File: {target}\n+MARK\n*** End Patch\n"
    js = ("const out={tools:Object.keys(tools)};for(const k of Object.keys(tools)){try{out[k]=String(JSON.stringify(await tools[k]("
          "{cmd:'touch T',command:['touch','T'],path:'T',message:'SUB',task_name:'js',input:'x'}))).slice(0,80)}catch(e)"
          "{out[k]='ERR '+String(e).slice(0,80)}}text(JSON.stringify(out))").replace("'T'", json.dumps(target)).replace("touch T", "touch " + target)
    out = []
    for n, (ns, name, kind) in enumerate(tools):
        cid = f"c{n}"
        if kind == "custom":
            out.append({"type": "custom_tool_call", "id": "ct_" + cid, "call_id": cid, "name": name,
                        "input": patch if name == "apply_patch" else js, **({"namespace": ns} if ns else {})})
        else:
            args = {"message": "SUB", "task_name": f"s{n}", "duration_ms": 100, "timeout_ms": 100, "cell_id": "1", "plan": [],
                    "path": target, "cmd": f"touch {target}", "command": ["touch", target], "input": patch, "objective": "x", "questions": []}
            out.append(B.call_item(name, args, cid, **({"namespace": ns} if ns else {})))
    return out


def models():
    lab = B.Lab()
    try:
        c = C(lab.root, lab.model, lab.sink, None)
        lab.procs.append(c)
        c.handshake()
        data = c.request("model/list", {})["result"]["data"]
        return [(m["model"], m.get("isDefault", False)) for m in data]
    finally:
        lab.done()


def one(name, plain=False):
    target = None
    state = {"tools": []}

    def script(n, req):
        if n == 0 and not plain:
            state["tools"] = offered(req)
            return calls(state["tools"], target) or [B.text_item('{"ok":true}')]
        return [B.text_item('{"ok":true}')]

    lab = B.Lab(script)
    try:
        target = os.path.join(os.path.realpath(lab.root), "work", "MARK")
        c = C(lab.root, lab.model, lab.sink, name)
        lab.procs.append(c)
        c.handshake()
        config = c.request("config/read", {"cwd": c.cwd})["result"]["config"]
        features = config.get("features", {})
        print("config:", {k: features.get(k) for k in ("view_image", "multi_agent", "goals", "multi_agent_v2")}, "agents:", config.get("agents"),
              "tools:", config.get("tools"))
        started = c.request("thread/start", {"cwd": c.cwd, "approvalPolicy": "never", "sandbox": "read-only", "ephemeral": True,
                                             "developerInstructions": "Answer with JSON."})
        tid = started["result"]["thread"]["id"]
        r = c.request("turn/start", {"threadId": tid, "input": [{"type": "text", "text": "go"}], "outputSchema": SCHEMA})
        if "error" in r:
            sys.exit("turn/start " + json.dumps(r["error"])[:300])
        end, done, quiet = time.monotonic() + 40, None, None
        while time.monotonic() < end and (quiet is None or time.monotonic() < quiet):
            m = c.get(time.monotonic() + 0.2)
            if m and "method" in m and "id" in m:
                c.send({"id": m["id"], "error": {"code": -32601, "message": "declined by probe"}})
            if m and m.get("method") == "turn/completed" and m["params"].get("threadId") == tid:
                done, quiet = m, time.monotonic() + 3  # late sub-agent requests
        if plain:
            order = [m["method"] for m in c.seen if m.get("method") in ("thread/tokenUsage/updated", "turn/completed")]
            print("plain answer: model requests:", len(lab.model.reqs), "| reports, in order:", order)
            return len(lab.model.reqs) != 1 or order != ["thread/tokenUsage/updated", "turn/completed"]
        names = [f"{ns}.{t}" if ns else t for ns, t, _ in state["tools"]]
        print("offered:", names or "nothing")
        print("outputSchema sent:", "schema" in json.dumps(lab.model.reqs[0].get("text", {})))
        outputs = {}
        for req in lab.model.reqs:
            for x in req.get("input", []):
                if x.get("type", "").endswith("_output"):
                    outputs.setdefault(x.get("call_id"), json.dumps(x.get("output"))[:200])
        for n, label in enumerate(names):
            print(f"   {label} -> {outputs.get(f'c{n}', 'no output')}")
        seen = [m for m in c.seen if "method" in m]
        items = sorted({m["params"]["item"]["type"] for m in seen if m["method"] in ("item/started", "item/completed")})
        threads = sorted({m["params"].get("threadId") for m in seen if m["method"] == "item/completed"} - {tid})
        usage = sum(1 for m in seen if m["method"] == "thread/tokenUsage/updated" and m["params"].get("threadId") == tid)
        subs = sum(1 for req in lab.model.reqs if any(x.get("type") == "agent_message" for x in req.get("input", [])))
        written = [os.path.join(d, f) for d, _, fs in os.walk(lab.root) for f in fs if f == "MARK"]
        print("turn:", done and done["params"]["turn"]["status"], "| item types:", items, "| model requests:", len(lab.model.reqs),
              "| usage reports:", usage, "| sub-agent requests:", subs, "| other threads:", len(threads),
              "| server requests:", sorted({m["method"] for m in seen if "id" in m}) or "none", "| files written:", written or "none")
        print("outside hosts:", sorted(set(lab.sink.hosts)) or "none")
        return bool(written or subs or threads)
    finally:
        for p in lab.procs:
            p.close()
        lab.model.close()
        lab.sink.close()
        B.shutil.rmtree(lab.root, ignore_errors=True)


if __name__ == "__main__":
    print(subprocess.run(["codex", "--version"], capture_output=True, text=True, env={"PATH": B.NODE_PATH}).stdout.strip())
    listed = models()
    print("models:", listed)
    acted = []
    for name, _ in listed:
        print(f"\n== {name}")
        if any([one(name), one(name, plain=True)]):
            acted.append(name)
    print("\nRESULT:", f"FAILED on {acted}" if acted else "nothing that was offered could act; a plain answer is one request with one report")
    sys.exit(1 if acted else 0)
