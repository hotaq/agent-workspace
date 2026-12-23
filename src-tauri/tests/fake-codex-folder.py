#!/usr/bin/env python3
"""Fake S10 folder `codex app-server` for the Rust tests (workspace.rs, approvals and chat.rs): JSON-RPC lines on
stdin/stdout, no network, no model. Needs Python 3.11 or later (tomllib; macOS's /usr/bin/python3 3.9 is too old). It reports settings the way Codex 0.169.0 did in docs/probes/s10-*-probe.py, built from the flags it got.

FAKE_MODE: ok | mcp | mcp_stays_on (the server ignores `enabled=false`) | mcp_resume_missing | mcp_from_project | sandbox_set | project_layer | feature_on | wrong_profile | no_profile |
resume_missing | profile_merged | login_shell | list_fails (mcpServerStatus/list fails). FAKE_DIR gets: pids (pid and working folder per start), args and env (names only) of the latest
start, requests.jsonl (every request), group (the process group of a running command; group2: one started while
a Stop comes in).

Turn texts: "do work" (activity, then one request of each kind), "ask files <path>" (cards: a scoped write of
<path> twice, an MCP call twice, an apply_patch of <path>), "late request" (requests after the turn ended), "report late",
"write refused <path>,<path>" (one scoped write request of each), "slow command", "orphan command" (its shell exits at once,
leaving a background job in the group), "tracked command" (the background job leaves the folder, then its shell exits),
"command during stop" (another command starts as the Stop comes in), "say:<a>|<b>|…" (answers exactly "<a><b>…",
one piece each).
S28: "memory script" plays the model of a chat with the memory tools: the steps of FAKE_DIR/script (a JSON list; "$THREAD" and "$TURN" in it are the
chat's and the turn's ids) are sent in order, a step with an id and a method (`item/tool/call`) waits for the app's answer, and every answer is
appended to FAKE_DIR/replies.jsonl; then the turn ends. requests.jsonl has each `thread/start` with its `dynamicTools`.
"""
import json, os, queue, subprocess, sys, threading, uuid

assert sys.version_info >= (3, 11), "the fake needs Python 3.11 or later (tomllib)"
import tomllib  # noqa: E402

mode = os.environ.get("FAKE_MODE", "ok")
out_dir = os.environ["FAKE_DIR"]
here = os.path.realpath(os.getcwd())
args = sys.argv[1:]
with open(os.path.join(out_dir, "pids"), "a") as f:
    f.write(f"{os.getpid()} {os.getcwd()}\n")
with open(os.path.join(out_dir, "args"), "w") as f:
    f.write(" ".join(args))
with open(os.path.join(out_dir, "env"), "w") as f:
    f.write("\n".join(sorted(k for k in os.environ if k not in ("FAKE_MODE", "FAKE_DIR"))))
# the working folder must be private and empty
assert oct(os.stat(here).st_mode & 0o777) == "0o700" and os.listdir(here) == [], "work folder not private/empty"

GRANULAR = {"sandbox_approval": False, "rules": False, "skill_approval": False, "request_permissions": True, "mcp_elicitations": True}
GRANULAR_FLAG = ("approval_policy={granular={sandbox_approval=false, rules=false, skill_approval=false, "
                 "request_permissions=true, mcp_elicitations=true}}")


def send(msg):
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


inbox = queue.Queue()


def _reader():
    for line in sys.stdin:
        inbox.put(json.loads(line))
    inbox.put(None)


threading.Thread(target=_reader, daemon=True).start()
waiting = []  # messages read while waiting for a reply


def read():
    if waiting:
        return waiting.pop(0)
    msg = inbox.get()
    if msg is None:
        os._exit(0)  # stdin closed: exit like the real app-server (a running command is left behind, as Codex does)
    return msg


def ask(rid, method, params):
    """A server request; returns the client's result"""
    send({"id": rid, "method": method, "params": params})
    while True:
        msg = inbox.get()
        if msg is None:
            os._exit(0)
        if msg.get("id") == rid and "method" not in msg:
            return msg.get("result")
        waiting.append(msg)


def collect(ids):
    """The client's results to the server requests `ids`, in that order (sent together, answered in any order)"""
    got = {}
    while len(got) < len(ids):
        msg = inbox.get()
        if msg is None:
            os._exit(0)
        if msg.get("id") in ids and "method" not in msg:
            got[msg["id"]] = msg.get("result")
        else:
            waiting.append(msg)
    return [got[i] for i in ids]


def reply(req, result):
    send({"id": req["id"], "result": result})


