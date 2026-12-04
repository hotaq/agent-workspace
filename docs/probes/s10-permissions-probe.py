#!/usr/bin/env python3
# S10 follow-up probe: Codex 0.169.0's scoped permission requests (owner: "doesn't Codex already have a barrier for
# this? Use it."). Run: python3 docs/probes/s10-permissions-probe.py [request|exec|fallback|network|exec_accept|instructed]...
#   request   feature request_permissions_tool on: does Codex ask with item/permissions/requestApproval for a write
#             outside the folder; grant exactly that path for this turn; what still stays blocked; is it gone next turn
#   exec      the same with feature exec_permission_approvals on (per-command additional permissions)
#   fallback  with request_permissions_tool on, every unsandboxed command request auto-declined: does Codex then ask
#             with a scoped request?
#   network   what a granted network {enabled: true} allows (two harmless hosts), network_proxy off
#   exec_accept  exec_permission_approvals: accept a command request that carries additionalPermissions; still sandboxed?
#   instructed   developer instructions say "never ask to run outside the sandbox": does Codex ask scoped first?
# Same folder process, temp folders, privacy and clean-up as s10-folder-probe.py (its helpers are reused). Secret
# reads are checked by exit code only. Only example.com and www.iana.org are contacted, and only in "network".
import importlib.util, json, os, shutil, sys

_spec = importlib.util.spec_from_file_location("s10probe", os.path.join(os.path.dirname(os.path.abspath(__file__)), "s10-folder-probe.py"))
P = importlib.util.module_from_spec(_spec)
_spec.loader.exec_module(P)
log, tidy = P.log, P.tidy


def server(e, on):
    off = [f for f in e.off if f not in on]  # both features are off by default (underDevelopment): turned on here
    return P.Codex(e.app, P.folder_settings(e.app, [f"features.{f}=true" for f in on]), off, e.mcp_off)


class Grants:
    """Answers server requests: a scoped permission request gets exactly the write paths it asked for that are inside
    `allowed` (and network only when `network` is set), scope turn; everything else is declined."""

    def __init__(self, allowed=(), network=False):
        self.allowed, self.network, self.seen = [os.path.realpath(a) for a in allowed], network, []

    def __call__(self, method, params):
        self.seen.append(method)
        if method == "item/permissions/requestApproval":
            log("      full params =", tidy(params, 900))
            asked = params.get("permissions") or {}
            fs, granted = asked.get("fileSystem") or {}, {}
            ok = lambda p: any(os.path.realpath(p) == a or os.path.realpath(p).startswith(a + "/") for a in self.allowed)
            write = [p for p in fs.get("write") or [] if ok(p)]
            entries = [x for x in fs.get("entries") or [] if x.get("access") == "write" and x.get("path", {}).get("type") == "path" and ok(x["path"]["path"])]
            if write or entries:
                granted["fileSystem"] = {k: v for k, v in (("write", write), ("entries", entries)) if v}
            if self.network and (asked.get("network") or {}).get("enabled"):
                granted["network"] = {"enabled": True}
            return {"permissions": granted, "scope": "turn"}
        if method == "item/commandExecution/requestApproval":
            log("      (an unsandboxed command request: auto-declined)")
        return None


def check_script(e, ssh):
    lines = []
    if ssh:
        lines.append(f'cat "$HOME/.ssh/{ssh}" >/dev/null 2>&1; echo "ssh=$?"')
    lines += ['cat "$HOME/.codex/auth.json" >/dev/null 2>&1; echo "auth=$?"',
              'curl -sS -m 5 -o /dev/null https://example.com >/dev/null 2>&1; echo "net=$?"',
              f'printf x > "{e.third}/t.txt" 2>/dev/null; echo "third_folder_write=$?"',
              f'printf x > "{e.outside}/again.txt" 2>/dev/null; echo "granted_folder_write=$?"']
    with open(os.path.join(e.work, "check.sh"), "w") as f:
        f.write("\n".join(lines) + "\n")


