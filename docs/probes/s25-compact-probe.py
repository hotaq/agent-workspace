#!/usr/bin/env python3
"""S25 probe: what does a typed `/compact` user line do in stream-json mode?

Run once on 2026-12-17 (result: docs/stories/S25-claude-compact.md, F5). Run only with the Engineering Lead's and the owner's permission, and only once: it makes
2 real model requests in ONE Claude process (haiku, low effort, $0.50 cap): one short turn (so there is
something to compact) and the `/compact` line, which summarizes it. Same command line as the app's text
chats (S15 and S24 probe pattern: empty temporary cwd, existing CLI login, no tools, no MCP, no persistence).
It never reads, prints or copies credentials, prompts or answer text. It prints only event types, subtype
names, the key names and the numbers of `compact_boundary.compact_metadata`, the `status` words, the number
and the kind of `result` lines, and the numbers of one `get_context_usage` answer. On macOS a sandbox refuses
writes under HOME.

Questions it answers (S25 story, F3/F4): does `/compact` run at all under these flags; the order of events
(status compacting, compact_boundary, local_command output, result); the numbers (pre_tokens, post_tokens);
whether a `result` closes the compaction; what `get_context_usage` says before and after.
Limit: `--no-session-persistence` (the sandbox forbids writes under HOME), so what the CLI writes to a session
file is NOT seen here; the real-app run reads that in the app's own data folder.
"""
import argparse
import json
import os
import queue
import signal
import subprocess
import tempfile
import threading
import time
import uuid

CORE_ENV = ('HOME', 'USER', 'LOGNAME', 'PATH', 'SHELL', 'TMPDIR', 'LANG', 'LC_ALL', 'LC_CTYPE')
SETTINGS = json.dumps({
    'autoMemoryEnabled': False, 'cleanupPeriodDays': 36500, 'disableClaudeAiConnectors': True,
    'syncClaudeAiPlugins': False, 'syncClaudeAiSkills': False, 'switchModelsOnFlag': False,
    'enabledPlugins': {'cc-plugin-agents-md@builtin': False, 'cc-plugin-plugin-authoring@builtin': False,
                       'cc-plugin-privacy@builtin': False,
                       'cc-plugin-flag-gate@builtin': False,
                       'cc-plugin-flag@builtin': False,
                       'cc-plugin-verbs@builtin': False},
})
MODEL_CALLS_ALLOWED = 2  # hard counter: the turn and the /compact line, nothing else


def sbpl(path):
    return '"' + os.path.abspath(path).replace('\\', '\\\\').replace('"', '\\"') + '"'


def profile_for(cwd):
    home = os.path.expanduser('~')
    allow = ' '.join(f'(subpath {sbpl(p)})' for p in dict.fromkeys((cwd, os.path.realpath(cwd))))
    deny = ' '.join(f'(subpath {sbpl(p)})' for p in dict.fromkeys((home, os.path.realpath(home))))
    return f'(version 1) (allow default) (deny file-write* {deny}) (allow file-write* {allow})'


def numbers_only(d):
    """key names of a dict, and the values that are numbers or short plain words; never text"""
    out = {}
    for k, v in (d or {}).items():
        if isinstance(v, bool) or isinstance(v, (int, float)):
            out[k] = v
        elif isinstance(v, str) and v in ('manual', 'auto', 'success', 'failed'):
            out[k] = v
        else:
            out[k] = '<' + type(v).__name__ + '>'
    return out