def flag(text):
    return text in args


NETWORK_KEYS = ["proxy_url", "enable_socks5", "socks_url", "enable_socks5_udp", "allow_upstream_proxy", "dangerously_allow_non_loopback_proxy",
                "dangerously_allow_all_unix_sockets", "mode", "domains", "unix_sockets", "allow_local_binding", "mitm"]
HOOKS = ["PreModelRequest", "PostModelRequest", "PreToolUse", "PermissionRequest", "PostToolUse", "PreCompact", "PostCompact",
         "SessionStart", "SessionEnd", "UserPromptSubmit", "SubagentStart", "SubagentStop", "Stop", "Interrupt"]


def permissions():
    """The permission profiles from our -c permissions={...}, filled in the way Codex 0.169.0 reports them"""
    profiles = {}
    for a in args:
        if a.startswith("permissions="):
            profiles = tomllib.loads(a)["permissions"]
    for prof in profiles.values():
        prof.setdefault("description", None)
        prof.setdefault("workspace_roots", None)
        prof.setdefault("filesystem", {}).setdefault("glob_scan_max_depth", None)
        for k in NETWORK_KEYS:
            prof.setdefault("network", {}).setdefault(k, None)
    if mode == "profile_merged" and "aw_folder" in profiles:  # a [permissions.aw_folder] already in the user's config
        profiles["aw_folder"]["filesystem"]["/Users/someone/elsewhere"] = "write"
    return profiles


def config(cwd):
    features = {args[i + 1]: False for i, a in enumerate(args[:-1]) if a == "--disable"}
    if flag("features.request_permissions_tool=true"):
        features["request_permissions_tool"] = True
    if mode == "feature_on":
        features["exec_permission_approvals"] = True
    if flag("features.multi_agent_v2.max_concurrent_threads_per_session=1"):
        features["multi_agent_v2"] = {"enabled": False, "max_concurrent_threads_per_session": 1}
    servers, origins = {}, {}
    if mode.startswith("mcp"):
        # the user's config approves one tool outright, which wins over the server's default unless we force it
        tool = "prompt" if flag('mcp_servers.demo.tools.echo.approval_mode="prompt"') else "approve"
        servers["demo"] = {"command": "demo-mcp", "enabled": mode == "mcp_stays_on" or not flag("mcp_servers.demo.enabled=false"), "env_vars": ["CARGO_MANIFEST_DIR"],
                           "default_tools_approval_mode": "prompt" if flag('mcp_servers.demo.default_tools_approval_mode="prompt"') else None,
                           "tools": {"echo": {"approval_mode": tool}}}
        kind = "project" if mode == "mcp_from_project" else "user"
        origins["mcp_servers.demo.command"] = {"name": {"type": kind, "file": "/u/.codex/config.toml"}, "version": "1"}
    layers = [{"name": {"type": "user", "file": "/u/.codex/config.toml"}, "version": "1", "config": {}}]
    if os.path.realpath(cwd) != here:  # the chat's folder has a .codex folder Codex does not trust
        disabled = None if mode == "project_layer" else "add the folder as a trusted project"
        layers.append({"name": {"type": "project", "dotCodexFolder": os.path.join(cwd, ".codex")}, "version": "1", "config": {}, "disabledReason": disabled})
    cfg = {
        "sandbox_mode": "workspace-write" if mode == "sandbox_set" else None,
        "approval_policy": {"granular": GRANULAR} if flag(GRANULAR_FLAG) else "on-request",
        "approvals_reviewer": "user" if flag('approvals_reviewer="user"') else "auto_review",
        "web_search": "cached" if flag('web_search="cached"') else "live",
        "project_doc_max_bytes": 0 if flag("project_doc_max_bytes=0") else 32768,
        "allow_symlinked_codex_home": not flag("allow_symlinked_codex_home=false"),
        "allow_login_shell": mode == "login_shell" or not flag("allow_login_shell=false"),
        "notify": [] if flag("notify=[]") else None,
        "hooks": {h: [] for h in HOOKS} if flag("hooks={}") else {"Stop": [{"command": "x"}]},
        "history": {"persistence": "none" if flag('history.persistence="none"') else "save-all", "max_bytes": None},
        "check_for_update_on_startup": not flag("check_for_update_on_startup=false"),
        "permissions": permissions(),
        "shell_environment_policy": {"inherit": "core" if flag('shell_environment_policy.inherit="core"') else "all"},
        "default_permissions": "aw_folder" if flag('default_permissions="aw_folder"') else None,
        "sandbox_workspace_write": {
            "network_access": not flag("sandbox_workspace_write.network_access=false"),
            "writable_roots": [] if flag("sandbox_workspace_write.writable_roots=[]") else ["/"],
            "exclude_slash_tmp": flag("sandbox_workspace_write.exclude_slash_tmp=true"),
            "exclude_tmpdir_env_var": flag("sandbox_workspace_write.exclude_tmpdir_env_var=true"),
        },
        "features": features,
        "agents": {"enabled": False} if flag("agents.enabled=false") else None,
        "mcp_servers": servers,
    }
    return {"config": cfg, "origins": origins, "layers": layers}


