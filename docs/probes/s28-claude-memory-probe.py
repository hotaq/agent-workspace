#!/usr/bin/env python3
"""S28 PR 2 probe: a TEXT-ONLY Claude chat (`--tools ""`, empty MCP config) that serves the in-app SDK server `thoth` with the three memory tools.

ZERO real model requests. The CLI is pointed (ANTHROPIC_BASE_URL) at a tiny fake API on 127.0.0.1 that answers with scripted messages, and
every CLI start runs under a macOS sandbox profile that denies all network except loopback, denies READING the real ~/.claude and
~/.claude.json, and denies /usr/bin/security. HOME and CLAUDE_CONFIG_DIR are fake folders in a temporary directory.

    python3 s28-claude-memory-probe.py --cli <claude binary> [--only init|prompt|noprompt|deny|order]

Questions it answers (the app's text flags, plus the sdk server `thoth` with `memory_read`, `memory_search`, `memory_save`):
  init      what do `tools` and `mcp_servers` of system/init hold, with the server and with none?
  prompt    with `--permission-prompt-tool stdio`: the event order of one call (can_use_tool, mcp_message, user/tool_result)
  noprompt  with today's `--permission-prompts none` and no prompt tool: does the call reach the host at all?
  deny      a call that the host denies: what the model and the stream see
  order     tool_use in the same assistant message as text; the shape of the records the decoder must take
Prints only facts about the stream (event types, names, statuses, counts).
"""
import argparse
import http.server
import json
import os
import queue
import subprocess
import tempfile
import threading
import time
import uuid

SETTINGS = json.dumps({
    'autoMemoryEnabled': False, 'cleanupPeriodDays': 36500, 'disableClaudeAiConnectors': True,
    'syncClaudeAiPlugins': False, 'syncClaudeAiSkills': False, 'switchModelsOnFlag': False,
    'enabledPlugins': {'cc-plugin-agents-md@builtin': False, 'cc-plugin-plugin-authoring@builtin': False,
                       'cc-plugin-privacy@builtin': False,
                       'cc-plugin-flag-gate@builtin': False,
                       'cc-plugin-flag@builtin': False,
                       'cc-plugin-verbs@builtin': False},
})
TOOLS = ('memory_read', 'memory_search', 'memory_save')
SCHEMAS = {
    'memory_read': {'type': 'object', 'properties': {'ref': {'type': 'string'}}, 'required': ['ref'], 'additionalProperties': False},
    'memory_search': {'type': 'object', 'properties': {'query': {'type': 'string', 'maxLength': 100}}, 'required': ['query'], 'additionalProperties': False},
    'memory_save': {'type': 'object', 'properties': {'text': {'type': 'string', 'maxLength': 500}, 'all_chats': {'type': 'boolean'}}, 'required': ['text'], 'additionalProperties': False},
}


