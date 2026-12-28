#!/usr/bin/env python3
"""Fake `codex app-server` for the S8 tests: many saved threads in one process, no network, no model.

It copies what the S8 probes saw on real Codex 0.169.0 (docs/probes/s8-*.log):
- turns in several threads run at the same time, their events interleaved, each carrying its threadId
- a thread is saved (in FAKE_STORE, standing in for ~/.codex) only once its first turn starts
- `thread/list` filters by exact cwd, newest first, in pages (`nextCursor`)
- `thread/resume` rewrites the thread's cwd and answers with the effective settings
- a thread whose file is gone: -32600 on resume, and it drops out of the list
- a turn that was running when the process died is saved as `interrupted` with only its userMessage
- an interrupted turn keeps only its userMessage; a steer is saved as a userMessage in the same turn
- as upstream 0.169.0: `thread/unsubscribe` never ends a running turn (it runs on and is saved; its events are no
  longer sent), and `turn/start` while a turn is active steers the text into that turn (start_or_steer_turn) and
  answers with the active turn's id

A turn's text picks its behaviour: "slow" runs until turn/interrupt (at most 10 s), "deaf" confirms turn/interrupt
1.5 s late, "numb" ignores turn/interrupt and runs 20 s (a Stop Codex never confirms), "late" ignores turn/interrupt
and completes 2 s after it started (a steer keeps it going), "stay" is "slow" that a steer keeps going, "brief" is "late" in 0.6 s, "mute" never answers turn/start (nothing saved), "hush"
saves the thread and its turn but never answers turn/start; a steer with "unseen" is taken but never shown in the turn, one with "tardy" is shown only just before the next steer's item
(the process answers nothing more for that request), "crash" kills the process after
two pieces; "say:<a>|<b>|…" answers exactly "<a><b>…", one piece each (no other word in it counts; a piece "<die>" kills the process there); anything else answers in 5 pieces. Several turns run at once and their pieces are sent round robin.

S14: `model/list` answers in two pages (cursor "p2"): fake-alpha (default; low, medium (its default), high), a hidden
model, then fake-beta (minimal, low) and fake-plain (no efforts); FAKE_MODE models_fail answers it with an error. A thread has the
default model and effort until a `turn/start` carries `model` (and `effort`): then it keeps them, as Codex 0.169.0 does, and
`thread/read` (saved threads only) says `model` and `reasoningEffort`. A `turn/start` with a model or effort the list does not
have is refused; FAKE_LOG + ".turns" gets one JSON line of the `model`/`effort` keys of each `turn/start`.

S19: `thread/compact/start` modes: compact_refused (error), compact_failed (the turn fails), compact_silent (accepted, no turn),
compact_slow (the turn runs until turn/interrupt), compact_foreign (another turn's item and end come first).
S19: FAKE_MODE compact | compact_stale (as ok, and each turn compacts its context before it completes: `item/started` and
`item/completed` of a `contextCompaction` item with the turn's id; stale: the same for another, older turn comes first).

FAKE_MODE: usage | usage_nowindow | usage_early | usage_stale (as ok, and each turn reports `thread/tokenUsage/updated` before it
completes, as Codex 0.169.0 does: last.totalTokens 12000 + 500 per turn of the thread, modelContextWindow 475000 or null;
early: once, before the first piece, none at the end; stale: a report of another turn comes first) |
ok | read_refused (`thread/read` answers -32600 for a thread that is there) | archived_list_down (only the archived list fails) | unsafe_resume (resume answers approval "on-request") | list_fail (page 2 of thread/list fails) |
list_slow (pages after the first answer after 8 s) | start_slow (initialize answers after 3 s) |
resume_wait (`thread/resume` makes FAKE_LOG + ".resume" and waits, up to 20 s, for FAKE_LOG + ".go" to exist: a chat that is being
opened again, held; it blocks the fake, as everything here is one thread) |
models_many (`model/list` has 100 models on its first page and an error on the second: nothing past the first page is needed).
S28: FAKE_LOG + ".inits" gets one JSON line of each `initialize` params, FAKE_LOG + ".startparams" one of each `thread/start` params, and
FAKE_LOG + ".replies" one of each reply Thoth sends to a request of ours (`item/tool/call`). FAKE_MODE memory: when FAKE_STORE + ".script" exists,
the next turn sends its steps right after it starts, then the file is removed and the turn runs as usual. The file is a JSON list; a step is a
message (any string "$THREAD" / "$TURN" in it is the thread's and the turn's id), `{"big": N}` (one line of N bytes that is no JSON), or
`{"wait": N}` (N ms: the replies so far are recorded, as everything here is one thread).
FAKE_STORE: the JSON file holding the saved threads; FAKE_SEED="<ours>,<cli>" fills an empty store with that many
threads in this folder and in another folder; FAKE_MISSING="<i>,…" marks seeded threads whose file is gone. FAKE_LOG: every method received is appended, one per line.
FAKE_PID_FILE: this process id and its folder are appended, as in fake-codex.py.
"""
import json, os, queue, sys, threading, time, uuid