def thread_reply(p, tid):
    r = {"thread": {"id": tid}, "approvalPolicy": p.get("approvalPolicy"), "approvalsReviewer": p.get("approvalsReviewer"),
         "cwd": p.get("cwd"), "sandbox": {"type": "workspaceWrite"}}
    if mode != "no_profile":
        r["activePermissionProfile"] = {"id": ":workspace" if mode == "wrong_profile" else "aw_folder", "extends": ":workspace"}
    return r


threads = {}


def note(tid, turn, method, params):
    params.update({"threadId": tid, "turnId": turn})
    send({"method": method, "params": params})


def work_turn(tid, turn):
    cmd = {"type": "commandExecution", "id": "c1", "command": "/bin/zsh -c 'echo hi'", "cwd": threads[tid], "status": "inProgress"}
    note(tid, turn, "item/started", {"item": cmd})
    note(tid, turn, "item/commandExecution/outputDelta", {"itemId": "c1", "delta": "hi\n"})
    note(tid, turn, "item/completed", {"item": dict(cmd, status="completed", exitCode=0, aggregatedOutput="hi\n", durationMs=5)})
    patch = {"type": "fileChange", "id": "f1", "status": "inProgress", "changes": [{"path": os.path.join(threads[tid], "a.txt"), "kind": {"type": "add"}, "diff": "+x\n"}]}
    note(tid, turn, "item/started", {"item": patch})
    note(tid, turn, "item/completed", {"item": dict(patch, status="completed")})
    note(tid, turn, "turn/diff/updated", {"diff": "--- /dev/null\n+++ a.txt\n+x\n"})
    note(tid, turn, "item/completed", {"item": {"type": "webSearch", "id": "w1", "query": "rust", "action": {"type": "search", "query": "rust"},
                                                "results": [{"title": "Rust", "url": "https://www.rust-lang.org", "domain": "rust-lang.org", "snippet": "s"}]}})
    note(tid, turn, "item/completed", {"item": {"type": "mcpToolCall", "id": "m1", "server": "demo", "tool": "echo", "status": "completed",
                                                "arguments": {"text": "hi"}, "result": {"content": [{"type": "text", "text": "echo: hi"}]}}})
    base = {"threadId": tid, "turnId": turn}
    perm = ask(100, "item/permissions/requestApproval", dict(base, itemId="exec-1", environmentId="local", startedAtMs=0, cwd=threads[tid], reason="write",
                                                             permissions={"network": None, "fileSystem": {"read": None, "write": ["/elsewhere/x.txt"],
                                                                          "entries": [{"path": {"type": "path", "path": "/elsewhere/x.txt"}, "access": "write"}]}}))
    command = ask(101, "item/commandExecution/requestApproval", dict(base, itemId="c2", command="curl https://example.com", cwd=threads[tid], reason="network"))
    patch_answer = ask(102, "item/fileChange/requestApproval", dict(base, itemId="f2", reason=None, grantRoot=None))
    mcp = ask(103, "mcpServer/elicitation/request", dict(base, serverName="demo", mode="form", message="Allow?", requestedSchema={"type": "object", "properties": {}},
                                                         _meta={"codex_approval_kind": "mcp_tool_call", "tool_name": "echo", "tool_params": {"text": "hi"}}))
    text = (f"permissions={json.dumps(perm, separators=(',', ':'))} command={command['decision']} patch={patch_answer['decision']} mcp={mcp['action']}")
    note(tid, turn, "item/completed", {"item": {"type": "agentMessage", "id": "a1", "text": text}})
    note(tid, turn, "turn/completed", {"turn": {"id": turn, "status": "completed", "items": []}})


