#!/usr/bin/env python3
# S9 probe: does Codex 0.169.0 `thread/list` `searchTerm` find app chats by their title (`preview`, the first
# question)? Case, Thai, emoji, a term past the first line, the second question, `name`, and paging with `cursor`.
# Same safe settings as src-tauri/src/codex.rs; threads are saved (ephemeral false) in an empty temp folder, as S8 does.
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
        r = self.request("initialize", {"clientInfo": {"name": "s9-probe", "version": "0"}})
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



FIRST = {
    "en": "Apple pie recipe please. Reply with exactly: OK",
    "en2": "Second APPLE question. Reply with exactly: OK",
    "th": "สูตรแกงเขียวหวานไก่ ตอบว่า OK เท่านั้น",
    "th2": "แกงส้มชะอม ตอบว่า OK เท่านั้น",
    "emoji": "Fruit 🍎 basket. Reply with exactly: OK",
    "long": "Reply with exactly: OK. " + "filler words " * 30 + "ZEBRAEND",
    "multi": "First line only\nSecondLineWORD. Reply with exactly: OK",
}


def main():
    d = tempfile.mkdtemp(prefix="s9-probe-")
    DIRS.update({"<empty>": os.path.realpath(d), "<empty0>": d})
    log("codex", subprocess.run(["codex", "--version"], capture_output=True, text=True).stdout.strip())
    c = Codex(d)
    safe = {"approvalPolicy": "never", "sandbox": "read-only"}
    ids = {}
    try:
        for k, text in FIRST.items():
            t = c.request("thread/start", {**safe, "cwd": d, "ephemeral": False})["result"]["thread"]
            ids[t["id"]] = k
            st, _ = c.turn(t["id"], text)
            log("made", k, st)
        en = [i for i, k in ids.items() if k == "en"][0]
        st, _ = c.turn(en, "MANGOSECOND. Reply with exactly: OK")
        log("second question in en:", st)
        r = c.request("thread/name/set", {"threadId": [i for i, k in ids.items() if k == "th2"][0], "name": "NAMEONLY"})
        log("name/set th2:", err(r) or "ok")
        cwd = os.path.realpath(d)

        def search(term, limit=50, cursor=None):
            p = {"cwd": cwd, "limit": limit, "sortKey": "created_at", "sortDirection": "desc", "searchTerm": term}
            if cursor:
                p["cursor"] = cursor
            t0 = time.monotonic()
            r = c.request("thread/list", p)
            ms = (time.monotonic() - t0) * 1000
            if "error" in r:
                return None, None, err(r), ms
            res = r["result"]
            return sorted(ids.get(x["id"], "OTHER") for x in res["data"]), res.get("nextCursor"), None, ms

        all_ = search(None)
        log("no term:", all_[0])
        prev = {x["id"]: x.get("preview") for x in c.request("thread/list", {"cwd": cwd, "limit": 50})["result"]["data"]}
        log("previews:", {ids[i]: (p or "")[:30] + ("…" if p and len(p) > 30 else "") for i, p in prev.items()})
        for term in ["apple", "APPLE", "Apple pie", "pie", "แกง", "เขียวหวาน", "แกงเขียว", "เขียวหวาน ไก่", "🍎", "ZEBRAEND",
                     "SecondLineWORD", "First line", "MANGOSECOND", "NAMEONLY", "nomatchxyz", "", "  apple  ", "a%", "_"]:
            got, nxt, e, ms = search(term)
            log(f"search {term!r}:", e or got, f"{ms:.0f} ms", "next" if nxt else "")
        got, nxt, e, _ = search("OK", limit=2)
        pages = [got]
        while nxt and len(pages) < 10:
            got, nxt, e, _ = search("OK", limit=2, cursor=nxt)
            pages.append(got)
        log("paging 'OK' limit 2:", pages, e or "")
    finally:
        for tid in ids:
            r = c.request("thread/delete", {"threadId": tid})
            if "error" in r:
                log("delete failed:", err(r))
        log("deleted", len(ids), "probe threads")
        c.close()
        shutil.rmtree(d, ignore_errors=True)


if __name__ == "__main__":
    main()