mode = os.environ.get("FAKE_MODE", "ok")
STORE = os.environ["FAKE_STORE"]
LOG = os.environ.get("FAKE_LOG")
# Codex 0.169.0 reads its stored login at process startup.
signed_out = mode == "signed_out" or (mode == "external_login" and not os.path.exists(STORE + ".login"))
if os.environ.get("FAKE_PID_FILE"):
    with open(os.environ["FAKE_PID_FILE"], "a") as f:
        f.write(f"{os.getpid()} {os.getcwd()}\n")
args = sys.argv[1:]
here = os.path.realpath(os.getcwd())
CLI_DIR = "/elsewhere/cli-project"
# the app folder must be private and empty, as the hub checks before it starts us
assert oct(os.stat(here).st_mode & 0o777) == "0o700" and os.listdir(here) == [], "app folder not private/empty"


def load():
    try:
        with open(STORE) as f:
            threads = json.load(f)
    except FileNotFoundError:
        threads = {}
        ours, cli = (int(x) for x in os.environ.get("FAKE_SEED", "0,0").split(","))
        missing = {int(x) for x in os.environ.get("FAKE_MISSING", "").split(",") if x}
        for i in range(ours + cli):
            tid = str(uuid.UUID(int=0x01A23C00_0000_7000_8000_000000000000 + i))
            text = f"seeded question {i}"
            threads[tid] = {"id": tid, "cwd": here if i < ours else CLI_DIR, "createdAt": 1_700_000_000 + i,
                            "updatedAt": 1_700_000_000 + i, "preview": text, "missing": i in missing,
                            "turns": [{"id": f"{tid}-t1", "status": "completed",
                                       "items": [{"type": "userMessage", "text": text},
                                                 {"type": "agentMessage", "text": f"seeded answer {i}"}]}]}
    for t in threads.values():  # Codex after a crash: a turn that was running is saved as interrupted
        for tr in t["turns"]:
            if tr["status"] == "inProgress":
                tr["status"] = "interrupted"
                tr["items"] = [i for i in tr["items"] if i["type"] == "userMessage"]
    return threads


saved = load()


def save():
    with open(STORE + ".tmp", "w") as f:
        json.dump(saved, f)
    os.replace(STORE + ".tmp", STORE)


save()
loaded = {}  # thread id -> thread (also threads not saved yet)
muted = set()  # threads unsubscribed while a turn ran: their events are no longer sent
running = {}  # thread id -> {turn, left, slow_until, crash, n}
clock = [1_800_000_000]


def send(msg):
    sys.stdout.write(json.dumps(msg) + "\n")
    sys.stdout.flush()


def reply(req, result):
    send({"id": req["id"], "result": result})


def error(req, code, message):
    send({"id": req["id"], "error": {"code": code, "message": message}})


inbox = queue.Queue()


def _reader():
    for line in sys.stdin:
        inbox.put(json.loads(line))
    inbox.put(None)


threading.Thread(target=_reader, daemon=True).start()


def now():
    clock[0] += 1
    return clock[0]


def meta(t):
    return {"id": t["id"], "cwd": t["cwd"], "createdAt": t["createdAt"], "updatedAt": t["updatedAt"],
            "preview": t["preview"], "name": t.get("name"), "ephemeral": False, "source": "vscode",
            "model": t.get("model", "fake-alpha"), "reasoningEffort": t.get("effort", "medium"),
            "status": {"type": "idle" if t["id"] in loaded else "notLoaded"}, "turns": []}


