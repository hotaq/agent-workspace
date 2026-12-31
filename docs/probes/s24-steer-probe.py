#!/usr/bin/env python3
"""S24 probe: does a `priority:"next"` user line fold into a running text-only turn?

Run only with the owner's permission, and only once: it sends two short live prompts in ONE
Claude process (haiku, low effort, $0.50 cap). Same command line as the app's text chats
(S15 probe pattern: empty temporary cwd, existing CLI login, no tools, no MCP, no persistence),
plus `--replay-user-messages`. It never reads, prints or copies credentials, prompts or answer
text: it prints only event types, uuid labels, the capability names, the number of `result`
lines and whether each result contains the word DONE. On macOS a sandbox refuses writes under HOME.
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


def sbpl(path):
    return '"' + os.path.abspath(path).replace('\\', '\\\\').replace('"', '\\"') + '"'


def profile_for(cwd):
    home = os.path.expanduser('~')
    allow = ' '.join(f'(subpath {sbpl(p)})' for p in dict.fromkeys((cwd, os.path.realpath(cwd))))
    deny = ' '.join(f'(subpath {sbpl(p)})' for p in dict.fromkeys((home, os.path.realpath(home))))
    return f'(version 1) (allow default) (deny file-write* {deny}) (allow file-write* {allow})'


def main():
    parser = argparse.ArgumentParser(description='Run only after explicit owner approval; this sends live prompts.')
    parser.add_argument('--run-with-owner-approval', action='store_true', required=True)
    parser.add_argument('--cli', required=True, help='the pinned CLI binary')
    args = parser.parse_args()
    u1, u2 = str(uuid.uuid4()), str(uuid.uuid4())
    labels = {u1: 'u1', u2: 'u2'}
    with tempfile.TemporaryDirectory(prefix='thoth-s24-') as cwd:
        env = {k: os.environ[k] for k in CORE_ENV if k in os.environ}
        cmd = ['/usr/bin/sandbox-exec', '-p', profile_for(cwd), args.cli, '-p', '--input-format', 'stream-json',
               '--output-format', 'stream-json', '--verbose', '--include-partial-messages', '--replay-user-messages',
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

        def user(text, uid, priority=None):
            line = {'type': 'user', 'message': {'role': 'user', 'content': text}, 'parent_tool_use_id': None,
                    'session_id': '', 'uuid': uid}
            if priority:
                line['priority'] = priority
            send(line)

        seq, results, sent_b = [], [], False
        try:
            send({'type': 'control_request', 'request_id': 'init', 'request': {'subtype': 'initialize'}})
            first = events.get(timeout=20)
            if first.get('type') != 'control_response' or first.get('response', {}).get('subtype') != 'success':
                raise RuntimeError('control initialize failed')
            user('Count from 1 to 40, one number per line, then stop.', u1)
            end = time.monotonic() + 80
            after_first_result = None
            while time.monotonic() < end:
                if after_first_result and time.monotonic() > after_first_result + 25:
                    break  # a second result would have come by now
                try:
                    e = events.get(timeout=1)
                except queue.Empty:
                    if proc.poll() is not None:
                        break
                    continue
                typ, sub = e.get('type'), e.get('subtype')
                name = typ + (f'/{sub}' if sub else '')
                if typ == 'user':
                    name += f"[{labels.get(e.get('uuid'), '?')} replay={e.get('isReplay')}]"
                if typ in ('command_lifecycle',) or sub == 'command_lifecycle':
                    name += f"[{labels.get(e.get('uuid'), '?')} {e.get('state') or e.get('status')}]"
                if typ == 'system' and sub == 'init':
                    if e.get('tools') != [] or e.get('mcp_servers') != []:
                        raise RuntimeError('tools or MCP enabled; stopped')
                    print('capabilities=' + str(sorted(e.get('capabilities') or [])), 'model=' + str(e.get('model')))
                if not seq or seq[-1][0] != name:
                    seq.append([name, 1])
                else:
                    seq[-1][1] += 1
                if (not sent_b and typ == 'stream_event'
                        and (e.get('event') or {}).get('delta', {}).get('type') == 'text_delta'):
                    user('After the numbers, add the word DONE.', u2, 'next')
                    sent_b = True
                    seq.append(['<sent B u2 priority=next>', 1])
                if typ == 'result':
                    results.append(e)
                    print('result', len(results), 'subtype=' + str(sub), 'is_error=' + str(e.get('is_error')),
                          'has_DONE=' + str('DONE' in str(e.get('result', ''))),
                          'has_40=' + str('40' in str(e.get('result', ''))))
                    if after_first_result is None:
                        after_first_result = time.monotonic()
            print('sent_b=' + str(sent_b), 'result_count=' + str(len(results)))
            print('sequence=' + ' > '.join(n if c == 1 else f'{n}x{c}' for n, c in seq))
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
