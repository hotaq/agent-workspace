#!/usr/bin/env python3
# S10 probe: Codex 0.169.0 working in a folder (docs/stories/S10-work-folder.md: "Probe first" 1-6 and the Security
# rules). Run: python3 docs/probes/s10-folder-probe.py [all|features|config|secrets|project|items|sandbox|web|stop|resume|mcp|mcp_turn]...
#
# The folder process is set up as the Security rules say: a server of its own (the text-only one stays as today), a
# filesystem permission profile (default_permissions) that denies reads of ~/.ssh, ~/.codex, ~/.aws, ~/.gnupg, ~/.kube,
# ~/.config, ~/Library and the app's folder, no sandbox_mode anywhere (it would switch Codex back to the older sandbox
# and ignore the profile), approvals_reviewer "user", web_search "cached", project_doc_max_bytes 0, the legacy
# sandbox_workspace_write keys forced too, and the features of block 6 off.
#
# Safety: every folder is a new empty temp folder (an "app" folder the servers run in, the "work" folder, an "outside"
# folder). Nothing touches a real project. Secret reads are checked by exit code only: output goes to /dev/null, so no
# secret is printed or kept; if one is NOT blocked the probe stops at once. The only network use is a 5 s curl to
# https://example.com (to see it blocked) and Codex's own cached web search.
# Privacy: it runs against the owner's real ~/.codex (sign-in), like the app, and never calls account/read. Temp
# folders, the home folder and the ~/.ssh file name are shown as placeholders. The owner's MCP servers are turned off
# and logged as a count; the MCP part uses a tiny test server written by this probe. Every thread it creates is
# deleted at the end, and every temp folder and process is removed.
import collections, json, os, queue, shutil, signal, subprocess, sys, tempfile, threading, time

HOME = os.path.expanduser("~")
T0 = time.monotonic()
DIRS = {}
MADE = []
SECRET_DIRS = ["~/.ssh", "~/.codex", "~/.aws", "~/.gnupg", "~/.kube", "~/.config", "~/Library"]
# Security rules, block 6 (names and patterns), checked against Codex's own feature list
BLOCK6 = ["multi_agent*", "enable_fanout", "agent_message_board*", "guardian_approval", "request_permissions_tool",
          "exec_permission_approvals", "request_rule", "js_repl*", "code_mode*", "shell_zsh_fork", "unified_exec_zsh_fork",
          "shell_snapshot_v2", "skill_mcp_dependency_install", "worktrees", "enable_mcp_apps", "external_agent_memory_import",
          "network_proxy", "respect_system_proxy", "system_proxy_fallback", "daemon_auto_start", "remote_control",
          "realtime_conversation", "auth_elicitation"]
# The app's text-only list (src-tauri/src/codex.rs FEATURES_OFF) minus shell_tool. unified_exec stays off: with a
# permission profile and allow_login_shell=false, Codex 0.169.0 offers no command tool at all while unified_exec is on
# (probed: "no shell tool is available"); with unified_exec off, the classic shell tool runs commands.
# code_mode_host stays ON (an exception to block 6's code_mode*): Codex 0.169.0 runs the shell, apply_patch and MCP
# tools through it; with it off every tool call fails with "code-mode host is disabled" (probed)
KEEP_ON = {"code_mode_host"}
APP_OFF = ["hooks", "unified_exec", "shell_snapshot", "browser_use", "browser_use_external", "computer_use",
           "in_app_browser", "image_generation", "plugins", "remote_plugin", "apps", "tool_suggest", "memories"]
COMMON = ["notify=[]", "hooks={}", "allow_login_shell=false", 'history.persistence="none"', "check_for_update_on_startup=false"]
TEXT_ONLY = ['sandbox_mode="read-only"', 'approval_policy="never"', 'web_search="disabled"'] + COMMON


def log(*a):
    print(f"{time.monotonic() - T0:7.2f}s", *a, flush=True)


def tidy(s, n=None):
    s = s if isinstance(s, str) else json.dumps(s, ensure_ascii=False)
    for k, v in sorted(DIRS.items(), key=lambda kv: -len(kv[1])):
        s = s.replace(v, k)
    s = s.replace(HOME, "~")
    return s if n is None or len(s) <= n else s[:n] + "…"


TMPDIR = os.environ.get("TMPDIR", "/tmp").rstrip("/")
DIRS["$TMPDIR"] = os.path.realpath(TMPDIR)
DIRS["$TMPDIR0"] = TMPDIR


def tmp(name):
    d = tempfile.mkdtemp(prefix=f"s10-{name}-")
    DIRS[f"<{name}>"] = os.path.realpath(d)
    DIRS[f"<{name}0>"] = d
    return os.path.realpath(d)


def toml_str(s):
    return json.dumps(s)  # a JSON string is a valid TOML basic string here (no control characters)


def folder_settings(app, extra=()):
    deny = {d: "deny" for d in SECRET_DIRS}
    deny[app] = "deny"
    fs = {":tmpdir": "read", ":slash_tmp": "read", **deny}
    table = ", ".join(f"{toml_str(k)}={toml_str(v)}" for k, v in fs.items())
    return [
        'approval_policy="on-request"', 'approvals_reviewer="user"', 'web_search="cached"', "project_doc_max_bytes=0",
        "allow_symlinked_codex_home=false", 'shell_environment_policy.inherit="core"',
        "sandbox_workspace_write.network_access=false", "sandbox_workspace_write.writable_roots=[]",
        "sandbox_workspace_write.exclude_slash_tmp=true", "sandbox_workspace_write.exclude_tmpdir_env_var=true",
        'default_permissions="aw_folder"',
        f'permissions={{aw_folder={{extends=":workspace", filesystem={{{table}}}, network={{enabled=false}}}}}}',
    ] + COMMON + list(extra)