def effort_options(*words):
    return [{"reasoningEffort": w, "description": f"{w} thinking"} for w in words]


MODELS = {
    "fake-alpha": ("Fake Alpha", "The default model", "medium", effort_options("low", "medium", "high")),
    "fake-hidden": ("Fake Hidden", "Not for the picker", "low", effort_options("low")),
    "fake-beta": ("Fake Beta", "A smaller model", "low", effort_options("minimal", "low")),
    "fake-plain": ("Fake Plain", "Nothing to choose", "none", []),
}


def model_entry(mid):
    name, desc, default, efforts = MODELS[mid]
    return {"id": mid, "model": mid, "displayName": name, "description": desc, "hidden": mid == "fake-hidden", "isDefault": mid == "fake-alpha",
            "defaultReasoningEffort": default, "supportedReasoningEfforts": efforts, "inputModalities": ["text"], "supportsPersonality": False}


def wire_turn(tr):
    items = []
    for i, it in enumerate(tr["items"]):
        if it["type"] == "userMessage":
            items.append({"type": "userMessage", "id": f"{tr['id']}-i{i}", "content": [{"type": "text", "text": it["text"]}]})
        else:
            items.append({"type": "agentMessage", "id": f"{tr['id']}-i{i}", "text": it["text"]})
    return {"id": tr["id"], "status": tr["status"], "items": items}


def effective(cwd):
    approval = "on-request" if mode == "unsafe_resume" else "never"
    return {"approvalPolicy": approval, "sandbox": {"type": "readOnly", "networkAccess": False}, "cwd": cwd}


def safe(p):
    return p.get("sandbox") == "read-only" and p.get("approvalPolicy") == "never" and not p.get("config") \
        and os.path.realpath(p.get("cwd") or "/") == here and "--disable" in args


def page(items, cursor, limit):
    start = int(cursor or 0)
    limit = max(1, min(int(limit or 25), 100))
    rest = items[start:start + limit]
    nxt = str(start + limit) if start + limit < len(items) else None
    return rest, nxt


def tick():
    """One piece for every running turn, round robin, so the threads' events interleave."""
    for tid, r in list(running.items()):
        t, tr = loaded[tid], r["turn"]
        if r.get("end_at") is not None:
            if time.monotonic() >= r["end_at"]:
                r["turn"]["items"] = [i for i in r["turn"]["items"] if i["type"] == "userMessage"]
                end_turn(tid, "interrupted")
            continue
        if r["slow_until"] is not None:
            if time.monotonic() < r["slow_until"]:
                piece(tid, r, "tick ")
                continue
        elif r.get("say"):
            if r["say"][0] == "<die>":
                os._exit(9)  # the process dies mid-answer: the turn ends with no answer
            piece(tid, r, r["say"].pop(0))
            continue
        elif r["say"] is None and r["left"] > 0:
            r["left"] -= 1
            piece(tid, r, f"w{5 - r['left']} ")
            if r["crash"] and r["left"] <= 3:
                os._exit(9)
            continue
        text = r["text"] if r["say"] is not None else r["text"].strip()
        tr["items"].append({"type": "agentMessage", "text": text})
        event(tid, {"method": "item/completed", "params": {"threadId": tid, "turnId": tr["id"], "completedAtMs": 0,
                                                     "item": {"type": "agentMessage", "id": r["item"], "text": text}}})
        end_turn(tid, "completed")


def event(tid, msg):
    if tid not in muted:
        send(msg)


def usage_event(tid, turn_id, last, window=475000):
    usage = {"inputTokens": last - 5, "cachedInputTokens": 0, "cacheWriteInputTokens": 0, "outputTokens": 5, "reasoningOutputTokens": 0, "totalTokens": last}
    event(tid, {"method": "thread/tokenUsage/updated", "params": {"threadId": tid, "turnId": turn_id, "tokenUsage": {
        "last": usage, "total": {**usage, "totalTokens": 3 * last}, "modelContextWindow": window}}})


def piece(tid, r, delta):
    if mode == "usage_early" and r["text"] == "":  # reported while the turn still runs, before its first piece
        usage_event(tid, r["turn"]["id"], 12000 + 500 * len(loaded[tid]["turns"]))
    r["text"] += delta
    event(tid, {"method": "item/agentMessage/delta", "params": {"threadId": tid, "turnId": r["turn"]["id"], "itemId": r["item"], "delta": delta}})


