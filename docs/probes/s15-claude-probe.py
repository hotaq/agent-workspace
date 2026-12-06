#!/usr/bin/env python3
"""S15 probe: isolated cwd, existing CLI login, no user/project settings, tools or MCP.

Run only with the owner's permission. At most six short test prompts, each process
has a $0.50 cap. It never reads, prints or copies credentials. On macOS a sandbox
refuses changes under HOME except the unique, disposable resume project and cwd.
"""
import argparse
import json
import os
import queue
import re
import shutil
import signal
import uuid
import subprocess
import tempfile
import threading
import time

CLAUDE = os.path.expanduser('~/.local/bin/claude')

CORE_ENV = ('HOME', 'USER', 'LOGNAME', 'PATH', 'SHELL', 'TMPDIR', 'LANG', 'LC_ALL', 'LC_CTYPE')


def safe_env():
    return {key: os.environ[key] for key in CORE_ENV if key in os.environ}


def sbpl_string(path):
    path = os.path.abspath(path)
    if any(ord(c) < 32 for c in path):
        raise ValueError('control character in sandbox path')
    return '"' + path.replace('\\', '\\\\').replace('"', '\\"') + '"'


def profile_for(config, config_file, project=None, *, home=None, cwd=None):
    home = home if home is not None else os.path.expanduser('~')
    def rules(kind, path):
        return ' '.join(f'({kind} {sbpl_string(p)})' for p in dict.fromkeys((os.path.abspath(path), os.path.realpath(path))))
    profile = (f'(version 1) (allow default) (deny file-write* {rules("subpath", home)} '
               f'{rules("subpath", config)} {rules("literal", config_file)})')
    for allowed in (project, cwd):
        if allowed is not None:
            profile += f' (allow file-write* {rules("subpath", allowed)})'
    return profile


def parse_args(args=None):
    parser = argparse.ArgumentParser(description='Run only after explicit owner approval; this sends live prompts.')
    parser.add_argument('--run-with-owner-approval', action='store_true', required=True)
    return parser.parse_args(args)


def probe(mode):
    with tempfile.TemporaryDirectory(prefix='thoth-s15-') as cwd:
        config = os.path.expanduser('~/.claude')
        config_file = os.path.expanduser('~/.claude.json')
        profile = profile_for(config, config_file, cwd=cwd)
        env = safe_env()
        args = ['/usr/bin/sandbox-exec', '-p', profile, CLAUDE, '-p', '--input-format', 'stream-json', '--output-format', 'stream-json', '--verbose', '--include-partial-messages', '--safe-mode', '--setting-sources', '', '--strict-mcp-config', '--mcp-config', '{"mcpServers":{}}', '--tools', '', '--permission-prompts', 'none', '--no-session-persistence', '--model', 'haiku', '--effort', 'low', '--max-budget-usd', '0.50']
        proc = subprocess.Popen(args, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True, start_new_session=True)
        events = queue.Queue()
        def read():
            for line in proc.stdout:
                try:
                    events.put(json.loads(line))
                except json.JSONDecodeError:
                    events.put({'type': 'bad_json'})
        threading.Thread(target=read, daemon=True).start()
        def send(obj):
            proc.stdin.write(json.dumps(obj) + '\n'); proc.stdin.flush()
        def user(text):
            send({'type': 'user', 'message': {'role': 'user', 'content': text}, 'parent_tool_use_id': None, 'session_id': ''})
        seen = []
        init_ok = False
        did_action = False
        try:
            send({'type': 'control_request', 'request_id': 'init', 'request': {'subtype': 'initialize'}})
            first = events.get(timeout=20)
            if first.get('type') != 'control_response' or first.get('response', {}).get('subtype') != 'success':
                raise RuntimeError('control initialize failed')
            user('Reply OK.' if mode == 'baseline' else 'Count from 1 to 100, one number per line.')
            end = time.monotonic() + 75
            while time.monotonic() < end:
                try: e = events.get(timeout=1)
                except queue.Empty:
                    if proc.poll() is not None: break
                    continue
                typ = e.get('type'); sub = e.get('subtype'); seen.append(typ)
                if typ == 'system' and sub == 'init':
                    if e.get('tools') != [] or e.get('mcp_servers') != []:
                        raise RuntimeError('tools or MCP enabled; stopped')
                    init_ok = True
                    print(mode, 'tools=0 mcp=0 model=' + str(e.get('model')))
                if typ == 'stream_event' and init_ok and not did_action:
                    if mode == 'interrupt':
                        send({'type': 'control_request', 'request_id': 'stop', 'request': {'subtype': 'interrupt'}}); did_action = True
                    elif mode == 'steer':
                        user('Stop counting. Reply ONLY: STEERED.'); did_action = True
                if typ == 'control_response' and e.get('response', {}).get('request_id') == 'stop':
                    print(mode, 'interrupt_response=' + str(e.get('response', {}).get('subtype')))
                if typ == 'result':
                    print(mode, 'result=' + str(sub), 'error=' + str(e.get('is_error')), 'usage=' + str(bool(e.get('usage'))), 'text=' + repr(str(e.get('result', ''))[:120]))
                    if mode != 'steer' or seen.count('result') >= 2: break
            print(mode, 'stream=' + str('stream_event' in seen), 'action=' + str(did_action), 'result_count=' + str(seen.count('result')))
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGTERM)
            try: proc.wait(timeout=3)
            except subprocess.TimeoutExpired: os.killpg(proc.pid, signal.SIGKILL); proc.wait()