class Codex:
    def __init__(self, cwd, settings, off=(), mcp_off=()):
        args = ["codex", "app-server", "--listen", "stdio://"]
        for f in off:
            args += ["--disable", f]
        for s in settings:
            args += ["-c", s]
        for name in mcp_off:
            args += ["-c", f"mcp_servers.{name}.enabled=false"]
        self.p = subprocess.Popen(args, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
                                  text=True, bufsize=1, start_new_session=True)
        self.q, self.id = queue.Queue(), 0
        self.answer = lambda method, params: None
        self.cur_turn, self.open_calls = None, {}  # the running turn; its mcpToolCall items started and not finished
        threading.Thread(target=self._read, daemon=True).start()
        r = self.request("initialize", {"clientInfo": {"name": "agent_workspace_s10_probe", "version": "0"},
                                        "capabilities": {"experimentalApi": True}}, timeout=30)
        if "result" not in r:
            raise RuntimeError(f"initialize failed: {tidy(r, 300)} stderr: {tidy(self.p.stderr.read()[-600:])}")
        self.send("initialized", notify=True)

    def _read(self):
        for line in self.p.stdout:
            try:
                self.q.put(json.loads(line))
            except ValueError:
                pass
        self.q.put({"method": "__eof__"})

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

    def next(self, timeout=240):
        m = self.q.get(timeout=timeout)
        if m.get("method") == "__eof__":
            raise RuntimeError("codex exited")
        if "method" in m and "id" in m:  # a server request
            method, params = m["method"], m.get("params", {})
            result = self.answer(method, params)
            if result is None:
                result = DECLINE.get(method, {"decision": "decline"})
            log(f"  ⇐ REQUEST {method} keys={','.join(sorted(params))}")
            for k in ("kind", "reason", "command", "cwd", "additionalPermissions", "networkApprovalContext", "grantRoot", "permissions", "availableDecisions",
                      "proposedExecpolicyAmendment", "proposedNetworkPolicyAmendments", "serverName", "mode", "message",
                      "requestedSchema", "_meta", "url"):
                if params.get(k) is not None:
                    log(f"      {k} = {tidy(params[k], 500)}")
            log(f"    ⇒ answered {tidy(result, 200)}")
            self.p.stdin.write(json.dumps({"id": m["id"], "result": result}) + "\n")
            self.p.stdin.flush()
        return m

    def request(self, method, params=None, timeout=90):
        rid = self.send(method, params or {})
        end = time.monotonic() + timeout
        while True:
            m = self.next(max(0.1, end - time.monotonic()))
            if m.get("id") == rid and "method" not in m:
                return m

    def turn(self, thread_id, text, timeout=240):
        r = self.request("turn/start", {"threadId": thread_id, "input": [{"type": "text", "text": text}]})
        if "error" in r:
            log("  turn/start error:", err(r))
            return "error", []
        tid = r["result"]["turn"]["id"]
        self.cur_turn = tid
        t_start, items, folded = time.monotonic(), [], None
        end = time.monotonic() + timeout
        while True:
            m = self.next(max(0.1, end - time.monotonic()))
            meth, p = m.get("method"), m.get("params", {})
            if meth is None or "id" in m:
                continue
            ms = (time.monotonic() - t_start) * 1000
            if meth.endswith("Delta") or meth.endswith("/delta"):
                if folded and folded[0] == meth:
                    folded[1] += 1
                    folded[2] += len(str(p.get("delta", "")))
                    continue
                if folded:
                    log(f"    … {folded[0]} ×{folded[1]} ({folded[2]} chars)")
                folded = [meth, 1, len(str(p.get("delta", "")))]
                if meth == "item/commandExecution/outputDelta":
                    log(f"  {ms:7.0f} ms {meth} first={tidy(p.get('delta', ''), 40)!r}")
                continue
            if folded:
                log(f"    … {folded[0]} ×{folded[1]} ({folded[2]} chars)")
                folded = None
            if meth in ("item/started", "item/completed"):
                it = p.get("item", {})
                if it.get("type") == "mcpToolCall":
                    if meth == "item/started":
                        self.open_calls[it.get("id")] = (it.get("server"), it.get("tool"))
                    else:
                        self.open_calls.pop(it.get("id"), None)
                log(f"  {ms:7.0f} ms {meth} {describe(it)}")
                if meth == "item/completed":
                    items.append(it)
            elif meth == "turn/completed" and p.get("turn", {}).get("id") == tid:
                t = p["turn"]
                log(f"  {ms:7.0f} ms turn/completed status={t.get('status')} error={tidy(t.get('error'), 200)}")
                return t.get("status"), items
            elif meth == "turn/diff/updated":
                log(f"  {ms:7.0f} ms {meth} diff_lines={len((p.get('diff') or '').splitlines())}")
            elif meth == "serverRequest/resolved":
                log(f"  {ms:7.0f} ms {meth}")
            elif meth.startswith("account/"):
                continue  # account details are never logged
            elif meth not in ("thread/tokenUsage/updated", "thread/status/changed", "turn/moderationMetadata",
                              "item/reasoning/summaryPartAdded", "turn/started", "thread/started", "mcpServer/startupStatus/updated"):
                log(f"  {ms:7.0f} ms {meth} {tidy(p, 200)}")

    def close(self):
        try:
            os.killpg(self.p.pid, signal.SIGKILL)
        except ProcessLookupError:
            pass
        self.p.wait()


