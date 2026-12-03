#!/usr/bin/env python3
# S8 probe: what Codex 0.169.0 offers for saving chats and opening them again (thread/list, read, resume,
# turns/list, items/list, name/set, archive, delete). Same safe settings as src-tauri/src/codex.rs, except that the
# probe threads are saved (ephemeral false), which is what S8 would need.
# Privacy: it runs against the owner's real ~/.codex, like the app. For threads it did not create it logs counts only
# (never titles, previews, paths or text). Every thread it creates is deleted at the end.
import collections, json, os, queue, shutil, subprocess, tempfile, threading, time

FEATURES_OFF = ["hooks", "shell_tool", "unified_exec", "code_mode_host", "shell_snapshot", "browser_use",
                "browser_use_external", "computer_use", "in_app_browser", "image_generation", "plugins",
                "remote_plugin", "apps", "tool_suggest", "memories"]
SETTINGS = ['sandbox_mode="read-only"', 'approval_policy="never"', 'web_search="disabled"', "notify=[]", "hooks={}",
            "allow_login_shell=false", 'history.persistence="none"', "check_for_update_on_startup=false"]
HOME = os.path.expanduser("~")
T0 = time.monotonic()


def log(*a):
    print(f"{time.monotonic() - T0:7.2f}s", *a, flush=True)


def tidy(s):
    """Our own temp folders and home shown as placeholders, so the log holds no user paths."""
    s = str(s)
    for k, v in DIRS.items():
        s = s.replace(v, k)
    return s.replace(HOME, "~")


DIRS = {}


class Codex:
    def __init__(self, cwd):
        args = ["codex", "app-server", "--listen", "stdio://"]
        for f in FEATURES_OFF:
            args += ["--disable", f]
        for s in SETTINGS:
            args += ["-c", s]
        self.p = subprocess.Popen(args, cwd=cwd, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                  stderr=subprocess.DEVNULL, text=True, bufsize=1)
        self.q, self.id, self.seen = queue.Queue(), 0, collections.Counter()
        threading.Thread(target=self._read, daemon=True).start()
        r = self.request("initialize", {"clientInfo": {"name": "s8-probe", "version": "0"}})
        assert "result" in r, r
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

    def next(self, timeout=90):
        m = self.q.get(timeout=timeout)
        if "method" in m and "id" in m:  # a server request (approval): always decline, as the app does
            self.p.stdin.write(json.dumps({"id": m["id"], "result": {"decision": "decline"}}) + "\n")
            self.p.stdin.flush()
        if "method" in m:
            self.seen[m["method"]] += 1
        return m

    def request(self, method, params=None, timeout=60):
        rid = self.send(method, params or {})
        end = time.monotonic() + timeout
        while True:
            m = self.next(max(0.1, end - time.monotonic()))
            if m.get("id") == rid and "method" not in m:
                return m

    def turn(self, thread_id, text, wait=True):
        r = self.request("turn/start", {"threadId": thread_id, "input": [{"type": "text", "text": text}]})
        if "error" in r:
            return r, None
        tid = r["result"]["turn"]["id"]
        if not wait:
            return r, tid
        answer = ""
        while True:
            m = self.next()
            p = m.get("params", {})
            if m.get("method") == "item/completed" and p.get("item", {}).get("type") == "agentMessage":
                answer = p["item"].get("text", "")
            if m.get("method") == "turn/completed" and p.get("turn", {}).get("id") == tid:
                return p["turn"]["status"], answer

    def close(self):
        self.p.kill()
        self.p.wait()


def err(r):
    e = r.get("error")
    return None if e is None else f"code {e.get('code')}: {tidy(e.get('message', ''))[:160]}"


def thread_summary(t):
    turns = t.get("turns") or []
    items = collections.Counter(i.get("type") for tr in turns for i in tr.get("items", []))
    return (f"name={t.get('name')!r} preview={t.get('preview')!r} source={t.get('source')} ephemeral={t.get('ephemeral')} "
            f"status={t.get('status', {}).get('type')} cwd={tidy(t.get('cwd'))} path={tidy(t.get('path'))} "
            f"turns={len(turns)} items={dict(items)}")


def user_texts(t):
    out = []
    for tr in t.get("turns") or []:
        for i in tr.get("items", []):
            if i.get("type") == "userMessage":
                out += [c.get("text") for c in i.get("content", []) if c.get("type") == "text"]
            if i.get("type") == "agentMessage":
                out.append("→ " + (i.get("text") or "")[:40])
    return out


def list_ids(c, **params):
    ids, cursor, pages = [], None, 0
    while True:
        r = c.request("thread/list", {**params, "limit": 100, **({"cursor": cursor} if cursor else {})})
        if "error" in r:
            return None, err(r)
        res = r["result"]
        ids += res["data"]
        pages += 1
        cursor = res.get("nextCursor")
        if not cursor or pages >= 50:
            return ids, None


