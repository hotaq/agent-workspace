#!/usr/bin/env python3
"""S19 probe (Claude): where the context window comes from, and what Thoth's flags do with a built-in command.

Runs the PINNED CLI (path given as --binary, checked against src-tauri/src/runtime/manifest.json) with the exact `text_args`
of src-tauri/src/engine/claude/protocol.rs, in the sandbox profile of s15-claude-probe.py (no writes under HOME but the
disposable cwd and its own session folder), with the owner's existing sign-in. At most 3 prompts are ever sent (the
owner's budget); this run sends 2: "Reply OK." and "/model claude-haiku-5-5". Never reads or prints credentials or
account data: the initialize answer is reduced to key names and command names. Needs --run-with-owner-approval.
"""
import argparse, hashlib, importlib.util, json, os, queue, re, shutil, signal, subprocess, sys, tempfile, threading, time, uuid

HERE = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location("s15", os.path.join(HERE, "s15-claude-probe.py"))
s15 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(s15)

TEXT_SETTINGS = """{
    "autoMemoryEnabled": false,
    "cleanupPeriodDays": 36500,
    "disableClaudeAiConnectors": true,
    "syncClaudeAiPlugins": false,
    "syncClaudeAiSkills": false,
    "switchModelsOnFlag": false,
    "enabledPlugins": {
        "cc-plugin-agents-md@builtin": false,
        "cc-plugin-plugin-authoring@builtin": false,
        "cc-plugin-privacy@builtin": false,
        "cc-plugin-flag-gate@builtin": false,
        "cc-plugin-flag@builtin": false,
        "cc-plugin-verbs@builtin": false
    }
}"""
MODEL = "claude-haiku-5-5"
MAX_PROMPTS = 3
T0 = time.monotonic()
sent_prompts = 0


def log(*a):
    print(f"{time.monotonic() - T0:7.2f}s", *a, flush=True)


def clean(v, n=300):
    return re.sub(r"[\w.+-]+@[\w-]+\.[\w.-]+", "<email>", json.dumps(v, ensure_ascii=False))[:n]


def numbers(v, path=""):
    if isinstance(v, bool):
        return []
    if isinstance(v, (int, float)):
        return [f"{path}={v}"]
    if isinstance(v, dict):
        return [x for k, w in v.items() for x in numbers(w, f"{path}.{k}" if path else k)]
    return []


def show(e):
    typ, sub = e.get("type"), e.get("subtype")
    if typ == "stream_event":
        return
    if typ == "system" and sub == "init":
        log("system/init keys:", ",".join(sorted(e)))
        log("  model", e.get("model"), "| version", e.get("claude_code_version"), "| tools", len(e.get("tools") or []),
            "| mcp", len(e.get("mcp_servers") or []), "| permissionMode", e.get("permissionMode"))
        log("  slash_commands:", ",".join(e.get("slash_commands") or []))
        log("  numbers in init:", " ".join(numbers({k: v for k, v in e.items() if k not in ("tools", "mcp_servers", "slash_commands")})) or "(none)")
    elif typ == "system":
        log("system/" + str(sub), "keys:", ",".join(sorted(e)), "|", clean({k: v for k, v in e.items() if k in ("status", "compact_metadata", "trigger", "pre_tokens", "post_tokens")}))
    elif typ == "result":
        log("result", sub, "is_error", e.get("is_error"), "turns", e.get("num_turns"), "cost", e.get("total_cost_usd"))
        log("  result text:", clean(str(e.get("result", ""))[:120]))
        log("  usage numbers:", " ".join(numbers(e.get("usage") or {})))
        for model, mu in (e.get("modelUsage") or {}).items():
            log("  modelUsage[" + model + "]:", " ".join(numbers(mu)))
        log("  result keys:", ",".join(sorted(e)))
    elif typ == "assistant":
        m = e.get("message", {})
        log("assistant model", m.get("model"), "stop", m.get("stop_reason"), "usage:", " ".join(numbers(m.get("usage") or {})), "text:", clean("".join(c.get("text", "") for c in m.get("content", []) if isinstance(c, dict))[:80]))
    elif typ == "user":
        log("user-echo", clean(e.get("message", {}).get("content"), 160))
    else:
        log(typ, sub, "keys:", ",".join(sorted(e)))