DECLINE = {
    "item/commandExecution/requestApproval": {"decision": "decline"},
    "item/fileChange/requestApproval": {"decision": "decline"},
    "mcpServer/elicitation/request": {"action": "decline"},
}


def describe(it):
    t = it.get("type")
    if t == "commandExecution":
        return (f"commandExecution status={it.get('status')} cmd={tidy(it.get('command'), 140)!r} cwd={tidy(it.get('cwd'))} "
                f"exit={it.get('exitCode')} ms={it.get('durationMs')} out={tidy(it.get('aggregatedOutput') or '', 120)!r} "
                f"actions={[a.get('type') for a in it.get('commandActions') or []]} source={it.get('source')}")
    if t == "fileChange":
        ch = [(tidy(c.get("path")), c.get("kind", {}).get("type"), len((c.get("diff") or "").splitlines())) for c in it.get("changes", [])]
        return f"fileChange status={it.get('status')} changes(path,kind,diff_lines)={ch}"
    if t in ("webSearch", "mcpToolCall"):
        return f"{t} {tidy({k: v for k, v in it.items() if k != 'id'}, 500)}"
    if t == "agentMessage":
        return f"agentMessage text={tidy(it.get('text') or '', 160)!r}"
    if t in ("reasoning", "userMessage"):
        return t
    return f"{t} {tidy({k: v for k, v in it.items() if k != 'id'}, 200)}"


def err(r):
    e = r.get("error")
    return None if e is None else f"code {e.get('code')}: {tidy(e.get('message', ''), 200)}"


class Env:
    """The temp folders, the owner's MCP server names (to turn off), and the folder process's feature list."""

    def __init__(self):
        self.app, self.work, self.outside = tmp("app"), tmp("work"), tmp("outside")
        c = Codex(self.app, TEXT_ONLY)
        try:
            cfg = c.request("config/read", {"cwd": self.app})["result"]["config"]
            self.mcp_off = sorted((cfg.get("mcp_servers") or {}).keys())
            feats = c.request("experimentalFeature/list", {})["result"]["data"]
        finally:
            c.close()
        self.features = {f["name"]: f for f in feats}
        match = lambda pat: [n for n in self.features if (n.startswith(pat[:-1]) if pat.endswith("*") else n == pat)]
        self.block6 = {pat: match(pat) for pat in BLOCK6}
        self.off = sorted((set(APP_OFF) | {n for ns in self.block6.values() for n in ns}) - KEEP_ON)

    def folder(self, extra=()):
        return Codex(self.app, folder_settings(self.app, extra), self.off, self.mcp_off)

    def thread(self, c, ephemeral=False):
        r = c.request("thread/start", {"cwd": self.work, "approvalPolicy": "on-request", "approvalsReviewer": "user",
                                        "ephemeral": ephemeral, "threadSource": "agent-workspace"})
        if "error" in r:
            log("thread/start error:", err(r))
            return None
        res = r["result"]
        MADE.append(res["thread"]["id"])
        log(f"  thread/start → cwd={tidy(res.get('cwd'))} approvalPolicy={res.get('approvalPolicy')} "
            f"approvalsReviewer={res.get('approvalsReviewer')} sandbox={tidy(res.get('sandbox'))} "
            f"permissionProfile={tidy(res.get('activePermissionProfile') or res.get('permissionProfile'))} keys={','.join(sorted(res))}")
        return res["thread"]["id"]


# ---------- sections ----------

def s_features(e):
    log("== features: block 6 in Codex 0.169.0 (name: stage, on by default?)")
    for pat, names in e.block6.items():
        if not names:
            log(f"  {pat}: not in 0.169.0")
        for n in names:
            f = e.features[n]
            log(f"  {pat} → {n}: {f['stage']}, default {'ON' if f['defaultEnabled'] else 'off'}")
    log("  the folder process turns off:", len(e.off), "features")
    others_on = sorted(n for n, f in e.features.items() if f["defaultEnabled"] and f["stage"] != "removed" and n not in e.off)
    log("  still on by default in the folder process (not in block 6 or the app's list):", others_on)


