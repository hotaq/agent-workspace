#!/usr/bin/env python3
# S8 probe 2 (task 1 of docs/stories/S8-saved-chats.md): can one app-server run turns in two threads at the same time,
# with every event kept apart by threadId; what thread/items/list returns; what happens when Codex dies mid-turn.
# Uses the Codex class and safe settings of s8-resume-probe.py, with one fixed empty folder for every thread, as S8 plans.
# Privacy: only this probe's own threads are listed (cwd filter) and logged; all of them are deleted at the end.
import collections, importlib.util, json, os, shutil, signal, tempfile, time

spec = importlib.util.spec_from_file_location("p1", os.path.join(os.path.dirname(__file__), "s8-resume-probe.py"))
p1 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(p1)
log, tidy, Codex, err = p1.log, p1.tidy, p1.Codex, p1.err
SAFE = {"approvalPolicy": "never", "sandbox": "read-only"}
NOTES = []  # warnings, deprecation notices, errors from every recorder
COUNT = "Count from 1 to {n}, one number per line, nothing else."


def thread_of(m):
    p = m.get("params") or {}
    return p.get("threadId") or (p.get("thread") or {}).get("id") or (p.get("turn") or {}).get("threadId")


class Recorder:
    """Reads one server's messages and keeps them per thread."""

    def __init__(self, c, names):
        self.c, self.names = c, names
        self.events = collections.defaultdict(collections.Counter)  # thread -> method -> n
        self.no_thread = collections.Counter()  # notifications without a thread id
        self.deltas = collections.defaultdict(dict)  # thread -> itemId -> text
        self.final = collections.defaultdict(dict)  # thread -> itemId -> text
        self.order = []  # thread tag of each delta, in arrival order
        self.done = {}  # thread -> turn status
        self.notes = NOTES
        # every message this server reads, also inside request() and turn(), goes through take()
        c._raw = getattr(c, "_raw", c.next)
        c.next = lambda timeout=90: self._seen(c._raw(timeout))

    def _seen(self, m):
        self.take(m)
        return m

    def pump(self, until, timeout=120):
        end = time.monotonic() + timeout
        while not until() and time.monotonic() < end:
            try:
                self.c.next(max(0.1, end - time.monotonic()))
            except Exception:
                break
        return until()

    def take(self, m):
        meth = m.get("method")
        if meth is None or meth == "__eof__":
            return
        p = m.get("params") or {}
        t = thread_of(m)
        if meth in ("warning", "deprecationNotice", "error", "configWarning"):
            self.notes.append(f"{meth} [{self.names.get(t, t and 'other')}]: {tidy(json.dumps(p, ensure_ascii=False))[:300]}")
        if t is None:
            self.no_thread[meth] += 1
            return
        self.events[t][meth] += 1
        if meth == "item/agentMessage/delta":
            self.deltas[t][p["itemId"]] = self.deltas[t].get(p["itemId"], "") + p["delta"]
            self.order.append(self.names.get(t, "?"))
        if meth == "item/completed" and p["item"].get("type") == "agentMessage":
            self.final[t][p["item"]["id"]] = p["item"].get("text", "")
        if meth == "turn/completed":
            self.done[t] = p["turn"]["status"]


def runs(order):
    out = []
    for x in order:
        if out and out[-1][0] == x:
            out[-1][1] += 1
        else:
            out.append([x, 1])
    return out


def check_numbers(text, n):
    nums = [s.strip() for s in text.strip().splitlines() if s.strip()]
    return nums == [str(i) for i in range(1, n + 1)]


def last_turn(c, tid):
    r = c.request("thread/turns/list", {"threadId": tid, "limit": 5})
    if "error" in r:
        return err(r)
    return [(x.get("status"), len(x.get("items", []))) for x in r["result"]["data"]]


