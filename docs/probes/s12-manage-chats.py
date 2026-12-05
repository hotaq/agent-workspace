#!/usr/bin/env python3
"""Probe Codex 0.169.0 against a fresh CODEX_HOME and a loopback-only provider.

Run: python3 docs/probes/s12-manage-chats.py
The provider rejects the test turn after Codex saves the user input. No token,
account, original chat, model response, or network service is needed.
"""

from contextlib import contextmanager
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
from queue import Queue
import subprocess
from tempfile import TemporaryDirectory
from threading import Thread
from time import monotonic


class RejectTurn(BaseHTTPRequestHandler):
    def do_POST(self):
        self.rfile.read(int(self.headers["Content-Length"]))
        self.send_error(400, "S12 probe: no model response")

    def log_message(self, *_):
        pass


@contextmanager
def codex(store, cwd, port):
    env = {"PATH": os.environ["PATH"], "CODEX_HOME": str(store)}
    args = ["codex", "app-server", "--listen", "stdio://",
            "-c", "check_for_update_on_startup=false", "-c", 'history.persistence="none"',
            "-c", 'web_search="disabled"', "-c", 'model_provider="probe"', "-c",
            f'model_providers.probe={{name="probe",base_url="http://127.0.0.1:{port}/v1",'
            'request_max_retries=0,stream_max_retries=0}']
    with subprocess.Popen(args, cwd=cwd, env=env, text=True, stdin=subprocess.PIPE,
                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL) as process:
        events = Queue()
        request_id = 0

        def read():
            for line in process.stdout:
                events.put(json.loads(line))
            events.put({"method": "eof"})

        def wait(predicate):
            deadline = monotonic() + 10
            while monotonic() < deadline:
                message = events.get(timeout=max(0, deadline - monotonic()))
                if message.get("method") == "eof":
                    raise RuntimeError("Codex exited")
                if predicate(message):
                    return message
            raise TimeoutError("Codex response timed out")

        def send(message):
            process.stdin.write(json.dumps(message) + "\n")
            process.stdin.flush()

        def request(method, params=None, *, error=None):
            nonlocal request_id
            request_id += 1
            send({"id": request_id, "method": method, "params": params or {}})
            response = wait(lambda m: "method" not in m and m.get("id") == request_id)
            failure = response.get("error", {})
            assert failure.get("code") == error, (method, failure)
            return response.get("result")

        Thread(target=read, daemon=True).start()
        try:
            request("initialize", {"clientInfo": {"name": "s12-probe", "version": "0"}})
            send({"method": "initialized"})
            yield request, wait
        finally:
            if process.poll() is None:
                process.terminate()
                try:
                    process.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    process.kill()
                    process.wait()


def saved_chat(request, wait, cwd):
    thread = request("thread/start", {"cwd": str(cwd), "sandbox": "read-only",
                                       "approvalPolicy": "never", "ephemeral": False})["thread"]
    key = {"threadId": thread["id"]}
    turn = request("turn/start", {**key, "input": [{"type": "text", "text": "S12 throwaway"}]})["turn"]
    ended = wait(lambda m: m.get("method") == "turn/completed" and m["params"]["turn"]["id"] == turn["id"])
    assert ended["params"]["turn"]["status"] == "failed"
    return key


def listed(request, cwd, key, archived=False):
    data = request("thread/list", {"cwd": str(cwd), "archived": archived})["data"]
    return next((row for row in data if row["id"] == key["threadId"]), None)


def main():
    version = subprocess.check_output(["codex", "--version"], text=True).strip()
    assert version == "codex-cli 0.169.0", version
    with TemporaryDirectory(prefix="s12-codex-") as directory, HTTPServer(("127.0.0.1", 0), RejectTurn) as server:
        store, app, folder = (Path(directory).resolve() / name for name in ("store", "app", "folder"))
        for path in (store, app, folder):
            path.mkdir(mode=0o700)
        serving = Thread(target=server.serve_forever, daemon=True)
        serving.start()
        try:
            with codex(store, app, server.server_port) as (request, wait):
                text = saved_chat(request, wait, app)
                assert listed(request, app, text)["name"] is None
                request("thread/name/set", {**text, "name": "Renamed text"})
                assert listed(request, app, text)["name"] == "Renamed text"
                request("thread/archive", text)  # still open on this server
                assert listed(request, app, text) is None
                assert listed(request, app, text, archived=True)["name"] == "Renamed text"
                assert request("thread/read", text)["thread"]["preview"] == "S12 throwaway"
                request("thread/resume", {**text, "cwd": str(app), "sandbox": "read-only", "approvalPolicy": "never"},
                        error=-32600)
                request("thread/unarchive", text)
                assert listed(request, app, text)["name"] == "Renamed text"
                assert listed(request, app, text, archived=True) is None
                request("thread/archive", text)
                with codex(store, folder, server.server_port) as (other, other_wait):
                    work = saved_chat(other, other_wait, folder)
                    request("thread/name/set", {**work, "name": "Renamed folder"})
                    assert listed(request, folder, work)["name"] == "Renamed folder"
                    request("thread/delete", work, error=-32600)  # another server owns the writer
                    other("thread/delete", work)
                    closed = saved_chat(other, other_wait, folder)
                assert listed(request, folder, work) is None
                request("thread/read", work, error=-32600)
                request("thread/delete", closed)  # no server owns the writer now
                assert listed(request, folder, closed) is None
                request("thread/delete", text)  # archived transcript
                assert listed(request, app, text, archived=True) is None
                request("thread/read", text, error=-32600)
        finally:
            server.shutdown()
            serving.join()
    print(f"{version}: listed titles, archived and restored open text, deleted open and closed folder chats")
    print("An archived chat cannot resume. A different server cannot delete a chat with an active writer.")
    print("Temporary store and both app-server processes cleaned up.")


if __name__ == "__main__":
    main()