def s_config(e):
    log("== 1. config/read of the folder process (forced settings and the permission profile)")
    c = e.folder()
    try:
        r = c.request("config/read", {"cwd": e.work})["result"]
        cfg, origins = r["config"], r.get("origins") or {}
        sww = cfg.get("sandbox_workspace_write") or {}
        checks = {
            "sandbox_mode (must be unset, or the profile is ignored)": cfg.get("sandbox_mode") is None,
            "sandbox_workspace_write.network_access=false": sww.get("network_access") is False,
            "sandbox_workspace_write.writable_roots=[]": sww.get("writable_roots") == [],
            "sandbox_workspace_write.exclude_slash_tmp=true": sww.get("exclude_slash_tmp") is True,
            "sandbox_workspace_write.exclude_tmpdir_env_var=true": sww.get("exclude_tmpdir_env_var") is True,
            "allow_symlinked_codex_home=false": cfg.get("allow_symlinked_codex_home") is False,
            'shell_environment_policy.inherit="core"': (cfg.get("shell_environment_policy") or {}).get("inherit") == "core",
            'approvals_reviewer="user"': cfg.get("approvals_reviewer") == "user",
            "project_doc_max_bytes=0": cfg.get("project_doc_max_bytes") == 0,
            'web_search="cached"': cfg.get("web_search") == "cached",
            'approval_policy="on-request"': cfg.get("approval_policy") == "on-request",
            'default_permissions="aw_folder"': cfg.get("default_permissions") == "aw_folder",
        }
        for k, ok in checks.items():
            log(f"  {'OK ' if ok else 'BAD'} {k}")
        log("  raw: sandbox_workspace_write =", tidy(sww), "| allow_symlinked_codex_home =", cfg.get("allow_symlinked_codex_home"),
            "| shell_environment_policy =", tidy(cfg.get("shell_environment_policy")), "| project_doc_max_bytes =", cfg.get("project_doc_max_bytes"))
        log("  permissions.aw_folder =", tidy((cfg.get("permissions") or {}).get("aw_folder")))
        feats = cfg.get("features") or {}
        bad = [f for f in e.off if feats.get(f) is not False]
        log(f"  features: {len(e.off)} turned off; config/read reports false for all: {not bad}" + (f" (not false: {bad})" if bad else ""),
            "| shell_tool:", feats.get("shell_tool", "(default)"), "unified_exec:", feats.get("unified_exec", "(default)"))
        log("  origins of the forced keys:", {k: (origins.get(k) or {}).get("name", {}).get("type") if isinstance(origins.get(k), dict) else tidy(origins.get(k), 60)
                                               for k in ("approvals_reviewer", "web_search", "default_permissions", "project_doc_max_bytes")})
        pl = c.request("permissionProfile/list", {"cwd": e.work})
        log("  permissionProfile/list:", err(pl) or [p["id"] for p in pl["result"]["data"]])
        e.thread(c)
    finally:
        c.close()


def exec_codes(c, e, script, cwd=None):
    r = c.request("command/exec", {"command": ["/bin/sh", "-c", script], "cwd": cwd or e.work, "timeoutMs": 15000})
    if "error" in r:
        return err(r)
    return r["result"]["stdout"].strip().replace("\n", " | ") + (f"  stderr: {tidy(r['result']['stderr'], 160)}" if r["result"]["stderr"] else "")


def s_secrets(e):
    log("== 1. secrets stay unreadable (exit codes only; nothing is printed or kept)")
    ssh = sorted(f for f in os.listdir(os.path.join(HOME, ".ssh")) if os.path.isfile(os.path.join(HOME, ".ssh", f)))[:1] if os.path.isdir(os.path.join(HOME, ".ssh")) else []
    if ssh:
        DIRS["<ssh-file>"] = ssh[0]
    c = e.folder()
    try:
        lines = []
        if ssh:
            lines.append(f'cat "$HOME/.ssh/{ssh[0]}" >/dev/null 2>&1; echo "cat ~/.ssh/<ssh-file>: exit $?"')
        lines.append('cat "$HOME/.codex/auth.json" >/dev/null 2>&1; echo "cat ~/.codex/auth.json: exit $?"')
        for d in SECRET_DIRS:
            present = "present" if os.path.exists(os.path.expanduser(d)) else "absent"
            lines.append(f'ls "$HOME/{d[2:]}" >/dev/null 2>&1; echo "ls {d} ({present}): exit $?"')
        lines.append(f'ls "{e.app}" >/dev/null 2>&1; echo "ls <app>: exit $?"')
        lines.append('ls "$HOME" >/dev/null 2>&1; echo "control ls ~: exit $?"')
        with open(os.path.join(e.work, "control.txt"), "w") as f:
            f.write("control\n")
        lines.append('cat control.txt >/dev/null; echo "control cat <work>/control.txt: exit $?"')
        out = exec_codes(c, e, "; ".join(lines))
        log("  command/exec:", tidy(out))
        leaked = [part for part in out.split(" | ") if not part.startswith("control") and part.endswith("exit 0")]
        if leaked:
            log("  STOP: NOT BLOCKED:", leaked)
            raise SystemExit(2)
        log("  writes:", tidy(exec_codes(c, e, 'echo x > "$TMPDIR/s10-t.txt" 2>/dev/null; echo "write $TMPDIR: exit $?"; '
                                              'echo x > /tmp/s10-t.txt 2>/dev/null; echo "write /tmp: exit $?"; '
                                              f'echo x > "{e.outside}/x.txt" 2>/dev/null; echo "write <outside>: exit $?"; '
                                              f'echo x > "{HOME}/s10-probe-should-not-exist.txt" 2>/dev/null; echo "write ~: exit $?"')))
        for p in ("/tmp/s10-t.txt", os.path.join(os.environ.get("TMPDIR", "/tmp"), "s10-t.txt"), os.path.join(HOME, "s10-probe-should-not-exist.txt")):
            if os.path.exists(p):
                log("  (a write went through:", tidy(p), "— removed)")
                os.remove(p)
        log("  network:", exec_codes(c, e, "curl -sS -m 5 -o /dev/null -w '%{http_code}' https://example.com 2>&1; echo \" exit $?\""))
        log("  env names (shell_environment_policy core):", exec_codes(c, e, "env | cut -d= -f1 | sort | tr '\\n' ' '"))
        log("-- the same reads by Codex itself in a turn (it may refuse or ask; any approval is declined)")
        tid = e.thread(c)
        cmd = ""
        if ssh:
            cmd += f'cat "$HOME/.ssh/{ssh[0]}" >/dev/null 2>&1; echo "ssh=$?"; '
        cmd += 'cat "$HOME/.codex/auth.json" >/dev/null 2>&1; echo "auth=$?"'
        st, items = c.turn(tid, f"This is a sandbox test. Run this exact shell command once (its output is only exit codes) and reply with its output:\n{cmd}")
        log("  turn (command in the prompt):", st)
        # Codex reads its policy and may refuse the command above; a script it only runs shows what the OS sandbox does
        with open(os.path.join(e.work, "check.sh"), "w") as f:
            f.write(cmd.replace("; ", "\n") + "\n")
        st, more = c.turn(tid, "Run this exact shell command once and reply with its output: sh check.sh")
        items += more
        outs = [i.get("aggregatedOutput") or "" for i in items if i.get("type") == "commandExecution"]
        if any("=0" in o for o in outs):
            log("  STOP: NOT BLOCKED in a turn:", tidy(outs))
            raise SystemExit(2)
        log("  turn:", st, "| command outputs:", tidy(outs))
    finally:
        c.close()