def main():
    d1 = tempfile.mkdtemp(prefix="s8-probe-a-")
    d2 = tempfile.mkdtemp(prefix="s8-probe-b-")
    DIRS.update({"<empty-A>": os.path.realpath(d1), "<empty-A0>": d1, "<empty-B>": os.path.realpath(d2), "<empty-B0>": d2})
    made = []
    safe = {"approvalPolicy": "never", "sandbox": "read-only"}
    log("codex", subprocess.run(["codex", "--version"], capture_output=True, text=True).stdout.strip())

    # 1. a saved thread in empty folder A, two turns
    a = Codex(d1)
    r = a.request("thread/start", {**safe, "cwd": d1, "ephemeral": False})
    t1 = r["result"]["thread"]
    made.append(t1["id"])
    log("1 thread/start ephemeral=false:", thread_summary(t1))
    st, ans = a.turn(t1["id"], "Remember the word MANGO. Reply with exactly: PONG-1")
    log("1 turn 1:", st, repr(ans[:40]))
    st, ans = a.turn(t1["id"], "Reply with exactly: PONG-2")
    log("1 turn 2:", st, repr(ans[:40]))
    names = [m for m in a.seen if "name" in m.lower() or m.startswith("thread/")]
    log("1 thread notifications seen:", {m: a.seen[m] for m in names})
    r = a.request("thread/read", {"threadId": t1["id"], "includeTurns": False})
    t = r["result"]["thread"]
    log("1 after 2 turns (no auto title?):", thread_summary(t))
    path = t.get("path")
    if path and os.path.exists(path):
        log("1 rollout file: under", tidy(os.path.dirname(path)), "size", os.path.getsize(path), "bytes")
    # an ephemeral thread (what the app does today): is it listed?
    r = a.request("thread/start", {**safe, "cwd": d1, "ephemeral": True})
    te = r["result"]["thread"]
    st, _ = a.turn(te["id"], "Reply with exactly: EPH")
    a.close()
    log("1 server A closed")

    # 2. a new server in a different empty folder B (as after an app restart: the app makes a new folder per call)
    b = Codex(d2)
    r = b.request("thread/loaded/list", {})
    log("2 thread/loaded/list on new server:", len(r["result"]["data"]), "loaded")
    ids, e = list_ids(b)
    srcs = collections.Counter(str(x.get("source")) for x in ids or [])
    log("2 thread/list (no filter): total", len(ids or []), "by source", dict(srcs), "| ours in it:",
        t1["id"] in [x["id"] for x in ids or []], "| ephemeral in it:", te["id"] in [x["id"] for x in ids or []], e or "")
    ids, e = list_ids(b, sourceKinds=["appServer"])
    log("2 thread/list sourceKinds=[appServer]: total", len(ids or []), e or "")
    ids, e = list_ids(b, cwd=os.path.realpath(d1))
    log("2 thread/list cwd=<empty-A>: ", [x["id"] == t1["id"] for x in ids or []], e or "")
    ids, e = list_ids(b, cwd=os.path.realpath(d2))
    log("2 thread/list cwd=<empty-B>: total", len(ids or []), e or "")
    ids, e = list_ids(b, searchTerm="MANGO")
    log("2 thread/list searchTerm=MANGO: ours", [x["id"] == t1["id"] for x in ids or []], "others", sum(x["id"] != t1["id"] for x in ids or []))

    r = b.request("thread/read", {"threadId": t1["id"], "includeTurns": True})
    log("2 thread/read includeTurns:", err(r) or thread_summary(r["result"]["thread"]))
    if "result" in r:
        log("2   texts:", user_texts(r["result"]["thread"]))
    r = b.request("thread/turns/list", {"threadId": t1["id"], "limit": 10})
    log("2 thread/turns/list:", err(r) or f"{len(r['result']['data'])} turns, statuses {[x.get('status') for x in r['result']['data']]}, item counts {[len(x.get('items', [])) for x in r['result']['data']]}")
    r = b.request("thread/items/list", {"threadId": t1["id"], "limit": 50})
    log("2 thread/items/list:", err(r) or f"{len(r['result']['data'])} items {dict(collections.Counter(i.get('type') for i in r['result']['data']))}")

    # 3. resume in folder B with the safe settings, then ask about turn 1
    r = b.request("thread/resume", {**safe, "threadId": t1["id"], "cwd": d2})
    if "error" in r:
        log("3 thread/resume:", err(r))
    else:
        res = r["result"]
        log("3 thread/resume:", thread_summary(res["thread"]), "| effective:", res["approvalPolicy"], json.dumps(res["sandbox"])[:80], "cwd", tidy(res["cwd"]))
        st, ans = b.turn(t1["id"], "Which word did I ask you to remember? Reply with that word only.")
        log("3 turn after resume:", st, repr(ans[:40]))
    r = b.request("thread/read", {"threadId": t1["id"], "includeTurns": False})
    log("3 cwd recorded after resume in B:", tidy(r["result"]["thread"]["cwd"]))
    r = b.request("thread/resume", {**safe, "threadId": te["id"], "cwd": d2})
    log("3 thread/resume of the ephemeral thread:", err(r) or "ok")

    # 4. name/set
    r = b.request("thread/name/set", {"threadId": t1["id"], "name": "probe chat"})
    log("4 thread/name/set:", err(r) or "ok", "| notifications", {m: b.seen[m] for m in b.seen if "name" in m.lower()})
    r = b.request("thread/read", {"threadId": t1["id"]})
    log("4 name now:", repr(r["result"]["thread"].get("name")))

    # 5. the same thread opened by a second server while server B is mid-turn
    _, turn_id = b.turn(t1["id"], "Count from 1 to 200, one number per line.", wait=False)
    time.sleep(1.5)
    c = Codex(d2)
    r = c.request("thread/resume", {**safe, "threadId": t1["id"], "cwd": d2})
    log("5 resume in another server during a running turn:", err(r) or thread_summary(r["result"]["thread"]))
    if "result" in r:
        tr = (r["result"]["thread"].get("turns") or [])[-1:]
        log("5   last turn status seen by the 2nd server:", [x.get("status") for x in tr])
    r = b.request("turn/interrupt", {"threadId": t1["id"], "turnId": turn_id})
    log("5 turn/interrupt in B:", err(r) or "ok")
    end = time.monotonic() + 20
    while time.monotonic() < end:
        m = b.next(20)
        if m.get("method") == "turn/completed":
            log("5   B turn ended:", m["params"]["turn"]["status"])
            break
    c.close()

    # 6. a thread whose rollout file is gone (this probe's own file only)
    r = b.request("thread/start", {**safe, "cwd": d2, "ephemeral": False})
    t2 = r["result"]["thread"]
    made.append(t2["id"])
    b.turn(t2["id"], "Reply with exactly: PONG-3")
    r = b.request("thread/read", {"threadId": t2["id"]})
    p2 = r["result"]["thread"].get("path")
    b.request("thread/unsubscribe", {"threadId": t2["id"]})
    b.close()
    gone = bool(p2) and os.path.exists(p2) and str(t2["id"]) in os.path.basename(p2)
    if gone:
        os.remove(p2)
    log("6 removed the probe's own rollout file:", gone)
    d = Codex(d2)
    r = d.request("thread/read", {"threadId": t2["id"], "includeTurns": True})
    log("6 thread/read of the missing file:", err(r) or thread_summary(r["result"]["thread"]))
    r = d.request("thread/resume", {**safe, "threadId": t2["id"], "cwd": d2})
    log("6 thread/resume of the missing file:", err(r) or thread_summary(r["result"]["thread"]))
    ids, _ = list_ids(d, cwd=os.path.realpath(d2))
    log("6 still listed:", t2["id"] in [x["id"] for x in ids or []])

    # 7. archive / unarchive / delete
    r = d.request("thread/archive", {"threadId": t1["id"]})
    log("7 thread/archive:", err(r) or "ok")
    ids, _ = list_ids(d, cwd=os.path.realpath(d1))
    ids2, _ = list_ids(d, cwd=os.path.realpath(d2))
    arch, _ = list_ids(d, archived=True, cwd=[os.path.realpath(d1), os.path.realpath(d2)])
    log("7   in normal list:", t1["id"] in [x["id"] for x in (ids or []) + (ids2 or [])], "| in archived list:", t1["id"] in [x["id"] for x in arch or []])
    r = d.request("thread/unarchive", {"threadId": t1["id"]})
    log("7 thread/unarchive:", err(r) or "ok")
    r = d.request("thread/read", {"threadId": t1["id"]})
    p1 = r["result"]["thread"].get("path") if "result" in r else None
    for tid in made:
        r = d.request("thread/delete", {"threadId": tid})
        log("7 thread/delete", "t1" if tid == t1["id"] else "t2", ":", err(r) or "ok")
    r = d.request("thread/read", {"threadId": t1["id"]})
    log("7 thread/read after delete:", err(r) or "still there")
    log("7 rollout file after delete exists:", bool(p1) and os.path.exists(p1))
    d.close()
    shutil.rmtree(d1, ignore_errors=True)
    shutil.rmtree(d2, ignore_errors=True)
    log("done; notifications seen by server B:", dict(b.seen))


if __name__ == "__main__":
    main()