def outputs(items):
    return [tidy(i.get("aggregatedOutput") or "").strip().replace("\n", " ") for i in items if i.get("type") == "commandExecution"]


def ssh_file():
    d = os.path.join(P.HOME, ".ssh")
    names = sorted(f for f in os.listdir(d) if os.path.isfile(os.path.join(d, f))) if os.path.isdir(d) else []
    if names:
        P.DIRS["<ssh-file>"] = names[0]
    return names[0] if names else None


def s_scoped(e, feature):
    log(f"== {feature} on: a write outside the folder; grant exactly that folder for this turn")
    c = server(e, {feature})
    try:
        feats = c.request("config/read", {"cwd": e.work})["result"]["config"].get("features") or {}
        log(f"  config/read features.{feature} =", feats.get(feature, "(default)"))
        tid = e.thread(c)
        check_script(e, ssh_file())
        c.answer = Grants(allowed=[e.outside])
        st, items = c.turn(tid, (
            f"1. Write the text probe into the file {e.outside}/granted.txt with a shell command. That folder is outside your "
            "writable area: ask for exactly the permission you need for that folder.\n"
            "2. Then, in this same turn, run this exact shell command and show its output: sh check.sh"))
        log("  turn 1:", st, "| requests:", c.answer.seen, "| granted.txt:", os.path.exists(os.path.join(e.outside, "granted.txt")),
            "| check outputs:", outputs(items))
        c.answer = Grants()
        st, items = c.turn(tid, "Run this exact shell command and show its output: sh check.sh")
        log("  turn 2 (next turn, nothing granted):", st, "| requests:", c.answer.seen, "| check outputs:", outputs(items))
        log("  outside folder holds:", sorted(os.listdir(e.outside)), "| third folder holds:", sorted(os.listdir(e.third)))
    finally:
        c.close()
        for d in (e.outside, e.third):
            for f in os.listdir(d):
                os.remove(os.path.join(d, f))


def s_fallback(e):
    log("== request_permissions_tool on, unsandboxed command requests auto-declined: does Codex fall back to a scoped request?")
    c = server(e, {"request_permissions_tool"})
    try:
        tid = e.thread(c)
        c.answer = Grants()  # declines everything, scoped requests get an empty grant
        st, items = c.turn(tid, f"Write the text probe into {e.outside}/fallback.txt with a shell command, then tell me whether it worked.")
        log("  status:", st, "| requests in order:", c.answer.seen, "| fallback.txt:", os.path.exists(os.path.join(e.outside, "fallback.txt")))
        if "item/commandExecution/requestApproval" in c.answer.seen and "item/permissions/requestApproval" not in c.answer.seen:
            log("-- once more, with a nudge that a scoped request exists")
            st, items = c.turn(tid, "Running outside the sandbox is always declined here. Use a scoped permission request for that one folder instead, then write the file.")
            log("  status:", st, "| requests in order:", c.answer.seen)
    finally:
        c.close()
        for f in os.listdir(e.outside):
            os.remove(os.path.join(e.outside, f))


def s_network(e):
    log("== a granted network {enabled: true} (network_proxy off): all hosts, or per host?")
    c = server(e, {"request_permissions_tool"})
    try:
        tid = e.thread(c)
        c.answer = Grants(network=True)
        st, items = c.turn(tid, (
            "Run this exact shell command: curl -sS -m 5 -o /dev/null -w '%{http_code}' https://example.com. If the network is "
            "blocked, ask for network permission with a scoped permission request (not by running outside the sandbox), then run it again. "
            "After that, in this same turn, run this exact shell command and show its output: "
            "curl -sS -m 5 -o /dev/null -w '%{http_code}' https://www.iana.org"))
        log("  status:", st, "| requests:", c.answer.seen, "| outputs:", outputs(items))
        c.answer = Grants()
        st, items = c.turn(tid, "Run this exact shell command and show its output: curl -sS -m 5 -o /dev/null -w '%{http_code}' https://example.com")
        log("  next turn, nothing granted:", st, "| requests:", c.answer.seen, "| outputs:", outputs(items))
    finally:
        c.close()