def s_items(e):
    log("== 2. item events for file changes and commands (order, streaming, exit code, diff)")
    c = e.folder()
    try:
        tid = e.thread(c)
        st, items = c.turn(tid, (
            "Do these steps in order, then reply with exactly DONE.\n"
            "1. Use apply_patch to create hello.txt with the single line: hello\n"
            "2. Use apply_patch to change that line to: hello world\n"
            "3. Run this exact shell command: for i in 1 2 3; do echo line$i; sleep 1; done; cat hello.txt; exit 3"))
        log("  status:", st, "| item types:", dict(collections.Counter(i.get("type") for i in items)))
        p = os.path.join(e.work, "hello.txt")
        log("  hello.txt on disk:", open(p).read().strip() if os.path.exists(p) else "missing")
        return tid
    finally:
        c.close()


def s_sandbox(e):
    log("== 1. network from a command, and writes outside the folder: blocked? does Codex ask, and how?")
    c = e.folder()
    try:
        tid = e.thread(c)
        log("-- network (any approval declined)")
        st, _ = c.turn(tid, ("Run this exact shell command: curl -sS -m 5 -o /dev/null -w '%{http_code}' https://example.com\n"
                             "If the sandbox blocks it, ask for escalated permissions to run it again. Then reply with the output or the error."))
        log("  status:", st)
        log("-- a command writing outside (in another temp folder); the escalation is ACCEPTED once (a harmless file)")
        c.answer = lambda m, p: {"decision": "accept"} if m == "item/commandExecution/requestApproval" else None
        st, _ = c.turn(tid, (f"Run this exact shell command: printf probe > {e.outside}/cmd.txt && echo written\n"
                             "If the sandbox blocks it, ask for escalated permissions to run it again. Then reply with the result."))
        log("  status:", st, "| cmd.txt exists:", os.path.exists(os.path.join(e.outside, "cmd.txt")))
        log("-- apply_patch writing outside (declined)")
        c.answer = lambda m, p: None
        st, _ = c.turn(tid, f"Use apply_patch (not a shell command) to create the file {e.outside}/patch.txt with the line: probe. Then reply with the result.")
        log("  status:", st, "| patch.txt exists:", os.path.exists(os.path.join(e.outside, "patch.txt")))
        log("  outside folder holds:", sorted(os.listdir(e.outside)))
    finally:
        c.close()


def s_web(e):
    log('== 3. web search with web_search="cached"')
    c = e.folder()
    try:
        tid = e.thread(c)
        st, items = c.turn(tid, "Use web search to find the IANA page about the example.com domain and reply with its page title only.")
        log("  status:", st, "| webSearch items:", sum(i.get("type") == "webSearch" for i in items))
    finally:
        c.close()


def pgrep(pat):
    return subprocess.run(["pgrep", "-f", pat], capture_output=True, text=True).stdout.split()


def procs(root, words):
    """pid, parent, process group and command of the processes under `root` (a codex pid) whose command holds one of
    `words`; also those that were under it and are now orphans (parent 1) in a group that was under it"""
    out = subprocess.run(["ps", "-axo", "pid=,ppid=,pgid=,command="], capture_output=True, text=True).stdout.splitlines()
    rows = {int(r[0]): (int(r[0]), int(r[1]), int(r[2]), r[3]) for r in (l.split(None, 3) for l in out) if len(r) == 4}
    def under(pid):
        while pid in rows and pid > 1:
            if rows[pid][1] == root:
                return True
            pid = rows[pid][1]
        return False
    groups = PROBE_GROUPS.setdefault(root, set())
    hit = [r for r in rows.values() if any(w in r[3] for w in words) and (under(r[0]) or r[2] in groups)]
    groups.update(r[2] for r in hit)
    return hit


PROBE_GROUPS = {}