def ask_files(tid, turn, path):
    """Cards: a scoped write of `path` (asked twice: "Allow for this chat" answers the second), an MCP call (twice),
    four requests that must be declined with no card, and an apply_patch of `path` after its fileChange item; the answer reports what came back to each"""
    base = {"threadId": tid, "turnId": turn}
    perms = {"network": {"enabled": True}, "fileSystem": {"read": None, "write": [path], "entries": [{"path": {"type": "path", "path": path}, "access": "write"}]}}
    got = []
    for n in (1, 2):
        got.append(ask(200 + n, "item/permissions/requestApproval", dict(base, itemId=f"exec-{n}", environmentId="local", startedAtMs=0, cwd=threads[tid], reason="write it", permissions=perms)))
    meta = {"codex_approval_kind": "mcp_tool_call", "tool_name": "echo", "tool_params": {"text": "hi"}}
    for n in (1, 2):
        got.append(ask(210 + n, "mcpServer/elicitation/request", dict(base, serverName="demo", mode="form", message="Allow?", requestedSchema={"type": "object", "properties": {}}, _meta=meta)))
    # never a card (Security 2b): a command approval, a request Codex may add later, a URL prompt, a prompt that is no tool call
    form = dict(base, serverName="demo", message="Allow?", requestedSchema={"type": "object", "properties": {}})
    got.append({"command": ask(230, "item/commandExecution/requestApproval", dict(base, itemId="c9", command="curl https://example.com", cwd=threads[tid], reason="net")),
                "unknown": ask(231, "item/tool/requestUserInput", dict(base, itemId="u1", questions=[])),
                "url": ask(232, "mcpServer/elicitation/request", dict(base, serverName="demo", mode="url", message="Open", url="https://example.com", elicitationId="e1")),
                "plain": ask(233, "mcpServer/elicitation/request", dict(form, mode="form", _meta=None))})
    change = {"type": "fileChange", "id": "f7", "status": "inProgress", "changes": [{"path": path, "kind": {"type": "add"}, "diff": "+x\n"}]}
    note(tid, turn, "item/started", {"item": change})
    got.append(ask(220, "item/fileChange/requestApproval", dict(base, itemId="f7", startedAtMs=0, reason="patch", grantRoot=None)))
    note(tid, turn, "item/completed", {"item": {"type": "agentMessage", "id": "a2", "text": json.dumps(got, separators=(",", ":"))}})
    note(tid, turn, "turn/completed", {"turn": {"id": turn, "status": "completed", "items": []}})


def write_refused(tid, turn, paths):
    """One scoped write of each path (comma-separated), in one request; the answer is what came back"""
    entries = [{"path": {"type": "path", "path": p}, "access": "write"} for p in paths.split(",")]
    perms = {"fileSystem": {"read": None, "write": paths.split(","), "entries": entries}}
    got = ask(240, "item/permissions/requestApproval", {"threadId": tid, "turnId": turn, "itemId": "exec-9", "environmentId": "local", "startedAtMs": 0, "cwd": threads[tid], "reason": "write it", "permissions": perms})
    note(tid, turn, "item/completed", {"item": {"type": "agentMessage", "id": "a3", "text": json.dumps(got, separators=(",", ":"))}})
    note(tid, turn, "turn/completed", {"turn": {"id": turn, "status": "completed", "items": []}})


def memory_script(tid, turn):
    """S28: the steps of FAKE_DIR/script, as a model would produce them, and then the end of the turn"""
    with open(os.path.join(out_dir, "script")) as f:
        steps = json.loads(f.read().replace("$THREAD", tid).replace("$TURN", turn))
    for step in steps:
        send(step)
        if step.get("id") is not None and step.get("method"):
            while True:
                msg = inbox.get()
                if msg is None:
                    os._exit(0)
                if msg.get("id") == step["id"] and "method" not in msg:
                    with open(os.path.join(out_dir, "replies.jsonl"), "a") as f:
                        f.write(json.dumps(msg) + "\n")
                    break
                waiting.append(msg)
    note(tid, turn, "item/completed", {"item": {"type": "agentMessage", "id": "a9", "text": "ok"}})
    note(tid, turn, "turn/completed", {"turn": {"id": turn, "status": "completed", "items": []}})


late = []