def main():
    d = tempfile.mkdtemp(prefix="s8-probe-fixed-")
    real = os.path.realpath(d)
    p1.DIRS.update({"<app-folder>": real, "<app-folder0>": d})
    made = []

    def start(c, ephemeral=False):
        r = c.request("thread/start", {**SAFE, "cwd": real, "ephemeral": ephemeral})
        made.append(r["result"]["thread"]["id"])
        return r["result"]["thread"]

    def ours(c):
        r = c.request("thread/list", {"cwd": real, "limit": 100})
        return [x["id"] for x in r["result"]["data"]]

    a = Codex(d)
    # 0. a thread with no turn yet: saved? listed?
    t0 = start(a)
    path0 = t0.get("path")
    log("0 new thread, no turn: file exists", bool(path0) and os.path.exists(path0), "| listed", t0["id"] in ours(a))

    # 1. two turns at the same time in one server
    ta, tb = start(a), start(a)
    names = {ta["id"]: "A", tb["id"]: "B", t0["id"]: "T0"}
    rec = Recorder(a, names)
    ida = a.send("turn/start", {"threadId": ta["id"], "input": [{"type": "text", "text": COUNT.format(n=120)}]})
    idb = a.send("turn/start", {"threadId": tb["id"], "input": [{"type": "text", "text": COUNT.format(n=80)}]})
    replies = {}

    def got_replies():
        return ida in replies and idb in replies

    while not got_replies():
        m = a.next(60)
        if m.get("id") in (ida, idb) and "method" not in m:
            replies[m["id"]] = m
    log("1 turn/start A and B sent back to back: A", err(replies[ida]) or "ok", "| B", err(replies[idb]) or "ok")
    rec.pump(lambda: ta["id"] in rec.done and tb["id"] in rec.done)
    r = runs(rec.order)
    log("1 both ended: A", rec.done.get(ta["id"]), "| B", rec.done.get(tb["id"]))
    log("1 deltas in arrival order, as runs:", " ".join(f"{x}{n}" for x, n in r[:40]), "…" if len(r) > 40 else "",
        "| switches between threads:", len(r) - 1)
    for t, tag, n in ((ta["id"], "A", 120), (tb["id"], "B", 80)):
        final = "".join(rec.final[t].values())
        joined = "".join(rec.deltas[t].values())
        log(f"1 {tag}: deltas joined == item/completed text: {joined == final} | answer is 1..{n}: {check_numbers(final, n)} | events {dict(rec.events[t])}")
    log("1 notifications without a thread id:", dict(rec.no_thread))
    log("1 events for any other thread:", {names.get(k, 'other'): sum(v.values()) for k, v in rec.events.items() if k not in (ta["id"], tb["id"])})

    # 2. while A runs: steer A, stop B, resume a third (saved, idle) thread, start a turn there
    rec = Recorder(a, names)
    tc = start(a)
    names[tc["id"]] = "C"
    st, _ = a.turn(tc["id"], "Reply with exactly: PONG-C")
    log("2 C first turn:", st)
    a.request("thread/unsubscribe", {"threadId": tc["id"]})
    ra = a.request("turn/start", {"threadId": ta["id"], "input": [{"type": "text", "text": COUNT.format(n=150)}]})
    rb = a.request("turn/start", {"threadId": tb["id"], "input": [{"type": "text", "text": COUNT.format(n=150)}]})
    turn_a, turn_b = ra["result"]["turn"]["id"], rb["result"]["turn"]["id"]
    rec.pump(lambda: rec.events[ta["id"]]["item/agentMessage/delta"] >= 3 and rec.events[tb["id"]]["item/agentMessage/delta"] >= 3, 60)
    r = a.request("turn/steer", {"threadId": ta["id"], "expectedTurnId": turn_a,
                                 "input": [{"type": "text", "text": "Stop counting. Reply with exactly: STEERED-A"}]})
    log("2 turn/steer A while B runs:", err(r) or "ok")
    r = a.request("turn/interrupt", {"threadId": tb["id"], "turnId": turn_b})
    log("2 turn/interrupt B while A runs:", err(r) or "ok")
    r = a.request("thread/resume", {**SAFE, "threadId": tc["id"], "cwd": real})
    log("2 thread/resume C while A runs:", err(r) or f"ok, {len(r['result']['thread'].get('turns') or [])} turns")
    rc = a.request("turn/start", {"threadId": tc["id"], "input": [{"type": "text", "text": "Reply with exactly: PONG-C2"}]})
    log("2 turn/start C while A runs:", err(rc) or "ok")
    rec.pump(lambda: all(t in rec.done for t in (ta["id"], tb["id"], tc["id"])))
    for t, tag in ((ta["id"], "A"), (tb["id"], "B"), (tc["id"], "C")):
        texts = [x.replace("\n", "⏎")[:50] for x in rec.final[t].values()]
        log(f"2 {tag}: turn {rec.done.get(t)} | agent messages {texts}")
    log("2 B after the stop, saved turns (status, items) newest first:", last_turn(a, tb["id"]))
    log("2 switches between threads in the delta stream:", len(runs(rec.order)) - 1)

    # 3. thread/items/list: the shape of an item
    r = a.request("thread/items/list", {"threadId": ta["id"], "limit": 50})
    data = r["result"]["data"]
    log("3 thread/items/list: keys of an entry", sorted(data[0].keys()) if data else None)
    kinds = collections.Counter()
    for x in data:
        item = x.get("item", x)
        kinds[item.get("type") or item.get("kind") or str(sorted(item.keys()))] += 1
    log("3 item kinds:", dict(kinds))
    r = a.request("thread/turns/list", {"threadId": ta["id"], "limit": 5, "itemsView": "full"})
    log("3 thread/turns/list itemsView=full:", err(r) or [(x.get("status"), [i.get("type") for i in x.get("items", [])]) for x in r["result"]["data"]])

    # 4. Codex dies (SIGKILL) while A and B both answer
    rec = Recorder(a, names)
    a.request("turn/start", {"threadId": ta["id"], "input": [{"type": "text", "text": COUNT.format(n=300)}]})
    a.request("turn/start", {"threadId": tb["id"], "input": [{"type": "text", "text": COUNT.format(n=300)}]})
    rec.pump(lambda: rec.events[ta["id"]]["item/agentMessage/delta"] >= 5 and rec.events[tb["id"]]["item/agentMessage/delta"] >= 5, 60)
    a.p.send_signal(signal.SIGKILL)
    a.p.wait()
    log("4 killed Codex mid-turn; A deltas", rec.events[ta["id"]]["item/agentMessage/delta"], "| B deltas",
        rec.events[tb["id"]]["item/agentMessage/delta"], "| exit", a.p.returncode)
    b = Codex(d)
    log("4 new server: our threads listed", sorted(names.get(t, "?") for t in ours(b)))
    for t, tag in ((ta["id"], "A"), (tb["id"], "B")):
        r = b.request("thread/read", {"threadId": t})
        st = err(r) or r["result"]["thread"]["status"]
        log(f"4 {tag}: status {st} | last turns (status, items) newest first {last_turn(b, t)}")
    r = b.request("thread/resume", {**SAFE, "threadId": ta["id"], "cwd": real})
    if "error" in r:
        log("4 resume A after the crash:", err(r))
    else:
        turns = r["result"]["thread"].get("turns") or []
        log("4 resume A after the crash: ok, last turn", turns[-1].get("status") if turns else None,
            "| its items", [i.get("type") for i in (turns[-1].get("items", []) if turns else [])])
        st, ans = b.turn(ta["id"], "Reply with exactly: AFTER-CRASH")
        log("4 new turn in A after the crash:", st, repr(ans[:30]))

    # 5. clean up: delete every thread this probe made
    for t in made:
        r = b.request("thread/delete", {"threadId": t})
        if "error" in r:
            log("5 delete", names.get(t, "?"), err(r))
    log("5 our threads left:", len(ours(b)))
    for n in dict.fromkeys(NOTES):
        log("notes:", n)
    b.close()
    shutil.rmtree(d, ignore_errors=True)


if __name__ == "__main__":
    main()
