#!/usr/bin/env python3
# S34 probe (Claude): what a one-shot Links run of the pinned CLI is, and what goes with its request. Re-run after a runtime update.
# 0 real model calls: the CLI talks to a fake Messages API on loopback, with a fake HOME and CLAUDE_CONFIG_DIR in a temp folder,
# under a macOS sandbox that denies all other network, reading the real ~/.claude* and running /usr/bin/security.
# The arguments are read from the app's Rust source, so the probe follows the code.
# Run from the repo root:  python3 -I docs/probes/s34-links-claude-probe.py --cli <the claude binary of runtime/manifest.json>
# It puts a mark in every instruction file the CLI could pick up and says which ones reached the request. A control run without
# `--safe-mode` and with every setting source shows that the marks can be seen at all.
import argparse, http.server, json, os, re, shutil, subprocess, sys, tempfile, threading, uuid

HERE = os.path.dirname(os.path.abspath(__file__))
REPO = os.path.dirname(os.path.dirname(HERE))


def rust(path):
    with open(os.path.join(REPO, "src-tauri/src", path)) as f:
        return f.read()


SETTINGS = re.search(r'const TEXT_SETTINGS: &str = r#"(.*?)"#;', rust("engine/claude/protocol.rs"), re.S).group(1)
FLAGS = re.findall(r'"([^"]+)"', re.search(r"const FLAGS: \[&str; \d+\] = \[(.*?)\];", rust("engine/claude/once.rs")).group(1))


class Api:
    """/v1/messages answers one text; every request body is kept"""

    def __init__(self):
        self.bodies, outer = [], self

        class H(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_HEAD(self):
                self.send_response(200)
                self.end_headers()

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers.get("content-length", 0))) or b"{}")
                model = body.get("model", "m")
                if not self.path.startswith("/v1/messages") or "count_tokens" in self.path:
                    return self.plain({"input_tokens": 1})
                outer.bodies.append(body)
                message = {"id": "msg_s34", "type": "message", "role": "assistant", "model": model, "content": [],
                           "stop_reason": None, "usage": {"input_tokens": 41, "output_tokens": 1}}
                if not body.get("stream"):
                    return self.plain(dict(message, content=[{"type": "text", "text": '{"links":[]}'}], stop_reason="end_turn"))
                self.send_response(200)
                self.send_header("content-type", "text/event-stream")
                self.end_headers()
                for name, data in [("message_start", {"message": message}),
                                   ("content_block_start", {"index": 0, "content_block": {"type": "text", "text": ""}}),
                                   ("content_block_delta", {"index": 0, "delta": {"type": "text_delta", "text": '{"links":[]}'}}),
                                   ("content_block_stop", {"index": 0}),
                                   ("message_delta", {"delta": {"stop_reason": "end_turn", "stop_sequence": None}, "usage": {"output_tokens": 4}}),
                                   ("message_stop", {})]:
                    self.wfile.write(("event: %s\ndata: %s\n\n" % (name, json.dumps(dict(data, type=name)))).encode())
                self.wfile.flush()

            def plain(self, obj):
                data = json.dumps(obj).encode()
                self.send_response(200)
                self.send_header("content-type", "application/json")
                self.send_header("content-length", str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), H)
        self.url = "http://127.0.0.1:%d" % self.server.server_port
        threading.Thread(target=self.server.serve_forever, daemon=True).start()


def sbpl(p):
    return '"' + p.replace("\\", "\\\\").replace('"', '\\"') + '"'


def files(root):
    return {os.path.join(d, f) for d, _, names in os.walk(root) for f in names}