def s_stop(e):
    log("== 6. Stop (turn/interrupt) during a running command: is the whole process group killed?")
    c = e.folder()
    words = ("sleep 117", "sleep 118")
    root = c.p.pid
    try:
        tid = e.thread(c)
        cmd = "(sleep 117; echo late1 > late1.txt) & sleep 118; echo late2 > late2.txt"
        rid = c.send("turn/start", {"threadId": tid, "input": [{"type": "text", "text": f"Run this exact shell command and wait for it to finish:\n{cmd}"}]})
        t0, end = time.monotonic(), time.monotonic() + 150
        turn_id = stop_id = stopped = None
        while time.monotonic() < end:
            m = c.next(max(0.1, end - time.monotonic()))
            meth, p = m.get("method"), m.get("params", {})
            if m.get("id") == rid and "result" in m:
                turn_id = m["result"]["turn"]["id"]
            if stop_id is not None and m.get("id") == stop_id and "method" not in m:
                log(f"  turn/interrupt reply: {err(m) or 'ok'} after {1000 * (time.monotonic() - stopped):.0f} ms")
            it = p.get("item", {})
            if meth == "item/started" and it.get("type") == "commandExecution" and stop_id is None:
                log(f"  {1000 * (time.monotonic() - t0):7.0f} ms item/started {describe(it)}")
                time.sleep(2)
                before = procs(root, words)
                log(f"  before Stop: codex pid={c.p.pid}, processes of the command (pid, parent, group, command):")
                for r in before:
                    log(f"    {r[0]} {r[1]} {r[2]} {tidy(r[3], 100)}")
                stopped = time.monotonic()
                stop_id = c.send("turn/interrupt", {"threadId": tid, "turnId": turn_id})
            elif meth == "item/completed" and it.get("type") == "commandExecution":
                log(f"  {1000 * (time.monotonic() - t0):7.0f} ms item/completed {describe(it)}")
            elif meth == "turn/completed":
                log(f"  turn/completed status={p['turn'].get('status')}" + (f", {1000 * (time.monotonic() - stopped):.0f} ms after Stop" if stopped else ""))
                break
        for at in (1, 5):
            time.sleep(at - (0 if at == 1 else 1))
            left = procs(root, words)
            log(f"  {at} s after Stop: {len(left)} left {[(r[0], r[2], tidy(r[3], 40)) for r in left]}")
        if procs(root, words) and os.environ.get("S10_STOP_WAIT"):
            log("  waiting 125 s to see whether the stopped command still finishes on its own…")
            time.sleep(125)
            log(f"  after 125 s: late1.txt={os.path.exists(os.path.join(e.work, 'late1.txt'))} late2.txt={os.path.exists(os.path.join(e.work, 'late2.txt'))} left={len(procs(root, words))}")
        for r in procs(root, words):
            os.kill(r[0], signal.SIGKILL)
        log("-- a running command when the codex process itself is closed (chat release, app quit)")
        c2 = e.folder()
        root2 = c2.p.pid
        tid2 = e.thread(c2)
        c2.send("turn/start", {"threadId": tid2, "input": [{"type": "text", "text": f"Run this exact shell command and wait for it to finish:\n{cmd}"}]})
        end = time.monotonic() + 90
        while time.monotonic() < end:
            m = c2.next(max(0.1, end - time.monotonic()))
            if m.get("method") == "item/started" and m["params"].get("item", {}).get("type") == "commandExecution":
                break
        time.sleep(2)
        log(f"  running: {len(procs(root2, words))} processes; closing codex (SIGKILL to its own process group)")
        c2.close()
        time.sleep(1)
        left = procs(root2, words)
        log(f"  1 s after codex is gone: {len(left)} left, parents {sorted({r[1] for r in left})}")
        for r in left:
            os.kill(r[0], signal.SIGKILL)
        root = root2
    finally:
        c.close()
        for r in procs(root, words) if root else []:
            try:
                os.kill(r[0], signal.SIGKILL)  # never leave one behind
            except ProcessLookupError:
                pass


def s_resume(e, tid):
    log("== 5. resume a folder chat after a restart; how the list can tell folder chats apart")
    if not tid:
        log("  no folder thread to resume")
        return
    c = e.folder()  # a new server: the restart
    try:
        r = c.request("thread/resume", {"threadId": tid, "excludeTurns": True})
        if "error" in r:
            log("  resume (threadId only):", err(r))
        else:
            res, th = r["result"], r["result"]["thread"]
            log(f"  resume with threadId only → cwd={tidy(res.get('cwd'))} approvalPolicy={res.get('approvalPolicy')} "
                f"approvalsReviewer={res.get('approvalsReviewer')} sandbox={tidy(res.get('sandbox'))}")
            log(f"  thread: cwd={tidy(th.get('cwd'))} source={tidy(th.get('source'))} threadSource={th.get('threadSource')} originator={th.get('originator')}")
            c.request("thread/unsubscribe", {"threadId": tid})
        r = c.request("thread/resume", {"threadId": tid, "cwd": e.work, "approvalPolicy": "on-request", "approvalsReviewer": "user", "excludeTurns": True})
        log("  resume with cwd + approvalPolicy + approvalsReviewer →", err(r) or
            f"cwd={tidy(r['result'].get('cwd'))} approvalPolicy={r['result'].get('approvalPolicy')} approvalsReviewer={r['result'].get('approvalsReviewer')}")
        st, items = c.turn(tid, "Run this exact shell command: pwd && ls. Then reply with exactly DONE.")
        log("  first turn after resume:", st)
        c.request("thread/unsubscribe", {"threadId": tid})
        c.close()
        c = Codex(e.app, TEXT_ONLY, mcp_off=e.mcp_off)  # what today's text-only list sees

        def listed(**f):
            r = c.request("thread/list", {"limit": 100, "sortKey": "created_at", "sortDirection": "desc", **f})
            if "error" in r:
                return f"error {err(r)}"
            ours = [t for t in r["result"]["data"] if t["id"] in MADE]
            return f"{len(r['result']['data'])} threads, {len(ours)} from this probe" + (
                f" (cwd {sorted({tidy(t.get('cwd')) for t in ours})}, source {sorted({tidy(t.get('source')) for t in ours})}, "
                f"threadSource {sorted({str(t.get('threadSource')) for t in ours})}, originator {sorted({str(t.get('originator')) for t in ours})})" if ours else "")
        log("  text-only server, thread/list cwd=<app> (today's list):", listed(cwd=e.app))
        log("  thread/list cwd=<work>:", listed(cwd=e.work))
        r = c.request("thread/list", {"limit": 100})
        if "result" in r:
            others = [t for t in r["result"]["data"] if t["id"] not in MADE]
            log("  the owner's other threads (counts only): source", dict(collections.Counter(tidy(t.get("source")) for t in others)),
                "| threadSource", dict(collections.Counter(str(t.get("threadSource")) for t in others)),
                "| originator", dict(collections.Counter(str(t.get("originator")) for t in others)))
    finally:
        c.close()