class FakeApi:
    """/v1/messages: a tool_use when the last user text says `CALL <tool> <json>`, else text"""

    def __init__(self):
        self.seen, outer = [], self

        class H(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers.get('content-length', 0))) or b'{}')
                outer.seen.append({'tools': sorted(t.get('name', '') for t in body.get('tools') or []), 'tool_result': outer.result_of(body)})
                if not self.path.startswith('/v1/messages') or 'count_tokens' in self.path:
                    return self.json({'input_tokens': 1})
                if not body.get('stream'):
                    return self.json({'id': 'm', 'type': 'message', 'role': 'assistant', 'model': body.get('model', 'm'), 'content': [{'type': 'text', 'text': 'S28-OK'}],
                                      'stop_reason': 'end_turn', 'usage': {'input_tokens': 1, 'output_tokens': 1}})
                self.send_response(200)
                self.send_header('content-type', 'text/event-stream')
                self.end_headers()
                for name, data in outer.script(body):
                    self.wfile.write(('event: %s\ndata: %s\n\n' % (name, json.dumps(data))).encode())
                self.wfile.flush()

            def json(self, obj):
                data = json.dumps(obj).encode()
                self.send_response(200)
                self.send_header('content-type', 'application/json')
                self.send_header('content-length', str(len(data)))
                self.end_headers()
                self.wfile.write(data)

        self.server = http.server.ThreadingHTTPServer(('127.0.0.1', 0), H)
        self.url = 'http://127.0.0.1:%d' % self.server.server_port
        threading.Thread(target=self.server.serve_forever, daemon=True).start()

    @staticmethod
    def last_user(body):
        for m in reversed(body.get('messages') or []):
            if m.get('role') == 'user':
                return m.get('content')
        return None

    def result_of(self, body):
        c = self.last_user(body)
        if isinstance(c, list):
            for b in c:
                if b.get('type') == 'tool_result':
                    inner = b.get('content')
                    return (inner if isinstance(inner, str) else ' '.join(x.get('text', '') for x in inner or []))[:60]
        return None

    def script(self, body):
        c, model = self.last_user(body), body.get('model', 'm')
        text = c if isinstance(c, str) else ' '.join(b.get('text', '') for b in c or [] if b.get('type') == 'text')
        done = self.result_of(body) is not None
        start = ('message_start', {'type': 'message_start', 'message': {'id': 'msg_s28', 'type': 'message', 'role': 'assistant', 'model': model, 'content': [],
                                                                        'stop_reason': None, 'usage': {'input_tokens': 1, 'output_tokens': 1}}})
        end = lambda r: [('message_delta', {'type': 'message_delta', 'delta': {'stop_reason': r, 'stop_sequence': None}, 'usage': {'output_tokens': 1}}), ('message_stop', {'type': 'message_stop'})]
        text_block = lambda i, w: [('content_block_start', {'type': 'content_block_start', 'index': i, 'content_block': {'type': 'text', 'text': ''}}),
                                   ('content_block_delta', {'type': 'content_block_delta', 'index': i, 'delta': {'type': 'text_delta', 'text': w}}),
                                   ('content_block_stop', {'type': 'content_block_stop', 'index': i})]
        if 'CALL ' in text and not done:
            name, _, arg = text.split('CALL ', 1)[1].strip().partition(' ')
            with_text = name.startswith('+')
            name = name.lstrip('+')
            i = 1 if with_text else 0
            return [start] + (text_block(0, 'S28-BEFORE') if with_text else []) + [
                ('content_block_start', {'type': 'content_block_start', 'index': i, 'content_block': {'type': 'tool_use', 'id': 'toolu_s28_01', 'name': name, 'input': {}}}),
                ('content_block_delta', {'type': 'content_block_delta', 'index': i, 'delta': {'type': 'input_json_delta', 'partial_json': arg or '{}'}}),
                ('content_block_stop', {'type': 'content_block_stop', 'index': i})] + end('tool_use')
        return [start] + text_block(0, 'S28-AFTER-TOOL' if done else 'S28-OK') + end('end_turn')


def sbpl(p):
    return '"' + os.path.abspath(p).replace('\\', '\\\\').replace('"', '\\"') + '"'


class Lab:
    def __init__(self, cli):
        self.cli, self.api = cli, FakeApi()
        self.tmp = os.path.realpath(tempfile.mkdtemp(prefix='thoth-s28c-'))
        self.home, self.config, self.work = (os.path.join(self.tmp, n) for n in ('home', 'config', 'work'))
        for d in (self.home, self.config, self.work):
            os.makedirs(d, mode=0o700)
        real = os.path.expanduser('~')
        no_read = ' '.join('(subpath %s)' % sbpl(p) for p in {os.path.join(real, '.claude'), os.path.realpath(os.path.join(real, '.claude'))}) \
            + ' ' + ' '.join('(literal %s)' % sbpl(p) for p in {os.path.join(real, '.claude.json'), os.path.realpath(os.path.join(real, '.claude.json'))})
        deny_w = ' '.join('(subpath %s)' % sbpl(p) for p in {real, os.path.realpath(real)})
        allow_w = ' '.join('(subpath %s)' % sbpl(p) for p in (self.tmp, '/private/tmp', '/private/var/folders', '/dev'))
        self.profile = ('(version 1) (allow default) (deny file-read* %s) (deny file-write* %s) (allow file-write* %s) '
                        '(deny network-outbound) (allow network-outbound (remote ip "localhost:*")) (allow network-outbound (remote unix-socket)) '
                        '(deny process-exec (literal "/usr/bin/security"))') % (no_read, deny_w, allow_w)

    def args(self, prompt_tool):
        """the text-only flags of `text_args` (protocol.rs), and for `prompt_tool` the folder chat's permission flags"""
        a = ['-p', '--input-format', 'stream-json', '--output-format', 'stream-json', '--verbose', '--include-partial-messages', '--safe-mode', '--disable-slash-commands',
             '--setting-sources', '', '--settings', SETTINGS, '--strict-mcp-config', '--mcp-config', '{"mcpServers":{}}', '--tools', '']
        a += ['--permission-mode', 'default', '--permission-prompts', 'host', '--permission-prompt-tool', 'stdio'] if prompt_tool else ['--permission-prompts', 'none']
        return a + ['--model', 'haiku', '--session-id', str(uuid.uuid4())]

    def env(self):
        env = {k: os.environ[k] for k in ('USER', 'LOGNAME', 'PATH', 'SHELL', 'TMPDIR', 'LANG') if k in os.environ}
        env.update({'HOME': self.home, 'CLAUDE_CONFIG_DIR': self.config, 'ANTHROPIC_BASE_URL': self.api.url, 'ANTHROPIC_API_KEY': 'sk-ant-api03-S28FAKEKEY0000000000000000000000',
                    'CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC': '1', 'DISABLE_AUTOUPDATER': '1', 'CLAUDE_CODE_DISABLE_AUTO_MEMORY': '1', 'DISABLE_TELEMETRY': '1'})
        return env


