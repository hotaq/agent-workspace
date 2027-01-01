"""Synthetic offline stream fixture; never launches Claude."""
import json
import os
import sys
import time

mode = sys.argv[1]

def emit(value):
    print(json.dumps(value), flush=True)

def init(tools=()):
    emit({
        "type": "system",
        "subtype": "init",
        "session_id": os.environ.get("FAKE_SESSION_ID", "01234567-89ab-cdef-0123-456789abcdef"),
        "model": os.environ.get("FAKE_MODEL", "model-a"),
        "cwd": os.environ["FAKE_CWD"],
        "tools": list(tools),
        "mcp_servers": [],
        "plugins": [],
        "agents": [],
    })

def ctx_answer(msg):
    """The CLI's answer to the app's `get_context_usage` (S25 PR 1b), shaped like Probe P's: FAKE_CTX is a JSON object for the body,
    "none" for no answer at all, "error" for an error answer. The request is counted in FAKE_CTX_LOG (if set), never in FAKE_CTL_LOG."""
    log = os.environ.get("FAKE_CTX_LOG")
    if log:
        with open(log, "a", encoding="utf-8") as f:
            f.write(json.dumps(msg) + "\n")
    time.sleep(float(os.environ.get("FAKE_CTX_DELAY_SECS", "0")))
    mode = os.environ.get("FAKE_CTX", "")
    if mode == "none":
        return
    if mode == "error":
        emit({"type": "control_response", "response": {"request_id": msg.get("request_id"), "subtype": "error", "error": "no"}})
        return
    body = json.loads(mode) if mode else {"totalTokens": 2796, "maxTokens": 1000000, "rawMaxTokens": 1000000, "autoCompactThreshold": 967000}
    emit({"type": "control_response", "response": {"request_id": msg.get("request_id"), "subtype": "success", "response": body}})


def is_ctx(msg):
    return msg.get("type") == "control_request" and msg.get("request", {}).get("subtype") == "get_context_usage"


def append_session(record):
    path = os.environ.get("FAKE_SESSION_FILE")
    if not path:
        return
    os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_APPEND, 0o600)
    with os.fdopen(fd, "a", encoding="utf-8") as f:
        f.write(json.dumps(record) + "\n")
        f.flush()

def compaction(mode):
    """The records of turn 2 for the `compact*` modes, in the order of the real probe of the pinned CLI 2.1.309 (S25 F5):
    status compacting, status compact_result, a second init, compact_boundary, a synthetic user record, its replay, result.
    `compact-auto` is a turn that streams text and is compacted by the CLI itself (trigger auto)"""
    session = os.environ.get("FAKE_SESSION_ID", "01234567-89ab-cdef-0123-456789abcdef")
    def user(**flag):
        emit({"type": "user", "message": {"role": "user", "content": [{"type": "text", "text": "fake summary"}]}, "session_id": session,
              "parent_tool_use_id": None, "uuid": "00000000-0000-4000-8000-000000000000", **flag})
    auto = mode.startswith("compact-auto")
    if auto:
        emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "before"}}})
    emit({"type": "system", "subtype": "status", "status": "compacting", "session_id": session})
    if mode == "compact-hang":
        time.sleep(30)  # a compaction that never ends
        return
    if mode == "compact-stoppable":
        request = json.loads(sys.stdin.readline())  # one that answers a Stop as a turn does (interrupt-ok)
        emit({"type": "control_response", "response": {"request_id": request.get("request_id"), "subtype": "success"}})
        emit({"type": "result", "subtype": "error_during_execution", "is_error": True, "errors": ["discard"]})
        return
    if mode == "compact-noboundary":
        emit({"type": "system", "subtype": "status", "status": None, "compact_result": "success", "session_id": session})
        init()
        emit({"type": "result", "subtype": "success", "is_error": False, "result": "", "num_turns": 0})
        return
    if mode == "compact-failed":
        emit({"type": "system", "subtype": "status", "status": None, "compact_result": "failed", "compact_error": "fake", "session_id": session})
        emit({"type": "result", "subtype": "success", "is_error": True, "result": "", "num_turns": 0})
        return
    if not auto:
        emit({"type": "system", "subtype": "status", "status": None, "compact_result": "success", "session_id": session})
        init()
    meta = {"trigger": "auto" if auto else "manual", "pre_tokens": 2800, "cumulative_dropped_tokens": 2279, "duration_ms": 2507}
    if mode != "compact-nopost":
        meta["post_tokens"] = 521
    emit({"type": "system", "subtype": "compact_boundary", "compact_metadata": meta, "session_id": session})
    if mode != "compact-auto":
        user(isSynthetic=True)
        user(isReplay=True)
    emit({"type": "result", "subtype": "success", "is_error": False, "result": "", "num_turns": 0})