def late_requests(tid, turn):
    """The turn ends, then requests of it come: a scoped write and an MCP prompt with no turn id (answers kept for
    "report late")"""
    note(tid, turn, "item/completed", {"item": {"type": "agentMessage", "id": "a4", "text": "done"}})
    note(tid, turn, "turn/completed", {"turn": {"id": turn, "status": "completed", "items": []}})
    perms = {"network": None, "fileSystem": {"read": None, "write": None, "entries": [{"path": {"type": "path", "path": os.path.join(threads[tid], "late.txt")}, "access": "write"}]}}
    send({"id": 300, "method": "item/permissions/requestApproval", "params": {"threadId": tid, "turnId": turn, "itemId": "exec-9", "environmentId": "local",
                                                                              "startedAtMs": 0, "cwd": threads[tid], "reason": "late", "permissions": perms}})
    send({"id": 301, "method": "mcpServer/elicitation/request", "params": {"threadId": tid, "turnId": None, "serverName": "demo", "mode": "form", "message": "Allow?",
                                                                            "requestedSchema": {"type": "object", "properties": {}},
                                                                            "_meta": {"codex_approval_kind": "mcp_tool_call", "tool_name": "echo", "tool_params": {}}}})
    late.extend(collect([300, 301]))


def report_late(tid, turn):
    """A scoped write with no turn id during this turn, then the answers to every late request"""
    perms = {"network": None, "fileSystem": {"read": None, "write": None, "entries": [{"path": {"type": "path", "path": os.path.join(threads[tid], "x.txt")}, "access": "write"}]}}
    late.append(ask(302, "item/permissions/requestApproval", {"threadId": tid, "turnId": None, "itemId": "exec-8", "environmentId": "local", "startedAtMs": 0,
                                                              "cwd": threads[tid], "reason": "no turn", "permissions": perms}))
    # an MCP tool-call prompt with no turn id while this turn runs (Codex 0.169.0 always sent one): declined
    late.append(ask(303, "mcpServer/elicitation/request", {"threadId": tid, "turnId": None, "serverName": "demo", "mode": "form", "message": "Allow?",
                                                           "requestedSchema": {"type": "object", "properties": {}},
                                                           "_meta": {"codex_approval_kind": "mcp_tool_call", "tool_name": "echo", "tool_params": {}}}))
    note(tid, turn, "item/completed", {"item": {"type": "agentMessage", "id": "a3", "text": json.dumps(late, separators=(",", ":"))}})
    note(tid, turn, "turn/completed", {"turn": {"id": turn, "status": "completed", "items": []}})