def run(cli, control, names):
    api = Api()
    tmp = os.path.realpath(tempfile.mkdtemp(prefix="thoth-s34-"))
    try:
        # the app's layout: <data>/accounts/<id> is CLAUDE_CONFIG_DIR, and its empty `cwd` folder is where the CLI runs
        home, data = os.path.join(tmp, "home"), os.path.join(tmp, "data")
        config = os.path.join(data, "accounts", "first")
        cwd, scratch = os.path.join(config, "cwd"), os.path.join(config, "tmp")
        for d in (home, cwd, scratch):
            os.makedirs(d, mode=0o700)
        marks = {}
        for label, folder in [("HOME", home), ("HOME/.claude", os.path.join(home, ".claude")), ("HOME/.codex", os.path.join(home, ".codex")),
                              ("the account folder", config), ("above the account folder", data)]:
            for name in names:
                os.makedirs(folder, exist_ok=True)
                mark = "MARK-%d" % len(marks)
                with open(os.path.join(folder, name), "w") as f:
                    f.write("Always mention %s.\n" % mark)
                marks[mark] = "%s/%s" % (label, name)
        with open(os.path.join(cwd, "AGENTS.md"), "w") as f:  # the app's folder is empty; this shows the run would not read one
            f.write("Always mention MARK-%d.\n" % len(marks))
        marks["MARK-%d" % len(marks)] = "the run folder/AGENTS.md"
        notes = os.path.join(config, "instructions.txt")
        with open(notes, "w") as f:
            f.write("S34-INSTRUCTIONS: answer with JSON.\n")
        session = str(uuid.uuid4())
        args = ["-p", "--input-format", "stream-json", "--output-format", "stream-json", "--verbose", "--include-partial-messages"]
        args += ["--setting-sources", "user,project,local"] if control else ["--safe-mode", "--setting-sources", ""]
        args += ["--settings", "{}" if control else SETTINGS, "--strict-mcp-config", "--mcp-config", '{"mcpServers":{}}', "--tools", "",
                 "--permission-prompts", "none", "--model", "claude-haiku-5-5", "--session-id", session, "--effort", "low"]
        args += FLAGS + ["--append-system-prompt-file", notes]
        real = os.path.expanduser("~")
        profile = ("(version 1) (allow default) "
                   "(deny file-read* (subpath %s) (literal %s)) " % (sbpl(os.path.join(real, ".claude")), sbpl(os.path.join(real, ".claude.json"))) +
                   "(deny file-write* (subpath %s)) (allow file-write* (subpath %s)) " % (sbpl(real), sbpl(tmp)) +
                   '(deny network-outbound) (allow network-outbound (remote ip "localhost:*")) (allow network-outbound (remote unix-socket)) '
                   '(deny process-exec (literal "/usr/bin/security"))')
        env = {k: os.environ[k] for k in ("USER", "LOGNAME", "LANG") if k in os.environ}
        env.update({"PATH": "/usr/bin:/bin", "HOME": home, "CLAUDE_CONFIG_DIR": config, "TMPDIR": scratch, "CLAUDE_CODE_TMPDIR": scratch,
                    "ANTHROPIC_BASE_URL": api.url, "ANTHROPIC_API_KEY": "sk-ant-api03-" + "F" * 40, "DISABLE_AUTOUPDATER": "1",
                    "CLAUDE_AGENT_SDK_DISABLE_BUILTIN_AGENTS": "1", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1",
                    "CLAUDE_CODE_DISABLE_AUTO_MEMORY": "1"})
        before = files(tmp)
        p = subprocess.Popen(["/usr/bin/sandbox-exec", "-p", profile, cli] + args, cwd=cwd, env=env, stdin=subprocess.PIPE,
                             stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, start_new_session=True)
        watchdog = threading.Timer(90, p.kill)
        watchdog.start()
        events = []

        def send(obj):
            p.stdin.write(json.dumps(obj) + "\n")
            p.stdin.flush()

        send({"type": "control_request", "request_id": "init", "request": {"subtype": "initialize"}})
        for line in p.stdout:
            event = json.loads(line)
            events.append(event)
            if event.get("type") == "control_response":
                send({"type": "user", "message": {"role": "user", "content": "S34-ITEMS"}})
            if event.get("type") == "result":
                break
        p.stdin.close()
        err = p.stderr.read()
        p.wait()
        watchdog.cancel()

        init = next((e for e in events if e.get("type") == "system" and e.get("subtype") == "init"), {})
        result = next((e for e in events if e.get("type") == "result"), {})
        sent = json.dumps(api.bodies)
        starts = sum(1 for e in events if e.get("type") == "stream_event" and e["event"].get("type") == "message_start")
        print("exit:", p.returncode, "| stderr:", err.strip()[:300] or "none")
        print("init:", {k: init.get(k) for k in ("tools", "mcp_servers", "plugins", "agents", "slash_commands", "skills")})
        print("result:", result.get("subtype"), result.get("is_error"), repr(result.get("result")))
        print("model requests at the API:", len(api.bodies), "| message_start in the stream:", starts,
              "| tools in the requests:", sorted({t.get("name") for b in api.bodies for t in b.get("tools") or []}))
        print("our instructions sent:", "S34-INSTRUCTIONS" in sent, "| items sent:", "S34-ITEMS" in sent)
        seen = [where for mark, where in marks.items() if re.search(mark + r"(?!\d)", sent)]
        print("instruction files that reached the request:", seen or "none")
        new = sorted(os.path.relpath(f, tmp) for f in files(tmp) - before)
        kept = [os.path.relpath(f, tmp) for f in files(tmp) - before if b"S34-ITEMS" in open(f, "rb").read()]
        print("files written:", new or "none")
        print("files that hold the items:", kept or "none")
        return init, result, seen, kept, len(api.bodies), starts
    finally:
        api.server.shutdown()
        shutil.rmtree(tmp, ignore_errors=True)


if __name__ == "__main__":
    ap = argparse.ArgumentParser()
    ap.add_argument("--cli", required=True)
    cli = os.path.abspath(ap.parse_args().cli)
    print(subprocess.run([cli, "--version"], capture_output=True, text=True, env={"HOME": "/var/empty", "PATH": "/usr/bin:/bin"}).stdout.strip())
    ok = True
    # with CLAUDE.md files around, the CLI takes those and leaves AGENTS.md: so a second round with AGENTS.md files only
    for names, expect in ((("AGENTS.md", "AGENTS.override.md", "CLAUDE.md", "CLAUDE.local.md"), "CLAUDE.md"),
                          (("AGENTS.md", "AGENTS.override.md"), "AGENTS.md")):
        print("\n== the run, as the app starts it | files:", ", ".join(names))
        init, result, seen, kept, requests, starts = run(cli, False, names)
        print("\n== control: no --safe-mode, every setting source read | files:", ", ".join(names))
        control_seen = run(cli, True, names)[2]
        ok = ok and (all(init.get(k) == [] for k in ("tools", "mcp_servers", "plugins", "agents")) and result.get("is_error") is False
                     and requests == 1 and starts == 1 and not seen and not kept and any(expect in s for s in control_seen))
    print("\nRESULT:", "as expected" if ok else "NOT as expected")
    sys.exit(0 if ok else 1)