class Cli:
    def __init__(self, lab, args):
        self.events, self.q = [], queue.Queue()
        self.p = subprocess.Popen(['/usr/bin/sandbox-exec', '-p', lab.profile, lab.cli] + args, cwd=lab.work, env=lab.env(), stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, bufsize=1)
        threading.Thread(target=self._read, daemon=True).start()
        threading.Thread(target=lambda: [None for _ in self.p.stderr], daemon=True).start()

    def _read(self):
        for line in self.p.stdout:
            try:
                e = json.loads(line)
            except ValueError:
                e = {'type': 'non-json'}
            self.events.append(e)
            self.q.put(e)
        self.q.put(None)

    def send(self, obj):
        self.p.stdin.write(json.dumps(obj) + '\n')
        self.p.stdin.flush()

    def close(self):
        try:
            self.p.stdin.close()
        except OSError:
            pass
        try:
            self.p.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self.p.kill()
            self.p.wait()


def server_reply(msg, calls):
    """the host's side of `thoth`: the handshake, the three tools, and a canned result for a call"""
    m, i = msg.get('method'), msg.get('id')
    if m == 'initialize':
        r = {'protocolVersion': msg['params']['protocolVersion'], 'capabilities': {'tools': {}}, 'serverInfo': {'name': 'thoth', 'version': '0'}}
    elif m == 'tools/list':
        r = {'tools': [{'name': n, 'description': 'S28 ' + n, 'inputSchema': SCHEMAS[n]} for n in TOOLS]}
    elif m == 'tools/call':
        calls.append((msg['params']['name'], msg['params'].get('arguments')))
        r = {'content': [{'type': 'text', 'text': '{"saved":true,"ref":"f0123abcd"}'}], 'isError': False}
    else:
        return {'jsonrpc': '2.0', 'id': 0, 'result': {}}
    return {'jsonrpc': '2.0', 'id': i, 'result': r}


def drive(cli, text, servers=('thoth',), allow=True, timeout=30):
    """initialize, one user turn, answer everything until the result; returns what the host saw in order"""
    seen, calls = [], []
    if servers:
        cli.send({'type': 'control_request', 'request_id': 'init', 'request': {'subtype': 'initialize', 'sdkMcpServers': list(servers)}})
    else:
        cli.send({'type': 'control_request', 'request_id': 'init', 'request': {'subtype': 'initialize'}})
    cli.send({'type': 'user', 'message': {'role': 'user', 'content': text}})
    end = time.time() + timeout
    while time.time() < end:
        try:
            e = cli.q.get(timeout=0.5)
        except queue.Empty:
            continue
        if e is None:
            break
        if e.get('type') == 'control_request':
            r = e['request']
            seen.append((r.get('subtype'), r.get('tool_name') or r.get('server_name'), (r.get('message') or {}).get('method')))
            if r.get('subtype') == 'can_use_tool':
                seen.append(('can_use_tool', {k: v for k, v in r.items() if k not in ('description', 'permission_suggestions')}, bool(r.get('permission_suggestions'))))
                cli.send({'type': 'control_response', 'response': {'subtype': 'success', 'request_id': e['request_id'],
                                                                   'response': {'behavior': 'allow'} if allow else {'behavior': 'deny', 'message': 'S28 no'}}})
            elif r.get('subtype') == 'mcp_message':
                cli.send({'type': 'control_response', 'response': {'subtype': 'success', 'request_id': e['request_id'], 'response': {'mcp_response': server_reply(r['message'], calls)}}})
        if e.get('type') == 'result':
            break
    return seen, calls