def end_turn(tid, status):
    r = running.pop(tid)
    r["turn"]["status"] = status
    t = loaded[tid]
    t["updatedAt"] = now()
    save()
    if mode in ("compact", "compact_stale"):
        for turn_id in (["an-older-turn"] if mode == "compact_stale" else []) + [r["turn"]["id"]]:
            for method in ("item/started", "item/completed"):
                event(tid, {"method": method, "params": {"threadId": tid, "turnId": turn_id, "item": {"type": "contextCompaction", "id": "c-" + turn_id}}})
    if mode.startswith("usage") and mode != "usage_early":
        last = 12000 + 500 * len(t["turns"])
        if mode == "usage_stale":  # a report of some other, older turn comes first: it is not this turn's
            usage_event(tid, "an-older-turn", 99999)
        usage_event(tid, r["turn"]["id"], last, None if mode == "usage_nowindow" else 475000)
    event(tid, {"method": "turn/completed", "params": {"threadId": tid, "turn": {"id": r["turn"]["id"], "status": status, "items": []}}})
    if tid in muted:  # unsubscribed while it ran: its end is not sent either, and it is unloaded now
        muted.discard(tid)
        loaded.pop(tid, None)


def script(tid, turn_id):
    """S28: the steps of FAKE_STORE + '.script' (once), with the thread's and the turn's ids put in."""
    path = STORE + ".script"
    if mode != "memory" or not os.path.exists(path):
        return
    with open(path) as f:
        steps = json.loads(f.read().replace("$THREAD", tid).replace("$TURN", turn_id))
    os.remove(path)
    for step in steps:
        if "big" in step:
            sys.stdout.write("x" * step["big"] + "\n")
            sys.stdout.flush()
        elif "wait" in step:
            deadline = time.monotonic() + step["wait"] / 1000
            while time.monotonic() < deadline:
                try:
                    req = inbox.get(timeout=0.01)
                except queue.Empty:
                    continue
                if req is None:
                    os._exit(0)
                handle(req)
        else:
            send(step)