if mode == "saved-session":
    os.umask(0o077)
    init_delay = float(os.environ.get("FAKE_INIT_DELAY_SECS", "0"))
    if init_delay > 0:
        time.sleep(init_delay)
    if not sys.stdin.readline():
        sys.exit(1)
    emit({"type": "control_response", "response": {"request_id": "init", "subtype": "success"}})
    model = os.environ.get("FAKE_MODEL", "claude-haiku-5-5")
    resumed = os.environ.get("FAKE_RESUME") == "1"
    turn = 0
    for raw in sys.stdin:
        msg = json.loads(raw)
        if is_ctx(msg):
            ctx_answer(msg)
            continue
        if msg.get("type") == "control_request":
            # a control request is not a turn; FAKE_CTL_LOG (if set) records the line, FAKE_CTL_ERROR makes the CLI refuse it
            ctl_log = os.environ.get("FAKE_CTL_LOG")
            if ctl_log:
                with open(ctl_log, "a", encoding="utf-8") as f:
                    f.write(raw if raw.endswith("\n") else raw + "\n")
            refused = os.environ.get("FAKE_CTL_ERROR") == "1"
            time.sleep(float(os.environ.get("FAKE_CTL_DELAY_SECS", "0")))
            emit({"type": "control_response", "response": {"request_id": msg.get("request_id"), "subtype": "error" if refused else "success"}})
            continue
        turn += 1
        text = msg.get("message", {}).get("content", "")
        if os.environ.get("FAKE_COMPACT") and (text == "/compact" or (os.environ["FAKE_COMPACT"] == "compact-auto" and turn == 2)):
            if turn == 1:
                init()  # a chat opened again: the first turn of this process is the compaction, its init comes first
            compaction(os.environ["FAKE_COMPACT"])  # the CLI's own words for a bare /compact (S25 F5); any other line is a plain turn
            continue
        ctl_log = os.environ.get("FAKE_CTL_LOG")
        if ctl_log:
            with open(ctl_log, "a", encoding="utf-8") as f:
                f.write("TURN\n")
        ts = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())
        saved_file = os.environ.get("FAKE_SESSION_FILE")
        if resumed and saved_file and not os.path.exists(saved_file):
            # `--resume` of a session the CLI never saved (CLI 2.1.309): an error result with no API call, and nothing written
            emit({"type": "result", "subtype": "error_during_execution", "is_error": True, "errors": ["No conversation found with session ID: " + os.environ.get("FAKE_SESSION_ID", "")]})
            continue
        auth = os.environ.get("FAKE_AUTH_FILE")
        if auth and os.path.exists(auth):
            # a revoked sign-in, in the order the CLI 2.1.309 reports it (owner's machine, 2026-12-14); the text is the CLI's own words, no token.
            # The CLI saves no session file for such a turn (the owner's machine had none), so neither does this
            if turn == 1:
                init()
            for attempt in (1, 2):
                emit({"type": "system", "subtype": "api_retry", "attempt": attempt, "error_status": 401, "error": "authentication_failed"})
            emit({"type": "assistant", "error": "authentication_failed", "message": {"role": "assistant", "content": [{"type": "text", "text": "Failed to authenticate: OAuth token revoked. Please log in again."}]}})
            emit({"type": "result", "subtype": "success", "is_error": True, "result": "Failed to authenticate: OAuth token revoked. Please log in again.", "api_error_status": 401})
            continue
        append_session({"type": "user", "timestamp": ts, "message": {"role": "user", "content": text}})
        append_session({"type": "api-request", "timestamp": ts, "params": {"model": model}})
        if turn == 1:
            init()
        fail = os.environ.get("FAKE_FAIL_FILE")
        if fail and os.path.exists(fail):
            # the message is in the CLI's record, and the turn ends without an answer
            emit({"type": "result", "subtype": "error_during_execution", "is_error": True, "errors": ["x"]})
            continue
        if "<refuse>" in text:
            # S37: a declined message, as the CLI ends that turn
            emit({"type": "result", "subtype": "success", "is_error": True, "stop_reason": "refusal", "result": "x"})
            continue
        reply = f"{'resumed' if resumed else 'new'}:{text}"
        if "<die>" in text:
            # the process ends in the middle of its answer (S26 PR 2: what the stream gate still holds must come out)
            emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": reply.split("<die>")[0]}}})
            sys.exit(1)
        if os.environ.get("FAKE_USAGE"):
            # the model call's own count, the way the CLI streams it: it has no window (S25 PR 1b)
            emit({"type": "stream_event", "event": {"type": "message_start", "message": {"usage": {"input_tokens": 10, "cache_read_input_tokens": 20, "cache_creation_input_tokens": 30}}}})
            emit({"type": "stream_event", "event": {"type": "message_delta", "usage": {"output_tokens": 5}}})
        emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": reply}}})
        hold = os.environ.get("FAKE_HOLD_FILE")
        if hold:
            deadline = time.time() + 10
            while os.path.exists(hold) and time.time() < deadline:
                time.sleep(0.02)
        append_session({
            "type": "assistant",
            "timestamp": ts,
            "message": {"role": "assistant", "model": model, "content": [{"type": "text", "text": reply}]},
        })
        emit({"type": "result", "is_error": False, "result": reply})
    sys.exit(0)