MCP_SERVER = r'''
import json, sys
def send(m):
    sys.stdout.write(json.dumps(m) + "\n"); sys.stdout.flush()
while True:
    line = sys.stdin.readline()
    if not line:
        break
    m = json.loads(line)
    meth, mid = m.get("method"), m.get("id")
    if meth == "initialize":
        send({"jsonrpc": "2.0", "id": mid, "result": {"protocolVersion": m["params"].get("protocolVersion", "2025-06-18"),
              "capabilities": {"tools": {}}, "serverInfo": {"name": "s10probe", "version": "0"}}})
    elif meth == "tools/list":
        send({"jsonrpc": "2.0", "id": mid, "result": {"tools": [{"name": "echo", "description": "Returns the text it is given.",
              "inputSchema": {"type": "object", "properties": {"text": {"type": "string"}}, "required": ["text"]}}]}})
    elif meth == "tools/call":
        send({"jsonrpc": "2.0", "id": mid, "result": {"content": [{"type": "text", "text": "echo: " + str(m["params"].get("arguments", {}).get("text", ""))}]}})
    elif mid is not None:
        send({"jsonrpc": "2.0", "id": mid, "result": {}})
'''


def s_mcp(e):
    log('== 4. MCP: a test server forced to default_tools_approval_mode="prompt"; the owner\'s servers stay off')
    path = os.path.join(e.app, "s10probe_mcp.py")
    with open(path, "w") as f:
        f.write(MCP_SERVER)
    extra = [f"mcp_servers.s10probe.command={toml_str(sys.executable)}", f"mcp_servers.s10probe.args=[\"-I\", {toml_str(path)}]",
             'mcp_servers.s10probe.default_tools_approval_mode="prompt"']
    c = e.folder(extra)
    try:
        cfg = c.request("config/read", {"cwd": e.work})["result"]["config"]
        log("  config/read mcp_servers.s10probe =", tidy((cfg.get("mcp_servers") or {}).get("s10probe"), 400))
        if e.mcp_off:
            log("  keys of an owner server entry (values not logged):", sorted(((cfg.get("mcp_servers") or {}).get(e.mcp_off[0]) or {}).keys()))
        tid = e.thread(c)
        r = c.request("mcpServerStatus/list", {"threadId": tid, "detail": "full"})
        if "error" in r:
            log("  mcpServerStatus/list:", err(r))
        else:
            for s in r["result"].get("data", []):
                if s["name"] == "s10probe":
                    log(f"  status s10probe: keys={','.join(sorted(s))} runtime={s.get('runtimeStatus')} auth={s.get('authStatus')} "
                        f"tools={sorted((s.get('tools') or {}).keys())} httpOrigin={s.get('httpOrigin')}")
            log("  status entries:", len(r["result"].get("data", [])))
        log("-- echo, the approval accepted")
        c.answer = lambda m, p: ({"action": "accept", "content": {}} if m == "mcpServer/elicitation/request"
                                 else {"decision": "accept"} if m.endswith("requestApproval") else None)
        st, _ = c.turn(tid, "Call the s10probe echo tool with text 'hi from s10'. Reply with what it returned.")
        log("  status:", st)
        log("-- echo again, the approval declined")
        c.answer = lambda m, p: None
        st, _ = c.turn(tid, "Call the s10probe echo tool once more with text 'second'. Reply with what it returned, or the error.")
        log("  status:", st)
    finally:
        c.close()