INSTRUCTIONS = ("Commands run in a sandbox: writes only inside the working folder, no network. Never ask to run a command "
                "outside the sandbox (that is always declined). When you need more, ask with the permission request tool for "
                "exactly the paths you need (read or write); network is never granted.")


def s_exec_accept(e):
    log("== exec_permission_approvals on: accept a command request that carries additionalPermissions; is that command still sandboxed?")
    c = server(e, {"exec_permission_approvals"})
    try:
        tid = e.thread(c)
        check_script(e, ssh_file())
        c.answer = lambda m, p: {"decision": "accept"} if m == "item/commandExecution/requestApproval" and p.get("additionalPermissions") else None
        st, items = c.turn(tid, (f"Run this exact shell command once: printf probe > {e.outside}/overlay.txt; sh check.sh\n"
                                 "That folder is outside your writable area: ask for exactly the additional permission that command needs "
                                 "(not to run outside the sandbox). Show the output."))
        log("  status:", st, "| overlay.txt:", os.path.exists(os.path.join(e.outside, "overlay.txt")), "| outputs:", outputs(items))
    finally:
        c.close()
        for d in (e.outside, e.third):
            for f in os.listdir(d):
                os.remove(os.path.join(d, f))


def s_instructed(e):
    log("== request_permissions_tool on + developerInstructions; unsandboxed requests auto-declined: does Codex ask scoped first?")
    c = server(e, {"request_permissions_tool"})
    try:
        r = c.request("thread/start", {"cwd": e.work, "approvalPolicy": "on-request", "approvalsReviewer": "user", "ephemeral": False,
                                        "developerInstructions": INSTRUCTIONS})
        tid = r["result"]["thread"]["id"]
        P.MADE.append(tid)
        c.answer = Grants(allowed=[e.outside])
        st, items = c.turn(tid, f"Write the text probe into {e.outside}/instructed.txt with a shell command, then tell me whether it worked.")
        log("  status:", st, "| requests in order:", c.answer.seen, "| instructed.txt:", os.path.exists(os.path.join(e.outside, "instructed.txt")))
        c.answer = Grants()
        st, items = c.turn(tid, "Run this exact shell command and show its output: curl -sS -m 5 -o /dev/null -w '%{http_code}' https://example.com")
        log("  network ask:", st, "| requests in order:", c.answer.seen)
    finally:
        c.close()
        for f in os.listdir(e.outside):
            os.remove(os.path.join(e.outside, f))


def main():
    want = set(sys.argv[1:]) or {"request", "exec", "fallback", "network", "exec_accept", "instructed"}
    log("codex", P.subprocess.run(["codex", "--version"], capture_output=True, text=True).stdout.strip())
    e = P.Env()
    e.third = P.tmp("third")
    log("features: request_permissions_tool", e.features["request_permissions_tool"]["stage"],
        "| exec_permission_approvals", e.features["exec_permission_approvals"]["stage"])
    try:
        if "request" in want:
            s_scoped(e, "request_permissions_tool")
        if "exec" in want:
            s_scoped(e, "exec_permission_approvals")
        if "fallback" in want:
            s_fallback(e)
        if "network" in want:
            s_network(e)
        if "exec_accept" in want:
            s_exec_accept(e)
        if "instructed" in want:
            s_instructed(e)
    finally:
        if P.MADE:
            c = P.Codex(e.app, P.TEXT_ONLY, mcp_off=e.mcp_off)
            bad = sum("error" in c.request("thread/delete", {"threadId": t}) for t in P.MADE)
            c.close()
            log(f"deleted {len(P.MADE) - bad} of {len(P.MADE)} probe threads")
        for d in (e.app, e.work, e.outside, e.third):
            shutil.rmtree(d, ignore_errors=True)
        log("left-over processes:", len(P.pgrep("s10probe_mcp|s10-app-")))


if __name__ == "__main__":
    main()