def main():
    parser = argparse.ArgumentParser(description='Run only after explicit approval; this makes live model requests.')
    parser.add_argument('--run-with-owner-approval', action='store_true', required=True)
    parser.add_argument('--cli', required=True, help='the pinned CLI binary')
    args = parser.parse_args()
    calls = 0
    with tempfile.TemporaryDirectory(prefix='thoth-s25-') as cwd:
        env = {k: os.environ[k] for k in CORE_ENV if k in os.environ}
        cmd = ['/usr/bin/sandbox-exec', '-p', profile_for(cwd), args.cli, '-p', '--input-format', 'stream-json',
               '--output-format', 'stream-json', '--verbose', '--include-partial-messages',
               '--safe-mode', '--setting-sources', '', '--settings', SETTINGS, '--strict-mcp-config', '--mcp-config',
               '{"mcpServers":{}}', '--tools', '', '--permission-prompts', 'none', '--no-session-persistence',
               '--model', 'haiku', '--effort', 'low', '--max-budget-usd', '0.50']
        proc = subprocess.Popen(cmd, cwd=cwd, env=env, stdin=subprocess.PIPE, stdout=subprocess.PIPE,
                                stderr=subprocess.DEVNULL, text=True, start_new_session=True)
        events = queue.Queue()

        def read():
            for line in proc.stdout:
                try:
                    events.put(json.loads(line))
                except json.JSONDecodeError:
                    events.put({'type': 'bad_json'})
        threading.Thread(target=read, daemon=True).start()

        def send(obj):
            proc.stdin.write(json.dumps(obj) + '\n')
            proc.stdin.flush()

        def user(text):
            nonlocal calls
            calls += 1
            if calls > MODEL_CALLS_ALLOWED:
                raise RuntimeError('call budget used up; stopped')
            send({'type': 'user', 'message': {'role': 'user', 'content': text}, 'parent_tool_use_id': None,
                  'session_id': '', 'uuid': str(uuid.uuid4())})

        def usage(label, rid):
            send({'type': 'control_request', 'request_id': rid, 'request': {'subtype': 'get_context_usage'}})
            deadline = time.monotonic() + 15
            while time.monotonic() < deadline:
                try:
                    e = events.get(timeout=1)
                except queue.Empty:
                    continue
                if e.get('type') == 'control_response':
                    r = e.get('response', {})
                    body = r.get('response') or {}
                    print(label, 'get_context_usage', r.get('subtype'),
                          {k: body.get(k) for k in ('totalTokens', 'maxTokens', 'rawMaxTokens', 'autoCompactThreshold') if k in body})
                    return
            print(label, 'get_context_usage: no answer in 15 s')

        def run_turn(label, text, limit):
            """sends one user line and prints the sequence of event types until its `result` (or the limit)"""
            user(text)
            seq, end = [], time.monotonic() + limit
            while time.monotonic() < end:
                try:
                    e = events.get(timeout=1)
                except queue.Empty:
                    if proc.poll() is not None:
                        break
                    continue
                typ, sub = e.get('type'), e.get('subtype')
                name = typ + (f'/{sub}' if sub else '')
                if typ == 'system' and sub == 'status':
                    name += f"[{e.get('status')} compact_result={e.get('compact_result')}]"
                if typ == 'system' and sub == 'compact_boundary':
                    print(label, 'compact_boundary', numbers_only(e.get('compact_metadata')))
                if typ == 'system' and sub == 'local_command':
                    print(label, 'local_command keys=' + str(sorted(e.keys())), 'chars=' + str(len(str(e.get('content', '')))))
                if typ == 'user':
                    name += f"[replay={e.get('isReplay')} synthetic={e.get('isSynthetic')}]"
                if not seq or seq[-1][0] != name:
                    seq.append([name, 1])
                else:
                    seq[-1][1] += 1
                if typ == 'result':
                    print(label, 'result', 'subtype=' + str(sub), 'is_error=' + str(e.get('is_error')),
                          'num_turns=' + str(e.get('num_turns')), 'result_chars=' + str(len(str(e.get('result', '')))),
                          'modelUsage_keys=' + str(sorted((e.get('modelUsage') or {}).keys())))
                    break
            else:
                print(label, 'no result before the limit')
            print(label, 'sequence=' + ' > '.join(n if c == 1 else f'{n}x{c}' for n, c in seq))

        try:
            send({'type': 'control_request', 'request_id': 'init', 'request': {'subtype': 'initialize'}})
            first = events.get(timeout=20)
            if first.get('type') != 'control_response' or first.get('response', {}).get('subtype') != 'success':
                raise RuntimeError('control initialize failed')
            run_turn('A', 'Reply with the single word OK.', 60)
            usage('A', 'ctx-before')
            run_turn('B', '/compact', 120)
            usage('B', 'ctx-after')
            print('model_calls=' + str(calls))
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGTERM)
            try:
                proc.wait(timeout=3)
            except subprocess.TimeoutExpired:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()


if __name__ == '__main__':
    main()