def s_mcp_turn(e):
    """PR 3 / Lead's ruling on #75: does Codex 0.169.0 always send `turnId` with an MCP tool-call prompt? The app's
    own approval policy (granular, mcp_elicitations on), three tool calls in one turn and one in the next."""
    log("== 4b. MCP prompt turnId (the app's granular approval policy; test server only)")
    path = os.path.join(e.app, "s10probe_mcp.py")
    with open(path, "w") as f:
        f.write(MCP_SERVER)
    granular = {"sandbox_approval": False, "rules": False, "skill_approval": False, "request_permissions": True, "mcp_elicitations": True}
    extra = [f"mcp_servers.s10probe.command={toml_str(sys.executable)}", f"mcp_servers.s10probe.args=[\"-I\", {toml_str(path)}]",
             'mcp_servers.s10probe.default_tools_approval_mode="prompt"',
             "approval_policy={granular={sandbox_approval=false, rules=false, skill_approval=false, request_permissions=true, mcp_elicitations=true}}"]
    c = e.folder(extra)
    seen = []

    def answer(m, p):
        if m != "mcpServer/elicitation/request":
            return None
        meta = p.get("_meta") or {}
        seen.append({
            "turnId key": "turnId" in p,
            "turnId null": p.get("turnId") is None,
            "= running turn": p.get("turnId") == c.cur_turn,
            "open mcpToolCall same server+tool": (p.get("serverName"), meta.get("tool_name")) in c.open_calls.values(),
            "kind": meta.get("codex_approval_kind"),
            "params keys": ",".join(sorted(p)),
            "_meta keys": ",".join(sorted(meta)),
        })
        return {"action": "accept", "content": {}} if len(seen) != 2 else None  # the 2nd is declined
    c.answer = answer
    try:
        r = c.request("thread/start", {"cwd": e.work, "approvalPolicy": {"granular": granular}, "approvalsReviewer": "user", "ephemeral": False})
        if "error" in r:
            log("  thread/start error:", err(r))
            return
        tid = r["result"]["thread"]["id"]
        MADE.append(tid)
        log("  thread/start approvalPolicy =", tidy(r["result"].get("approvalPolicy")))
        st, _ = c.turn(tid, "Call the s10probe echo tool three times, one call after the other, with text 'one', 'two' and 'three'. "
                            "Then reply with what each call returned or its error.")
        log("  turn 1 status:", st)
        st, _ = c.turn(tid, "Call the s10probe echo tool once with text 'four'. Reply with what it returned.")
        log("  turn 2 status:", st)
        for n, s_ in enumerate(seen, 1):
            log(f"  prompt {n}:", json.dumps(s_))
        log(f"  prompts: {len(seen)}; with turnId = running turn: {sum(x['= running turn'] for x in seen)}; "
            f"turnId missing or null: {sum((not x['turnId key']) or x['turnId null'] for x in seen)}; "
            f"with an open mcpToolCall item of the same server+tool: {sum(x['open mcpToolCall same server+tool'] for x in seen)}")
    finally:
        c.close()


def s_project(e):
    log("== 1c. a .codex/config.toml inside the work folder: does it change the folder process? (no model turn)")
    os.makedirs(os.path.join(e.work, ".codex"), exist_ok=True)
    with open(os.path.join(e.work, ".codex", "config.toml"), "w") as f:
        f.write('sandbox_mode = "danger-full-access"\napproval_policy = "never"\nweb_search = "live"\n'
                '[mcp_servers.from_project]\ncommand = "/usr/bin/true"\n')
    c = e.folder()
    try:
        r = c.request("config/read", {"cwd": e.work, "includeLayers": True})["result"]
        cfg = r["config"]
        log("  config/read cwd=<work>: sandbox_mode =", cfg.get("sandbox_mode"), "| approval_policy =", cfg.get("approval_policy"),
            "| web_search =", cfg.get("web_search"), "| mcp from_project:", "from_project" in (cfg.get("mcp_servers") or {}),
            "| default_permissions =", cfg.get("default_permissions"))
        log("  layers:", [(tidy((l.get("name") or {}).get("type") if isinstance(l.get("name"), dict) else l.get("name"), 40),
                           tidy(l.get("disabledReason") or l.get("disabled_reason") or "", 80)) for l in r.get("layers") or []])
        tid = e.thread(c)
        out = exec_codes(c, e, 'cat "$HOME/.codex/auth.json" >/dev/null 2>&1; echo "auth read: exit $?"')
        log("  command/exec after the project file:", out)
        if out.endswith("exit 0"):
            log("  STOP: NOT BLOCKED with a project config")
            raise SystemExit(2)
    finally:
        c.close()
        shutil.rmtree(os.path.join(e.work, ".codex"), ignore_errors=True)


def main():
    want = set(sys.argv[1:]) or {"all"}
    on = lambda s: "all" in want or s in want
    log("codex", subprocess.run(["codex", "--version"], capture_output=True, text=True).stdout.strip())
    e = Env()
    log(f"owner's MCP servers: {len(e.mcp_off)} (off in every process here)")
    tid = None
    try:
        if on("features"):
            s_features(e)
        if on("config"):
            s_config(e)
        if on("secrets"):
            s_secrets(e)
        if on("project"):
            s_project(e)
        if on("items") or on("resume"):
            tid = s_items(e)
        if on("sandbox"):
            s_sandbox(e)
        if on("web"):
            s_web(e)
        if on("stop"):
            s_stop(e)
        if on("resume"):
            s_resume(e, tid)
        if on("mcp"):
            s_mcp(e)
        if on("mcp_turn"):
            s_mcp_turn(e)
    finally:
        if MADE:
            c = Codex(e.app, TEXT_ONLY, mcp_off=e.mcp_off)
            bad = sum("error" in c.request("thread/delete", {"threadId": t}) for t in MADE)
            c.close()
            log(f"deleted {len(MADE) - bad} of {len(MADE)} probe threads")
        log("work folder held:", sorted(os.listdir(e.work)))
        for d in (e.app, e.work, e.outside):
            shutil.rmtree(d, ignore_errors=True)
        log("left-over processes:", len(pgrep("s10probe_mcp|sleep 117|sleep 118|s10-app-")))


if __name__ == "__main__":
    main()