def handle(req):
    method, p = req.get("method"), req.get("params") or {}
    if method is None and ("result" in req or "error" in req):  # S28: Thoth's answer to a request of ours
        if LOG:
            with open(LOG + ".replies", "a") as f:
                f.write(json.dumps(req) + "\n")
        return
    if LOG and method:
        with open(LOG, "a") as f:
            f.write(method + "\n")
    if method == "initialize":
        if LOG:
            with open(LOG + ".inits", "a") as f:
                f.write(json.dumps(p) + "\n")
        if mode == "start_slow":
            time.sleep(3)
        reply(req, {"userAgent": "agent-workspace/0.169.0 (fake hub)", "codexHome": "/nonexistent", "platformFamily": "unix", "platformOs": "fake"})
    elif method == "account/read":
        if mode == "slow_account":
            time.sleep(2)
        reply(req, {"account": None if signed_out else {"type": "chatgpt", "email": None, "planType": "plus"}, "requiresOpenaiAuth": True})
    elif method == "config/read":
        off = {args[i + 1]: False for i, a in enumerate(args[:-1]) if a == "--disable"}
        if "features.multi_agent_v2.max_concurrent_threads_per_session=1" in args:
            off["multi_agent_v2"] = {"enabled": False, "max_concurrent_threads_per_session": 1}
        agents = {"enabled": False} if "agents.enabled=false" in args else None
        reply(req, {"config": {"features": off, "agents": agents, "mcp_servers": {}}, "origins": {}})
    elif method == "thread/start":
        if not safe(p) or p.get("ephemeral") is not False:
            return error(req, -32600, "unsafe settings")
        if LOG:  # S11: the instructions each new thread was given
            with open(LOG + ".starts", "a") as f:
                f.write(json.dumps(p.get("developerInstructions")) + "\n")
        if LOG:
            with open(LOG + ".startparams", "a") as f:
                f.write(json.dumps(p) + "\n")
        tid = str(uuid.uuid4())
        t = {"id": tid, "cwd": here, "createdAt": now(), "updatedAt": clock[0], "preview": "", "missing": False, "turns": []}
        loaded[tid] = t
        reply(req, {"thread": meta(t), "model": "fake-alpha", **effective(here)})
    elif method == "thread/list":
        cwds = p.get("cwd")
        cwds = [cwds] if isinstance(cwds, str) else cwds
        if mode == "list_down":
            return error(req, -32603, "list failed")
        if mode == "archived_list_down" and p.get("archived"):
            return error(req, -32603, "list failed")
        if mode == "list_fail" and p.get("cursor"):
            return error(req, -32603, "list failed")
        if mode == "list_slow" and p.get("cursor"):
            time.sleep(8)
        items = sorted((t for t in saved.values() if not t["missing"] and (cwds is None or t["cwd"] in cwds)
                        and t.get("archived", False) == p.get("archived", False)),
                       key=lambda t: t["createdAt"], reverse=True)
        rest, nxt = page(items, p.get("cursor"), p.get("limit"))
        reply(req, {"data": [meta(t) for t in rest], "nextCursor": nxt})
    elif method in ("thread/read", "thread/name/set", "thread/archive", "thread/unarchive", "thread/delete"):
        tid = p.get("threadId")
        t = saved.get(tid)
        if t is None or t["missing"]:
            return error(req, -32600, "thread not found")
        if method == "thread/read":
            if mode == "read_refused":
                return error(req, -32600, "bad request")
            return reply(req, {"thread": meta(t)})
        if method == "thread/name/set":
            t["name"] = p["name"]
        elif method in ("thread/archive", "thread/unarchive"):
            if t.get("archived", False) == (method == "thread/archive"):  # as Codex: it looks the rollout up where it is not
                return error(req, -32600, f"no rollout found for thread id {tid}")
            t["archived"] = method == "thread/archive"
        else:
            del saved[tid]
        save()
        reply(req, {})
    elif method == "thread/resume":
        if mode == "resume_wait" and LOG:
            open(LOG + ".resume", "w").close()
            for _ in range(2000):
                if os.path.exists(LOG + ".go"):
                    break
                time.sleep(0.01)
        t = saved.get(p.get("threadId"))
        if t is None or t["missing"]:
            if t is not None:
                del saved[t["id"]]  # like Codex: the state db drops it
                save()
            return error(req, -32600, f"no rollout found for thread id {p.get('threadId')}")
        if t.get("archived", False):
            return error(req, -32600, f"thread {p.get('threadId')} is archived")  # as Codex 0.169.0: an archived thread is not resumed
        if not safe(p):
            return error(req, -32600, "unsafe settings")
        t["cwd"] = os.path.realpath(p["cwd"])  # resume rewrites the saved cwd, as on real Codex
        save()
        loaded[t["id"]] = t
        muted.discard(t["id"])
        turns = [] if p.get("excludeTurns") else [wire_turn(tr) for tr in t["turns"]]
        reply(req, {"thread": {**meta(t), "turns": turns}, **effective(t["cwd"])})
    elif method == "thread/turns/list":
        t = loaded.get(p.get("threadId")) or saved.get(p.get("threadId"))
        if t is None:
            return error(req, -32600, "thread not found")
        turns = [wire_turn(tr) for tr in t["turns"]]
        if p.get("sortDirection") != "asc":
            turns.reverse()
        rest, nxt = page(turns, p.get("cursor"), p.get("limit"))
        reply(req, {"data": rest, "nextCursor": nxt})
    elif method == "thread/unsubscribe":
        tid = p.get("threadId")
        status = "notLoaded" if tid not in loaded else "unsubscribed"
        if tid in running:
            muted.add(tid)  # the turn runs on (upstream thread_unsubscribe.rs); only its events stop
        else:
            loaded.pop(tid, None)
        reply(req, {"status": status})
    elif method == "model/list":
        if mode == "models_fail":
            return error(req, -32603, "model list failed")
        first = p.get("cursor") is None
        if mode == "models_many":
            if not first:
                return error(req, -32603, "a page nobody needs")
            many = [{"id": f"m{i}", "model": f"m{i}", "displayName": f"M{i}", "description": None, "hidden": False, "isDefault": i == 0,
                     "defaultReasoningEffort": None, "supportedReasoningEfforts": [], "inputModalities": ["text"], "supportsPersonality": False} for i in range(100)]
            return reply(req, {"data": many, "nextCursor": "p2"})
        ids = ["fake-alpha", "fake-hidden"] if first else ["fake-beta", "fake-plain"]
        reply(req, {"data": [model_entry(i) for i in ids], "nextCursor": "p2" if first else None})
    elif method == "turn/start":
        tid = p.get("threadId")
        t = loaded.get(tid)
        if t is None:
            return error(req, -32600, f"thread not loaded: {tid}")
        picked = {k: p[k] for k in ("model", "effort") if k in p}
        if LOG:
            with open(LOG + ".turns", "a") as f:
                f.write(json.dumps(picked) + "\n")
        if "model" in picked:
            m = MODELS.get(picked["model"])
            if m is None or ("effort" in picked and picked["effort"] not in [e["reasoningEffort"] for e in m[3]]) or ("effort" not in picked and m[3]):
                return error(req, -32600, "unknown model or effort")
            t["model"] = picked["model"]
            t["effort"] = picked.get("effort")
        elif "effort" in picked:
            return error(req, -32600, "effort without a model")
        text = p["input"][0]["text"]
        if tid in running:  # upstream start_or_steer_turn: the text joins the active turn
            r = running[tid]
            k = len(r["turn"]["items"])
            r["turn"]["items"].append({"type": "userMessage", "text": text})
            reply(req, {"turn": {"id": r["turn"]["id"], "status": "inProgress", "items": []}})
            event(tid, {"method": "item/started", "params": {"threadId": tid, "turnId": r["turn"]["id"], "startedAtMs": 0, "item": {
                "type": "userMessage", "id": f"{r['turn']['id']}-i{k}", "content": [{"type": "text", "text": text}], "clientId": None}}})
            return
        say = text.split("|") if text.startswith("say:") else None
        if say:
            say[0] = say[0][4:]
            text_flags = ""
        else:
            text_flags = text
        if "mute" in text_flags:
            return  # no reply, no events, nothing saved
        if not t["turns"]:
            t["preview"] = text
            saved[tid] = t  # saved from the first turn on
        n = len(t["turns"]) + 1
        tr = {"id": f"{tid[:8]}-u{n}", "status": "inProgress", "items": [{"type": "userMessage", "text": text}]}
        t["turns"].append(tr)
        save()
        if "hush" in text_flags:
            return  # saved (with its turn, as Codex does before it answers), then no reply and no events
        if mode == "slow_brief_ack" and "brief" in text_flags:
            time.sleep(0.45)
        reply(req, {"turn": {"id": tr["id"], "status": "inProgress", "items": []}})
        send({"method": "turn/started", "params": {"threadId": tid, "turn": {"id": tr["id"], "status": "inProgress", "items": []}}})
        send({"method": "item/started", "params": {"threadId": tid, "turnId": tr["id"], "startedAtMs": 0, "item": {
            "type": "userMessage", "id": f"{tr['id']}-i0", "content": [{"type": "text", "text": text}], "clientId": None}}})
        script(tid, tr["id"])
        text = text_flags
        running[tid] = {"turn": tr, "left": 5, "text": "", "item": f"{tr['id']}-m", "say": say,
                        "slow_until": time.monotonic() + (20 if "numb" in text else 2 if "late" in text else 0.6 if "brief" in text else 10) if any(w in text for w in ("slow", "deaf", "numb", "late", "stay", "brief")) else None,
                        "crash": "crash" in text, "deaf": "deaf" in text, "numb": any(w in text for w in ("numb", "late", "brief")), "keep": any(w in text for w in ("late", "stay", "brief"))}
    elif method == "thread/compact/start":
        # S19 (assumed order, not seen on real Codex): {} first, then the turn of the compaction with its item and a new
        # token count; compact_refused: an error; compact_failed: the turn fails
        tid = p.get("threadId")
        if tid not in loaded:
            return error(req, -32600, f"thread not loaded: {tid}")
        if mode == "compact_refused":
            return error(req, -32600, "compaction refused")
        reply(req, {})
        if mode == "compact_silent":  # accepted, and no turn ever starts
            return
        turn_id = f"{tid[:8]}-compact"
        turn = {"id": turn_id, "status": "inProgress", "items": []}
        event(tid, {"method": "turn/started", "params": {"threadId": tid, "turn": turn}})
        if mode == "compact_slow":  # runs until turn/interrupt (at most 10 s): the pieces are not compaction output
            running[tid] = {"turn": turn, "left": 5, "text": "", "item": turn_id + "-m", "say": None, "slow_until": time.monotonic() + 10,
                            "crash": False, "deaf": False, "numb": False, "keep": False}
            return
        if mode == "compact_foreign":  # another turn's end and item come first: not this compaction's
            event(tid, {"method": "item/completed", "params": {"threadId": tid, "turnId": "an-older-turn", "item": {"type": "contextCompaction", "id": "c-old"}}})
            event(tid, {"method": "turn/completed", "params": {"threadId": tid, "turn": {"id": "an-older-turn", "status": "failed", "error": {"message": "x", "codexErrorInfo": "other"}}}})
        if mode == "compact_failed":
            event(tid, {"method": "turn/completed", "params": {"threadId": tid, "turn": {**turn, "status": "failed", "error": {"message": "x", "codexErrorInfo": "other"}}}})
            return
        for method in ("item/started", "item/completed"):
            event(tid, {"method": method, "params": {"threadId": tid, "turnId": turn_id, "item": {"type": "contextCompaction", "id": "c-" + turn_id}}})
        usage_event(tid, turn_id, 4000)
        event(tid, {"method": "turn/completed", "params": {"threadId": tid, "turn": {**turn, "status": "completed"}}})
    elif method == "thread/inject_items":
        # S18 L2: raw items added to a loaded thread's history, no turn; FAKE_LOG + ".injects" gets one JSON line of the items
        if p.get("threadId") not in loaded or not isinstance(p.get("items"), list):
            return error(req, -32600, "thread not found")
        if mode == "inject_fail":
            return error(req, -32600, "inject refused")
        if LOG:
            with open(LOG + ".injects", "a") as f:
                f.write(json.dumps(p["items"]) + "\n")
        reply(req, {})
    elif method == "turn/interrupt":
        r = running.get(p.get("threadId"))
        reply(req, {})
        if r and r["turn"]["id"] == p.get("turnId") and r.get("deaf"):
            r.setdefault("end_at", time.monotonic() + 1.5)
        elif r and r["turn"]["id"] == p.get("turnId") and not r.get("numb"):
            r["turn"]["items"] = [i for i in r["turn"]["items"] if i["type"] == "userMessage"]
            end_turn(p["threadId"], "interrupted")
    elif method == "turn/steer":
        tid = p.get("threadId")
        r = running.get(tid)
        if r is None:
            return error(req, -32600, "no active turn to steer")
        if p.get("expectedTurnId") != r["turn"]["id"]:
            return error(req, -32600, f"expected active turn id `{p.get('expectedTurnId')}` but found `{r['turn']['id']}`")
        text = p["input"][0]["text"]
        reply(req, {"turnId": r["turn"]["id"]})
        if "unseen" in text:
            return  # taken, never shown in the turn (Codex may do so)
        k = len(r["turn"]["items"])
        r["turn"]["items"].append({"type": "userMessage", "text": text})
        started = {"method": "item/started", "params": {"threadId": tid, "turnId": r["turn"]["id"], "startedAtMs": 0, "item": {
            "type": "userMessage", "id": f"{r['turn']['id']}-i{k}", "content": [{"type": "text", "text": text}],
            "clientId": p.get("clientUserMessageId")}}}
        if "held" in r:
            send(r.pop("held"))
        if "tardy" in text:
            r["held"] = started  # S36: shown only just before the next steer's item, so after its caller stopped waiting
            return
        send(started)
        # like Codex: the message the steer cut off is never completed; the answer goes on in a new item
        r["item"], r["text"] = f"{r['turn']['id']}-m{k}", ""
        if r["slow_until"] is not None and not r.get("keep"):
            r["slow_until"], r["left"] = None, 2
    elif "id" not in req:
        pass
    else:
        error(req, -32601, f"unknown method {method}")


while True:
    try:
        req = inbox.get(timeout=0.005 if running else None)
    except queue.Empty:
        tick()
        continue
    if req is None:
        os._exit(0)
    handle(req)
    if running:
        tick()