def run_captured(args, cwd, env, timeout=60):
    proc = subprocess.Popen(args, cwd=cwd, env=env, text=True, stdout=subprocess.PIPE,
                            stderr=subprocess.PIPE, start_new_session=True)
    try:
        stdout, _ = proc.communicate(timeout=timeout)
        return proc.returncode, stdout
    finally:
        try:
            os.killpg(proc.pid, signal.SIGTERM)
        except ProcessLookupError:
            pass
        try:
            proc.communicate(timeout=3)
        except subprocess.TimeoutExpired:
            try:
                os.killpg(proc.pid, signal.SIGKILL)
            except ProcessLookupError:
                pass
            proc.communicate()


def resume_probe():
    root = os.path.expanduser('~/.claude')
    session = str(uuid.uuid4())
    with tempfile.TemporaryDirectory(prefix='thoth-s15-resume-') as directory:
        cwd = os.path.realpath(directory)
        project = os.path.join(root, 'projects', re.sub(r'[^a-zA-Z0-9]', '-', cwd))
        if os.path.lexists(project):
            raise RuntimeError('refused: project directory already exists')
        config_file = os.path.expanduser('~/.claude.json')
        profile = profile_for(root, config_file, project, cwd=cwd)
        env = safe_env()
        base = ['/usr/bin/sandbox-exec', '-p', profile, CLAUDE, '-p', '--output-format', 'stream-json', '--verbose', '--safe-mode', '--setting-sources', '', '--strict-mcp-config', '--mcp-config', '{"mcpServers":{}}', '--tools', '', '--permission-prompts', 'none', '--model', 'haiku', '--effort', 'low', '--max-budget-usd', '0.50']
        try:
            for label, args, prompt in [('start', ['--session-id', session], 'Remember the word ZEBRA. Reply OK.'), ('resume', ['--resume', session], 'Which word did I ask you to remember? Reply only the word.')]:
                returncode, stdout = run_captured(base + args + [prompt], cwd, env)
                messages = [json.loads(line) for line in stdout.splitlines()]
                init = next((e for e in messages if e.get('type') == 'system' and e.get('subtype') == 'init'), {})
                result = next((e for e in reversed(messages) if e.get('type') == 'result'), {})
                if not init or init.get('tools') != [] or init.get('mcp_servers') != []:
                    raise RuntimeError('missing init, tools or MCP enabled; stopped')
                print(label, 'exit=' + str(returncode), 'error=' + str(result.get('is_error')), 'text=' + repr(str(result.get('result', ''))[:120]))
                if returncode or result.get('is_error') or (label == 'start' and not os.path.isdir(project)):
                    raise RuntimeError('resume session not safely saved')
        finally:
            if os.path.isdir(project) and not os.path.islink(project):
                shutil.rmtree(project)  # this path did not exist before this probe


if __name__ == '__main__':
    parse_args()
    for name in ('baseline', 'interrupt', 'steer'):
        probe(name)
    resume_probe()