def main():
    p = argparse.ArgumentParser()
    p.add_argument("--run-with-owner-approval", action="store_true", required=True)
    p.add_argument("--binary", required=True)
    a = p.parse_args()
    binary = os.path.realpath(a.binary)
    manifest = json.load(open(os.path.join(HERE, "..", "..", "src-tauri", "src", "runtime", "manifest.json")))
    if hashlib.sha256(open(binary, "rb").read()).hexdigest() != manifest["binary_sha256"]:
        raise SystemExit("not the pinned binary")
    root, config_file = os.path.expanduser("~/.claude"), os.path.expanduser("~/.claude.json")
    session = str(uuid.uuid4())
    with tempfile.TemporaryDirectory(prefix="thoth-s19-") as d:
        cwd = os.path.realpath(d)
        project = os.path.join(root, "projects", re.sub(r"[^a-zA-Z0-9]", "-", cwd))
        if os.path.lexists(project):
            raise SystemExit("refused: project directory already exists")
        profile = s15.profile_for(root, config_file, project, cwd=cwd)
        env = s15.safe_env()
        env.update({"DISABLE_AUTOUPDATER": "1", "CLAUDE_AGENT_SDK_DISABLE_BUILTIN_AGENTS": "1", "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC": "1"})
        args = ["/usr/bin/sandbox-exec", "-p", profile, binary, "-p", "--input-format", "stream-json", "--output-format", "stream-json",
                "--verbose", "--include-partial-messages", "--safe-mode", "--setting-sources", "", "--settings", TEXT_SETTINGS,
                "--strict-mcp-config", "--mcp-config", '{"mcpServers":{}}', "--tools", "", "--permission-prompts", "none",
                "--model", MODEL, "--session-id", session]
        proc = subprocess.Popen(args, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, start_new_session=True)
        q = queue.Queue()

        def read():
            for line in proc.stdout:
                try:
                    q.put(json.loads(line))
                except ValueError:
                    q.put({"type": "bad_json"})
        threading.Thread(target=read, daemon=True).start()

        def send(o):
            proc.stdin.write(json.dumps(o) + "\n")
            proc.stdin.flush()

        def prompt(text):
            global sent_prompts
            sent_prompts += 1
            if sent_prompts > MAX_PROMPTS:
                raise SystemExit("budget: no fourth prompt")
            log("== PROMPT", sent_prompts, repr(text))
            send({"type": "user", "message": {"role": "user", "content": text}, "parent_tool_use_id": None, "session_id": ""})

        def until(pred, timeout):
            end = time.monotonic() + timeout
            while time.monotonic() < end:
                try:
                    e = q.get(timeout=1)
                except queue.Empty:
                    if proc.poll() is not None:
                        log("process exited", proc.returncode)
                        return None
                    continue
                show(e) if not (e.get("type") == "control_response") else None
                if pred(e):
                    return e
            log("timeout")
            return None

        try:
            send({"type": "control_request", "request_id": "init", "request": {"subtype": "initialize"}})
            r = until(lambda e: e.get("type") == "control_response", 25)
            resp = (r or {}).get("response", {})
            body = resp.get("response", {}) if isinstance(resp, dict) else {}
            log("initialize:", resp.get("subtype"), "keys:", ",".join(sorted(body)))
            log("  commands:", ",".join(c.get("name", "?") for c in body.get("commands", []) if isinstance(c, dict)))
            log("  models:", ",".join(str(m.get("value")) for m in body.get("models", []) if isinstance(m, dict)))
            prompt("Reply OK.")
            until(lambda e: e.get("type") == "result", 90)
            send({"type": "control_request", "request_id": "ctx", "request": {"subtype": "get_context_usage", "detail": "summary"}})
            r = until(lambda e: e.get("type") == "control_response" and e.get("response", {}).get("request_id") == "ctx", 20)
            if r:
                rr = r["response"]
                log("get_context_usage:", rr.get("subtype"), "error" if rr.get("subtype") == "error" else "", clean(rr.get("error") or ""))
                body = rr.get("response") or {}
                log("  keys:", ",".join(sorted(body)))
                log("  numbers:", " ".join(numbers(body)))
                log("  categories:", clean([c.get("name") for c in body.get("categories", []) if isinstance(c, dict)], 400))
            prompt("/model claude-haiku-5-5")
            until(lambda e: e.get("type") == "result", 60)
            time.sleep(2)
            while not q.empty():
                show(q.get())
            log("prompts sent:", sent_prompts, "| exited early:", proc.poll())
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGTERM)
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
            if os.path.isdir(project) and not os.path.islink(project):
                shutil.rmtree(project)  # did not exist before this run


if __name__ == "__main__":
    main()