def show(title, data):
    print('\n== ' + title)
    print(json.dumps(data, indent=1, sort_keys=True, default=str))


def shape(cli):
    """each stream event reduced to its kind (and block kinds), for the order"""
    out = []
    for e in cli.events:
        t = e.get('type')
        if t == 'stream_event':
            continue
        if t in ('assistant', 'user'):
            blocks = [b.get('type') + (':' + b.get('name', '') if b.get('type') == 'tool_use' else '') for b in (e.get('message') or {}).get('content') or [] if isinstance(b, dict)]
            out.append('%s%s%s' % (t, blocks, ' parent=%s' % e['parent_tool_use_id'] if e.get('parent_tool_use_id') else ''))
        elif t == 'system':
            out.append('system/%s' % e.get('subtype'))
        else:
            out.append(t)
    return out


def init_of(cli):
    i = next((e for e in cli.events if e.get('type') == 'system' and e.get('subtype') == 'init'), {})
    return {'tools': sorted(i.get('tools') or []), 'mcp_servers': i.get('mcp_servers'), 'permissionMode': i.get('permissionMode'), 'slash_commands': i.get('slash_commands'),
            'skills': i.get('skills'), 'agents': i.get('agents'), 'plugins': i.get('plugins')}


def sc_init(lab):
    for prompt in (True, False):
        for servers in (('thoth',), ()):
            cli = Cli(lab, lab.args(prompt))
            drive(cli, 'hello', servers)
            show('init: prompt tool %s, sdk servers %s' % (prompt, list(servers)), init_of(cli))
            cli.close()


def sc_prompt(lab):
    cli = Cli(lab, lab.args(True))
    seen, calls = drive(cli, 'CALL mcp__thoth__memory_save {"text":"S28 likes tea"}')
    show('prompt: init', init_of(cli))
    show('prompt: what the host was asked, in order', seen)
    show('prompt: what the server was called with', calls)
    show('prompt: stream order', shape(cli))
    for e in cli.events:
        if e.get('type') == 'user':
            show('prompt: the user record of the result (keys, content)', {'keys': sorted(e), 'content': (e.get('message') or {}).get('content')})
    show('prompt: model requests (tools offered, tool_result text)', lab.api.seen)
    cli.close()


def sc_noprompt(lab):
    cli = Cli(lab, lab.args(False))
    seen, calls = drive(cli, 'CALL mcp__thoth__memory_save {"text":"S28 likes tea"}')
    show('noprompt: init', init_of(cli))
    show('noprompt: asked', seen)
    show('noprompt: server calls', calls)
    show('noprompt: stream order', shape(cli))
    for e in cli.events:
        if e.get('type') == 'user':
            show('noprompt: user record', (e.get('message') or {}).get('content'))
    cli.close()


def sc_deny(lab):
    cli = Cli(lab, lab.args(True))
    seen, calls = drive(cli, 'CALL mcp__thoth__memory_save {"text":"S28 likes tea"}', allow=False)
    show('deny: asked', seen)
    show('deny: server calls (must be none)', calls)
    show('deny: stream order', shape(cli))
    for e in cli.events:
        if e.get('type') == 'user':
            show('deny: user record', (e.get('message') or {}).get('content'))
    cli.close()


def sc_order(lab):
    lab.api.seen.clear()
    cli = Cli(lab, lab.args(True))
    seen, calls = drive(cli, 'CALL +mcp__thoth__memory_read {"ref":"f0123abcd"}')
    show('order: stream (text before the tool_use in one message)', shape(cli))
    for e in cli.events:
        if e.get('type') == 'assistant':
            show('order: assistant record content', (e.get('message') or {}).get('content'))
    show('order: calls', calls)
    cli.close()


SCENARIOS = {'init': sc_init, 'prompt': sc_prompt, 'noprompt': sc_noprompt, 'deny': sc_deny, 'order': sc_order}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('--cli', required=True)
    ap.add_argument('--only')
    args = ap.parse_args()
    lab = Lab(args.cli)
    try:
        for name, fn in SCENARIOS.items():
            if args.only in (None, name):
                fn(lab)
    finally:
        import shutil
        shutil.rmtree(lab.tmp, ignore_errors=True)


if __name__ == '__main__':
    main()