if not sys.stdin.readline():
    sys.exit(1)
emit({"type": "control_response", "response": {"request_id": "init", "subtype": "error" if mode == "control-error" else "success"}})
if mode == "stuck":
    time.sleep(30)
turn = 0
for raw in sys.stdin:
    ask = json.loads(raw)
    if is_ctx(ask):
        if mode == "close-at-context":
            sys.exit(0)
        ctx_answer(ask)
        continue
    if ask.get("type") == "control_request" and ask.get("request_id") == "effort":
        # S23's `apply_flag_settings`: answered `success`, and no turn
        emit({"type": "control_response", "response": {"request_id": "effort", "subtype": "success"}})
        continue
    turn += 1
    if mode == "missing":
        time.sleep(30)
    if mode == "dead" or (mode == "dead-second" and turn == 2):
        sys.exit(1)
    if mode == "early":
        emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "private"}}})
        continue
    if mode.startswith("compact") and turn == 2 and (mode.startswith("compact-auto") or ask.get("message", {}).get("content") == "/compact"):
        compaction(mode)  # only the bare command is a compaction (a line with anything in front of it is a plain turn), or a turn the CLI compacts itself
        continue
    if mode.startswith("interrupt-") and turn == 1:
        init()
        emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": "started"}}})
        request = json.loads(sys.stdin.readline())
        if request.get("type") != "control_request" or request.get("request", {}).get("subtype") != "interrupt":
            sys.exit(2)
        if mode == "interrupt-timeout":
            time.sleep(30)
        else:
            request_id = "wrong" if mode == "interrupt-wrong-id" else request.get("request_id")
            subtype = 42 if mode == "interrupt-malformed" else "error" if mode == "interrupt-rejected" else "success"
            result = {"type": "result", "subtype": "error_during_execution", "is_error": True, "errors": ["discard"]}
            if mode == "interrupt-result-first":
                emit(result)
            emit({"type": "control_response", "response": {"request_id": request_id, "subtype": subtype}})
            if mode == "interrupt-delayed-result":
                time.sleep(5.3)
            if mode == "interrupt-auth-retry":
                # the old turn was hit by a revoked sign-in: its retry line comes after the ack and before its result
                emit({"type": "system", "subtype": "api_retry", "attempt": 1, "error_status": 401, "error": "authentication_failed"})
                time.sleep(0.5)
            if mode == "interrupt-flood":
                for _ in range(4097):
                    emit({"type": "stream_event", "event": {"type": "message_delta"}})
                time.sleep(30)
            if subtype == "success" and mode not in ("interrupt-wrong-id", "interrupt-result-first"):
                emit(result)
        continue
    if mode == "descendant" and turn == 1:
        if os.fork() == 0:
            time.sleep(1)
            with open(os.environ["FAKE_MARKER"], "w", encoding="utf-8") as marker:
                marker.write("alive")
            os._exit(0)
        init(["Bash"])
        time.sleep(30)
    if turn == 1:
        init(["Bash"] if mode == "tools" else [])
    elif mode == "repeat-ok":
        init()
    elif mode == "repeat-bad":
        init(["Bash"])
    emit({"type": "stream_event", "event": {"type": "content_block_delta", "delta": {"type": "text_delta", "text": f"hello-{turn}"}}})
    if mode == "late-init":
        init()
    if mode == "tool-middle":
        emit({"type": "stream_event", "event": {"type": "content_block_start", "content_block": {"type": "tool_use"}}})
    if mode == "stream-delay":
        time.sleep(1)
    emit({"type": "result", "is_error": False, "result": f"hello-{turn}"})