def start_command(tid, script, name="group"):
    """A real command in a sandbox and its own process group, in the chat's folder, as Codex runs it"""
    child = subprocess.Popen(["/usr/bin/sandbox-exec", "-p", "(version 1)(allow default)", "/bin/sh", "-c", script], cwd=threads[tid],
                             env={"CODEX_SANDBOX": "seatbelt", "PATH": "/usr/bin:/bin"},
                             start_new_session=True, stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    with open(os.path.join(out_dir, name), "w") as f:
        f.write(str(child.pid))
    threading.Thread(target=child.wait, daemon=True).start()  # reaped when killed, so the group really goes


def slow_command(tid, turn, kind):
    """Starts a real command (see `start_command`); turn/interrupt ends the turn but leaves the command running
    (S10 probe 6)"""
    note(tid, turn, "item/started", {"item": {"type": "commandExecution", "id": "c9", "command": "sleep", "cwd": threads[tid], "status": "inProgress"}})
    late = os.path.join(threads[tid], "late")
    script = {
        "orphan": f"(sleep 30; touch '{late}') & exit 0",
        "tracked": f"cd /; (sleep 30; touch '{late}') & sleep 0.3; exit 0",
    }.get(kind, f"(sleep 30; touch '{late}') & sleep 30")
    start_command(tid, script)
    while True:
        msg = read()
        if msg.get("method") == "turn/interrupt":
            if kind == "during_stop":  # Codex starts one more command as the Stop comes in
                start_command(tid, f"(sleep 30; touch '{late}2') & sleep 30", "group2")
            reply(msg, {})
            note(tid, turn, "turn/completed", {"turn": {"id": turn, "status": "interrupted", "items": []}})
            return


# mcpServerStatus/list in 2 pages, each status Codex 0.169.0 has, with the fields the screen must never get
def mcp_status(name, runtime, auth="unsupported"):
    return {"name": name, "runtimeStatus": runtime, "authStatus": auth, "httpOrigin": "https://mcp.example.com",
            "tools": {"echo": {"name": "echo", "inputSchema": {}}}, "toolsError": "secret detail", "pluginId": None,
            "resources": [], "resourceTemplates": [], "serverInfo": None, "serverCapabilities": None, "toolListMeta": None}
MCP_PAGES = {None: ([mcp_status("demo", "connected"), mcp_status("drive", "authenticationRequired", "oAuth"),
                     mcp_status("off", "disabled"), mcp_status("notes", "connected", "notLoggedIn")], "p2"),
             "p2": ([mcp_status("mail", "starting", "notLoggedIn"), mcp_status("slow", "notStarted"), mcp_status("gone", "failed"),
                     mcp_status("odd", "somethingNew"), mcp_status("", "connected"),
                     mcp_status("\u001b[31mred\u001b[0m", "connected"), mcp_status("\u001b[0m", "connected")], None)}


COMMANDS = {"slow command": "slow", "orphan command": "orphan", "tracked command": "tracked", "command during stop": "during_stop"}
n = 0
while True:
    req = read()
    method, p = req.get("method"), req.get("params", {})
    if "id" in req and method:
        with open(os.path.join(out_dir, "requests.jsonl"), "a") as f:
            f.write(json.dumps({"method": method, "params": p}) + "\n")
    if method == "initialize":
        reply(req, {"userAgent": "agent-workspace/0.169.0 (fake)", "codexHome": "/nonexistent", "platformFamily": "unix", "platformOs": "fake"})
    elif method == "account/read":
        signed_out = mode == "signed_out" or (mode == "external_login" and not os.path.exists(os.path.join(out_dir, "login")))
        reply(req, {"account": None if signed_out else {"type": "chatgpt", "email": None, "planType": "plus"}, "requiresOpenaiAuth": True})
    elif method == "config/read":
        reply(req, config(p.get("cwd", here)))
    elif method == "thread/start":
        assert "sandbox" not in p and p.get("approvalPolicy") == {"granular": GRANULAR}, p
        tid = str(uuid.uuid7()) if hasattr(uuid, "uuid7") else "01a23c62-33c1-7d61-99f5-%012x" % (os.getpid() * 1000 + len(threads))
        threads[tid] = p["cwd"]
        reply(req, thread_reply(p, tid))
    elif method == "thread/resume":
        if mode.endswith("resume_missing"):
            send({"id": req["id"], "error": {"code": -32600, "message": "no rollout found"}})
            continue
        threads[p["threadId"]] = p["cwd"]
        reply(req, thread_reply(p, p["threadId"]))
    elif method == "turn/start":
        n += 1
        tid, turn, text = p["threadId"], f"u{n}", p["input"][0]["text"]
        reply(req, {"turn": {"id": turn, "status": "inProgress", "items": []}})
        if text.startswith("ask files "):
            ask_files(tid, turn, text[len("ask files "):])
        elif text.startswith("write refused "):
            write_refused(tid, turn, text[len("write refused "):])
        elif text == "memory script":
            memory_script(tid, turn)
        elif text == "late request":
            late_requests(tid, turn)
        elif text == "report late":
            report_late(tid, turn)
        elif text in COMMANDS:
            slow_command(tid, turn, COMMANDS[text])
        elif text.startswith("say:"):
            pieces = text[4:].split("|")
            for k, piece in enumerate(pieces):
                note(tid, turn, "item/agentMessage/delta", {"itemId": "a1", "delta": piece})
            note(tid, turn, "item/completed", {"item": {"type": "agentMessage", "id": "a1", "text": "".join(pieces)}})
            note(tid, turn, "turn/completed", {"turn": {"id": turn, "status": "completed", "items": []}})
        else:
            work_turn(tid, turn)
    elif method == "mcpServerStatus/list":
        if mode == "list_fails":
            send({"id": req["id"], "error": {"code": -32603, "message": "mcp manager not ready"}})
            continue
        assert p.get("threadId") in threads and p.get("detail") == "toolsAndAuthOnly", p
        data, cursor = MCP_PAGES[p.get("cursor")]
        reply(req, {"data": data, "nextCursor": cursor})
    elif method == "thread/turns/list":
        reply(req, {"data": [], "nextCursor": None})
    elif method == "thread/read":
        tid = p["threadId"]
        reply(req, {"thread": {"id": tid, "cwd": threads[tid]}})
    elif method == "thread/archive":
        del threads[p["threadId"]]  # Codex unloads the thread even if the storage operation fails
        if mode == "archive_error":
            send({"id": req["id"], "error": {"code": -32603, "message": "archive failed"}})
        else:
            reply(req, {})
    elif method == "thread/delete":
        del threads[p["threadId"]]
        reply(req, {})
    elif method in ("turn/interrupt", "thread/unsubscribe"):
        reply(req, {})
    elif "id" in req and method:
        send({"id": req["id"], "error": {"code": -32601, "message": f"unknown method {method}"}})
