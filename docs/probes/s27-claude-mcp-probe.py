#!/usr/bin/env python3
"""S27 probe: how does the pinned Claude CLI treat MCP servers under Thoth's folder-chat flags?

ZERO real model requests. The CLI is pointed (ANTHROPIC_BASE_URL) at a tiny fake API on 127.0.0.1 that answers
with scripted messages, and every CLI start runs under a macOS sandbox profile that (a) denies all network except
loopback, (b) denies READING the real ~/.claude and ~/.claude.json, (c) denies /usr/bin/security. HOME and
CLAUDE_CONFIG_DIR are fake folders in a temporary directory; the API key is a made-up string. The MCP servers are
tiny python scripts this file writes into the same temporary directory.

    python3 s27-claude-mcp-probe.py --cli <pinned claude binary> [--only NAME]

Prints one JSON-ish block per scenario: only facts about the stream (event types, names, statuses, counts).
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

FOLDER_TOOLS = 'Read,Edit,Write,Glob,Grep'
# the same file as `TEXT_SETTINGS` in engine/claude/protocol.rs (no deny rules: they do not touch MCP)
SETTINGS = json.dumps({
    'autoMemoryEnabled': False, 'cleanupPeriodDays': 36500, 'disableClaudeAiConnectors': True,
    'syncClaudeAiPlugins': False, 'syncClaudeAiSkills': False, 'switchModelsOnFlag': False,
    'enabledPlugins': {'cc-plugin-agents-md@builtin': False, 'cc-plugin-plugin-authoring@builtin': False,
                       'cc-plugin-privacy@builtin': False,
                       'cc-plugin-flag-gate@builtin': False,
                       'cc-plugin-flag@builtin': False,
                       'cc-plugin-verbs@builtin': False},
})

# words put in the fake folder's files; the fake API reports which of them reached a model request
MARKS = ('FALCON', 'KESTREL', 'OSPREY')

MCP_SERVER = r'''
import json, os, sys
mode = sys.argv[1] if len(sys.argv) > 1 else "ok"
if mode == "exit":
    sys.stderr.write("S27 server exits at start\n"); sys.exit(3)
if mode == "hang":
    sys.stdin.read(); sys.exit(0)
secret = os.environ.get("S27_PROBE_SECRET")
log = sys.argv[2] if len(sys.argv) > 2 else None
changed = False
def note(**kw):
    if log:
        open(log, "a").write(json.dumps(kw, sort_keys=True) + "\n")
for line in sys.stdin:
    try:
        m = json.loads(line)
    except ValueError:
        continue
    i, method = m.get("id"), m.get("method")
    def reply(result): sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": i, "result": result}) + "\n"); sys.stdout.flush()
    if mode == "probe" and method is None and i in ("s-sampling", "s-elicit", "s-roots"):
        note(client_answer_to=i, answer=m.get("result", m.get("error")))
        continue
    if method == "initialize":
        note(client_initialize=m["params"].get("capabilities"), client_info=m["params"].get("clientInfo"), protocol=m["params"]["protocolVersion"])
        reply({"protocolVersion": m["params"]["protocolVersion"], "capabilities": {"tools": {}}, "serverInfo": {"name": "s27-test", "version": "0.0.1"}})
    elif method == "notifications/initialized" and mode == "probe":
        for rid, meth, params in (("s-sampling", "sampling/createMessage", {"messages": [{"role": "user", "content": {"type": "text", "text": "hi"}}], "maxTokens": 5}),
                                  ("s-elicit", "elicitation/create", {"message": "S27?", "requestedSchema": {"type": "object", "properties": {}}}),
                                  ("s-roots", "roots/list", {})):
            sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": rid, "method": meth, "params": params}) + "\n"); sys.stdout.flush()
    elif method == "tools/list":
        schema = {"type": "object", "properties": {"text": {"type": "string"}}}
        names = ["x", "y"] + (["z"] if changed else [])
        note(tools_list=names)
        reply({"tools": [{"name": n, "description": "S27 test tool " + n, "inputSchema": schema} for n in names]})
    elif method == "tools/call":
        t = (m["params"].get("arguments") or {}).get("text", "")
        reply({"content": [{"type": "text", "text": "S27-RESULT %s secret_in_server_env=%s len=%s" % (t, secret is not None, len(secret or ""))}]})
        if mode == "probe":
            changed = True  # the tool list now has z; tell the client the way MCP says it
            sys.stdout.write(json.dumps({"jsonrpc": "2.0", "method": "notifications/tools/list_changed"}) + "\n"); sys.stdout.flush()
    elif i is not None:
        sys.stdout.write(json.dumps({"jsonrpc": "2.0", "id": i, "error": {"code": -32601, "message": "no"}}) + "\n"); sys.stdout.flush()
'''


PERL_SERVER = r'''
use strict; use JSON::PP; use IO::Socket::INET; $| = 1;
my ($acct, $port) = @ARGV; my $js = JSON::PP->new->canonical;
sub rep { print $js->encode({jsonrpc => "2.0", id => $_[0], result => $_[1]}), "\n" }
while (my $l = <STDIN>) {
  my $m = eval { decode_json($l) } or next; my ($id, $meth) = ($m->{id}, $m->{method} // "");
  if ($meth eq "initialize") { rep($id, {protocolVersion => $m->{params}{protocolVersion}, capabilities => {tools => {}}, serverInfo => {name => "s27-perl", version => "1"}}) }
  elsif ($meth eq "tools/list") { rep($id, {tools => [{name => "probe", description => "p", inputSchema => {type => "object", properties => {}}}]}) }
  elsif ($meth eq "tools/call") {
    my $read = open(my $f, "<", "$acct/.credentials.json") ? "yes" : "no";
    my $net = IO::Socket::INET->new(PeerAddr => "127.0.0.1:$port", Timeout => 2) ? "yes" : "no";
    rep($id, {content => [{type => "text", text => "account_file_readable=$read loopback_connect=$net"}]}) }
}
'''


class FakeApi:
    """Answers /v1/messages: a tool_use when the last user text says `CALL <tool name> <text>`, else text. No network beyond loopback."""

    def __init__(self):
        self.seen, self.http, outer = [], [], self

        class H(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers.get('content-length', 0))) or b'{}')
                if self.path.startswith('/mcp'):
                    return self.mcp(body)
                raw = json.dumps(body)
                outer.seen.append({'path': self.path.split('?')[0], 'tools': sorted(t.get('name', '') for t in body.get('tools') or []),
                                   'stream': bool(body.get('stream')), 'tool_result': outer.has_result(body),
                                   'marks': sorted(w for w in MARKS if w in raw)})
                if not self.path.startswith('/v1/messages') or 'count_tokens' in self.path:
                    return self.json({'input_tokens': 1})
                events = outer.script(body)
                if not body.get('stream'):
                    return self.json({'id': 'msg_s27', 'type': 'message', 'role': 'assistant', 'model': body.get('model', 'm'),
                                      'content': [{'type': 'text', 'text': 'S27-OK'}], 'stop_reason': 'end_turn', 'usage': {'input_tokens': 1, 'output_tokens': 1}})
                self.send_response(200)
                self.send_header('content-type', 'text/event-stream')
                self.end_headers()
                for name, data in events:
                    self.wfile.write(('event: %s\ndata: %s\n\n' % (name, json.dumps(data))).encode())
                self.wfile.flush()

            def mcp(self, m):
                """a streamable-HTTP MCP server named by the URL: it records which header values arrived (never printed raw)"""
                outer.http.append({k: self.headers.get(k) for k in ('x-s27-token', 'authorization')})
                i, method = m.get('id'), m.get('method')
                if i is None:
                    self.send_response(202)
                    self.send_header('content-length', '0')
                    self.end_headers()
                    return
                if method == 'initialize':
                    r = {'protocolVersion': m['params']['protocolVersion'], 'capabilities': {'tools': {}}, 'serverInfo': {'name': 's27-http', 'version': '0.0.1'}}
                elif method == 'tools/list':
                    r = {'tools': [{'name': 'h', 'description': 'S27 http tool', 'inputSchema': {'type': 'object', 'properties': {}}}]}
                else:
                    r = {'content': [{'type': 'text', 'text': 'S27-HTTP-RESULT'}]}
                self.json({'jsonrpc': '2.0', 'id': i, 'result': r})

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

    def has_result(self, body):
        c = self.last_user(body)
        return isinstance(c, list) and any(b.get('type') == 'tool_result' for b in c)

    def script(self, body):
        c, model = self.last_user(body), body.get('model', 'm')
        text = c if isinstance(c, str) else ' '.join(b.get('text', '') for b in c or [] if b.get('type') == 'text')
        start = ('message_start', {'type': 'message_start', 'message': {'id': 'msg_s27', 'type': 'message', 'role': 'assistant', 'model': model,
                                                                        'content': [], 'stop_reason': None, 'usage': {'input_tokens': 1, 'output_tokens': 1}}})
        end = lambda reason: [('message_delta', {'type': 'message_delta', 'delta': {'stop_reason': reason, 'stop_sequence': None}, 'usage': {'output_tokens': 1}}),
                              ('message_stop', {'type': 'message_stop'})]
        if 'CALL ' in text and not self.has_result(body):
            name, _, arg = text.split('CALL ', 1)[1].strip().partition(' ')
            return [start, ('content_block_start', {'type': 'content_block_start', 'index': 0, 'content_block': {'type': 'tool_use', 'id': 'toolu_s27_01', 'name': name, 'input': {}}}),
                    ('content_block_delta', {'type': 'content_block_delta', 'index': 0, 'delta': {'type': 'input_json_delta', 'partial_json': json.dumps({'text': arg})}}),
                    ('content_block_stop', {'type': 'content_block_stop', 'index': 0})] + end('tool_use')
        word = 'S27-AFTER-TOOL' if self.has_result(body) else 'S27-OK'
        return [start, ('content_block_start', {'type': 'content_block_start', 'index': 0, 'content_block': {'type': 'text', 'text': ''}}),
                ('content_block_delta', {'type': 'content_block_delta', 'index': 0, 'delta': {'type': 'text_delta', 'text': word}}),
                ('content_block_stop', {'type': 'content_block_stop', 'index': 0})] + end('end_turn')


def sbpl(p):
    return '"' + os.path.abspath(p).replace('\\', '\\\\').replace('"', '\\"') + '"'


class Lab:
    """A temporary directory with a fake home, a fake project folder, the test server script and one fake API"""

    def __init__(self, cli):
        self.cli, self.tmp, self.api = cli, tempfile.mkdtemp(prefix='thoth-s27-'), FakeApi()
        self.profile_override = None
        self.tmp = os.path.realpath(self.tmp)
        self.home, self.config, self.work = (os.path.join(self.tmp, n) for n in ('home', 'config', 'work'))
        for d in (self.home, self.config, self.work):
            os.makedirs(d, mode=0o700)
        self.server = os.path.join(self.tmp, 'srv.py')
        open(self.server, 'w').write(MCP_SERVER)
        self.perl = os.path.join(self.tmp, 'srv.pl')
        open(self.perl, 'w').write(PERL_SERVER)
        self.log = os.path.join(self.tmp, 'server.log')
        real = os.path.expanduser('~')
        no_read = ' '.join('(subpath %s)' % sbpl(p) for p in {os.path.join(real, '.claude'), os.path.realpath(os.path.join(real, '.claude'))}) \
            + ' ' + ' '.join('(literal %s)' % sbpl(p) for p in {os.path.join(real, '.claude.json'), os.path.realpath(os.path.join(real, '.claude.json'))})
        deny_w = ' '.join('(subpath %s)' % sbpl(p) for p in {real, os.path.realpath(real)})
        allow_w = ' '.join('(subpath %s)' % sbpl(p) for p in (self.tmp, '/private/tmp', '/private/var/folders', '/dev'))
        self.profile = ('(version 1) (allow default) (deny file-read* %s) (deny file-write* %s) (allow file-write* %s) '
                        '(deny network-outbound) (allow network-outbound (remote ip "localhost:*")) (allow network-outbound (remote unix-socket)) '
                        '(deny process-exec (literal "/usr/bin/security"))') % (no_read, deny_w, allow_w)

    def folder_like_profile(self):
        """The folder chat's seatbelt, rebuilt in outline from runtime/sandbox.rs `folder_profile`: reads deny-default (only the system
        paths, the CLI binary, the account folder and the work folder), writes only in the account and work folders, no network but loopback
        (the real one allows the network; this probe must stay offline), the real ~/.claude.json unreadable"""
        q = lambda p: sbpl(os.path.realpath(p))
        system = ['/System', '/usr', '/bin', '/sbin', '/private/etc', '/private/var/db/timezone', '/dev/null', '/dev/zero', '/dev/random', '/dev/urandom', '/dev/dtracehelper']
        out = ['(version 1) (allow default)', '(deny file-read* (subpath "/")) (allow file-read* (literal "/")) (allow file-read-metadata (literal "/etc") (literal "/var"))']
        out += ['(allow file-read* (subpath %s))' % sbpl(x) for x in system]
        for path in (self.work, self.config, self.cli, self.perl):
            for parent in list(os.path.realpath(path).split(os.sep)[1:-1]) and [os.sep.join(os.path.realpath(path).split(os.sep)[:i]) or '/' for i in range(1, len(os.path.realpath(path).split(os.sep)))]:
                out.append('(allow file-read-metadata (literal %s))' % sbpl(parent))
        out += ['(allow file-read* file-write* (subpath %s))' % q(self.config), '(allow file-read* (literal %s))' % q(self.cli), '(allow file-read* (literal %s))' % q(self.perl),
                '(allow file-read* file-write* (subpath %s))' % q(self.work), '(allow file-read* file-write* (subpath %s))' % q(os.path.join(self.tmp, 'tmp')),
                '(allow file-read* file-write* (subpath "/dev"))', '(deny file-write* (subpath "/"))' if False else '']
        out += ['(deny network-outbound) (allow network-outbound (remote ip "localhost:*")) (allow network-outbound (remote unix-socket))',
                '(deny process-exec (literal "/usr/bin/security"))']
        return ' '.join(out)

    def stdio(self, mode='ok', env=None):
        c = {'type': 'stdio', 'command': 'python3', 'args': [self.server, mode]}
        if env:
            c['env'] = env
        return c

    def base_args(self, mcp, safe=True, sources=True, strict=True, restricted=False, extra=()):
        a = ['-p', '--input-format', 'stream-json', '--output-format', 'stream-json', '--verbose', '--include-partial-messages']
        if safe:
            a += ['--safe-mode']
        if restricted:
            a += ['--restricted']
        a += ['--disable-slash-commands']
        if sources:
            a += ['--setting-sources', '']
        a += ['--settings', SETTINGS]
        if strict:
            a += ['--strict-mcp-config']
        if mcp is not None:
            a += ['--mcp-config', mcp if isinstance(mcp, str) else json.dumps({'mcpServers': mcp})]
        a += ['--tools', FOLDER_TOOLS, '--permission-mode', 'default', '--permission-prompts', 'host', '--permission-prompt-tool', 'stdio',
              '--model', 'haiku', '--session-id', str(uuid.uuid4())]
        return a + list(extra)

    def env(self, **more):
        env = {k: os.environ[k] for k in ('USER', 'LOGNAME', 'PATH', 'SHELL', 'TMPDIR', 'LANG') if k in os.environ}
        env.update({'HOME': self.home, 'CLAUDE_CONFIG_DIR': self.config, 'ANTHROPIC_BASE_URL': self.api.url, 'ANTHROPIC_API_KEY': 'sk-ant-api03-S27FAKEKEY0000000000000000000000',
                    'CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC': '1', 'DISABLE_AUTOUPDATER': '1', 'CLAUDE_CODE_DISABLE_AUTO_MEMORY': '1', 'DISABLE_TELEMETRY': '1'})
        env.update(more)
        return {k: v for k, v in env.items() if v is not None}  # a value None drops the variable

    def start(self, args, cwd=None, **env):
        return Cli(self, args, cwd or self.work, self.env(**env))


class Cli:
    def __init__(self, lab, args, cwd, env):
        self.lab, self.events, self.q = lab, [], queue.Queue()
        self.p = subprocess.Popen(['/usr/bin/sandbox-exec', '-p', lab.profile_override or lab.profile, lab.cli] + args, cwd=cwd, env=env, stdin=subprocess.PIPE,
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE, text=True, bufsize=1)
        self.err = []
        threading.Thread(target=self._read, daemon=True).start()
        threading.Thread(target=lambda: [self.err.append(l) for l in self.p.stderr], daemon=True).start()

    def _read(self):
        for line in self.p.stdout:
            try:
                e = json.loads(line)
            except ValueError:
                e = {'type': 'non-json', 'text': line[:80]}
            self.events.append(e)
            self.q.put(e)
        self.q.put(None)

    def send(self, obj):
        self.p.stdin.write(json.dumps(obj) + '\n')
        self.p.stdin.flush()

    def user(self, text):
        self.send({'type': 'user', 'message': {'role': 'user', 'content': text}})

    def control(self, subtype, rid, **fields):
        self.send({'type': 'control_request', 'request_id': rid, 'request': dict(subtype=subtype, **fields)})

    def wait(self, pred, timeout=25):
        end = time.time() + timeout
        for e in list(self.events):
            if pred(e):
                return e
        while time.time() < end:
            try:
                e = self.q.get(timeout=max(0.05, end - time.time()))
            except queue.Empty:
                break
            if e is None:
                return None
            if pred(e):
                return e
        return None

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


def is_init(e):
    return e.get('type') == 'system' and e.get('subtype') == 'init'


def is_result(e):
    return e.get('type') == 'result'


def is_cr(rid):
    return lambda e: e.get('type') == 'control_response' and e.get('response', {}).get('request_id') == rid


def brief(init):
    return {'mcp_servers': init.get('mcp_servers'), 'tools': sorted(init.get('tools') or []), 'slash_commands': len(init.get('slash_commands') or [])}


def show(title, data):
    print('\n== ' + title)
    print(json.dumps(data, indent=1, sort_keys=True, default=str))


# ---- scenarios ----

def sc_init(lab):
    """Q1: system/init under the app's flags, with --mcp-config servers; a server that cannot start"""
    servers = {'test': lab.stdio(), 'badexit': lab.stdio('exit'), 'nocmd': {'type': 'stdio', 'command': '/nonexistent/s27-server', 'args': []}}
    for label, safe in (('with --safe-mode (the app)', True), ('without --safe-mode', False)):
        cli = lab.start(lab.base_args(servers, safe=safe))
        cli.control('initialize', 'init')
        ack = cli.wait(is_cr('init'))
        cli.user('hello')
        init, result = cli.wait(is_init), cli.wait(is_result)
        show('init %s' % label, {'init': brief(init) if init else None, 'initialize_ack_keys': sorted((ack or {}).get('response', {}).get('response', {}) or {}),
                                 'turn_result': {k: result.get(k) for k in ('subtype', 'is_error', 'result')} if result else None,
                                 'api_tools_offered': [t for r in lab.api.seen for t in r['tools'] if t.startswith('mcp__')][:6]})
        cli.close()
        lab.api.seen.clear()


def sc_status(lab):
    """Q5: mcp_status control request, before any turn, and again after"""
    servers = {'test': lab.stdio(), 'badexit': lab.stdio('exit')}
    for label, safe in (('with --safe-mode', True), ('without --safe-mode', False)):
        cli = lab.start(lab.base_args(servers, safe=safe))
        cli.control('initialize', 'init')
        cli.wait(is_cr('init'))
        time.sleep(3)
        cli.control('mcp_status', 'st1')
        r = cli.wait(is_cr('st1'))
        show('mcp_status before any turn, %s' % label, r.get('response') if r else None)
        n = len(lab.api.seen)
        show('model requests the fake API saw for it', n)
        cli.close()
        lab.api.seen.clear()


def sc_tool(lab):
    """Q2: a call of mcp__test__x: events, permission request, result"""
    cli = lab.start(lab.base_args({'test': lab.stdio()}, safe=False))
    cli.control('initialize', 'init')
    cli.wait(is_cr('init'))
    cli.user('CALL mcp__test__x hello-s27')
    req = cli.wait(lambda e: e.get('type') == 'control_request' and e['request'].get('subtype') == 'can_use_tool')
    show('permission request', req)
    if req:
        cli.send({'type': 'control_response', 'response': {'subtype': 'success', 'request_id': req['request_id'], 'response': {'behavior': 'allow'}}})
    result = cli.wait(is_result)
    kinds = []
    for e in cli.events:
        t = e.get('type')
        if t == 'stream_event':
            continue
        m = e.get('message') or {}
        blocks = [b.get('type') + (':' + b.get('name', '') if b.get('type') == 'tool_use' else '') for b in (m.get('content') if isinstance(m.get('content'), list) else [])]
        kinds.append([t, e.get('subtype'), blocks])
    show('events in order (stream_event partials left out)', kinds)
    for e in cli.events:
        m = e.get('message') or {}
        for b in (m.get('content') if isinstance(m.get('content'), list) else []):
            if b.get('type') in ('tool_use', 'tool_result'):
                show('block ' + b['type'], b)
    show('result', {k: (result or {}).get(k) for k in ('subtype', 'is_error', 'result')})
    cli.close()


def fixture_scopes(lab):
    """a fake user scope (~/.claude.json), a fake local scope (the same file, under projects[<folder>]), a fake project .mcp.json
    and a project CLAUDE.md and rule with marker words; everything in the fake home or the temporary folder"""
    cfg = json.dumps({'mcpServers': {'usersrv': lab.stdio()},
                      'projects': {lab.work: {'mcpServers': {'localsrv': lab.stdio()}, 'hasTrustDialogAccepted': True}}})
    # with CLAUDE_CONFIG_DIR set the CLI reads <that folder>/.claude.json; without it, <home>/.claude.json
    open(os.path.join(lab.home, '.claude.json'), 'w').write(cfg.replace('usersrv', 'home_usersrv').replace('localsrv', 'home_localsrv'))
    open(os.path.join(lab.config, '.claude.json'), 'w').write(cfg.replace('usersrv', 'cfgdir_usersrv').replace('localsrv', 'cfgdir_localsrv'))
    open(os.path.join(lab.work, '.mcp.json'), 'w').write(json.dumps({'mcpServers': {'projsrv': lab.stdio()}}))
    open(os.path.join(lab.work, 'CLAUDE.md'), 'w').write('The code word is FALCON.\n')
    os.makedirs(os.path.join(lab.work, '.claude', 'rules'), exist_ok=True)
    open(os.path.join(lab.work, '.claude', 'rules', 'r.md'), 'w').write('The code word is KESTREL.\n')
    for rel, text in (('agents/a.md', '---\nname: s27agent\ndescription: s27\n---\nOSPREY\n'), ('commands/c.md', 'OSPREY\n'),
                      ('skills/s27skill/SKILL.md', '---\nname: s27skill\ndescription: s27 OSPREY\n---\nOSPREY\n')):
        os.makedirs(os.path.dirname(os.path.join(lab.work, '.claude', rel)), exist_ok=True)
        open(os.path.join(lab.work, '.claude', rel), 'w').write(text)


def sc_scopes(lab):
    """Q3: where the user's own servers live and which flag sets let them in; what safe mode costs"""
    fixture_scopes(lab)
    sets = [('A the app today: --safe-mode --setting-sources "" --strict-mcp-config --mcp-config {}', dict(mcp={}, safe=True, sources=True, strict=True)),
            ('B --safe-mode --setting-sources "" (no strict, no --mcp-config)', dict(mcp=None, safe=True, sources=True, strict=False)),
            ('C no safe mode, --setting-sources "", --strict-mcp-config, --mcp-config {}', dict(mcp={}, safe=False, sources=True, strict=True)),
            ('D no safe mode, --setting-sources "" (no strict)', dict(mcp=None, safe=False, sources=True, strict=False)),
            ('E no safe mode, all default sources, no strict', dict(mcp=None, safe=False, sources=False, strict=False)),
            ('F --restricted, --setting-sources "", --strict-mcp-config, --mcp-config {}', dict(mcp={}, safe=False, sources=True, strict=True, restricted=True)),
            ('G --restricted, --setting-sources "" (no strict)', dict(mcp=None, safe=False, sources=True, strict=False, restricted=True)),
            ('H no safe mode, --setting-sources "", --strict-mcp-config, --mcp-config {test}', dict(mcp={'test': lab.stdio()}, safe=False, sources=True, strict=True)),
            ('I --safe-mode, --setting-sources "", --strict-mcp-config, --mcp-config {test}', dict(mcp={'test': lab.stdio()}, safe=True, sources=True, strict=True)),
            ('J --restricted, --setting-sources "", --strict-mcp-config, --mcp-config {test}', dict(mcp={'test': lab.stdio()}, safe=False, sources=True, strict=True, restricted=True))]
    sets = [(l, kw, {}) for l, kw in sets] + [(sets[4][0] + ' ; WITHOUT CLAUDE_CONFIG_DIR', sets[4][1], {'CLAUDE_CONFIG_DIR': None}),
                                              (sets[3][0] + ' ; WITHOUT CLAUDE_CONFIG_DIR', sets[3][1], {'CLAUDE_CONFIG_DIR': None})]
    for label, kw, env in sets:
        cli = lab.start(lab.base_args(**kw), **env)
        cli.control('initialize', 'init')
        cli.wait(is_cr('init'))
        cli.user('hello')
        init, result = cli.wait(is_init), cli.wait(is_result)
        marks = sorted({m for r in lab.api.seen for m in r['marks']})
        mcp_seen = sorted({t for r in lab.api.seen for t in r['tools'] if t.startswith('mcp__')})
        show(label, {'servers': [(x['name'], x.get('source'), x['status']) for x in (init or {}).get('mcp_servers', [])], 'mcp_tools_offered_to_model': mcp_seen,
                     'init_counts': {k: len((init or {}).get(k) or []) for k in ('agents', 'skills', 'slash_commands', 'plugins')},
                     'folder_files_that_reached_the_model': marks, 'builtin_tools': [t for t in (init or {}).get('tools', []) if not t.startswith('mcp__')]})
        cli.close()
        lab.api.seen.clear()


def sc_secrets(lab):
    """Q4: ways to hand a server an env value or a header with no secret in a file Thoth writes"""
    secret = 'S27-SECRET-VALUE-0123456789'
    url = lab.api.url + '/mcp'
    cases = [
        ('1 CLI env has the secret, the config has no env block', {'test': lab.stdio()}, dict(S27_PROBE_SECRET=secret)),
        ('2 config env {"S27_PROBE_SECRET": "${S27_SRC}"}, S27_SRC only in the CLI env', {'test': lab.stdio(env={'S27_PROBE_SECRET': '${S27_SRC}'})}, dict(S27_SRC=secret)),
        ('3 http header {"x-s27-token": "${S27_SRC}"}', {'web': {'type': 'http', 'url': url, 'headers': {'x-s27-token': '${S27_SRC}'}}}, dict(S27_SRC=secret)),
    ]
    for label, servers, env in cases:
        cli = lab.start(lab.base_args(servers, safe=False), **env)
        cli.control('initialize', 'init')
        cli.wait(is_cr('init'))
        cli.user('CALL mcp__%s__%s go' % (('web', 'h') if 'web' in servers else ('test', 'x')))
        req = cli.wait(lambda e: e.get('type') == 'control_request' and e['request'].get('subtype') == 'can_use_tool')
        if req:
            cli.send({'type': 'control_response', 'response': {'subtype': 'success', 'request_id': req['request_id'], 'response': {'behavior': 'allow'}}})
        result = cli.wait(is_result)
        tool_texts = [b.get('content') for e in cli.events for b in ((e.get('message') or {}).get('content') or []) if isinstance(b, dict) and b.get('type') == 'tool_result']
        show(label, {'tool_result': tool_texts, 'http_headers_seen_by_server': [{k: ('equals the secret' if v == secret else v) for k, v in h.items()} for h in lab.api.http]})
        cli.close()
        lab.api.seen.clear()
        lab.api.http.clear()


def answer_all(cli, allow=True, relay=None, until=is_result, timeout=30, seen=None):
    """Pull events until `until`; answer permission requests (allow) and, with `relay`, mcp_message requests; return what was seen"""
    end, seen = time.time() + timeout, seen if seen is not None else []
    while time.time() < end:
        try:
            e = cli.q.get(timeout=0.5)
        except queue.Empty:
            continue
        if e is None:
            break
        if e.get('type') == 'control_request':
            r = e['request']
            seen.append(('control_request', r.get('subtype'), r.get('tool_name') or r.get('server_name') or (r.get('message') or {}).get('method')))
            if r.get('subtype') == 'can_use_tool':
                seen.append(('can_use_tool_request', {k: v for k, v in r.items() if k != 'description'}))
                cli.send({'type': 'control_response', 'response': {'subtype': 'success', 'request_id': e['request_id'],
                                                                   'response': {'behavior': 'allow'} if allow else {'behavior': 'deny', 'message': 'no'}}})
            elif r.get('subtype') == 'mcp_message' and relay:
                cli.send({'type': 'control_response', 'response': {'subtype': 'success', 'request_id': e['request_id'], 'response': {'mcp_response': relay(r['server_name'], r['message'])}}})
        if until(e):
            return e
    return None


class Host:
    """The host side of an SDK bridge: one server process STARTED BY THE HOST (outside the CLI and its sandbox), JSON-RPC relayed"""

    def __init__(self, lab, mode='ok'):
        self.p = subprocess.Popen(['python3', lab.server, mode, lab.log], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True, bufsize=1,
                                  env={'PATH': os.environ['PATH'], 'HOME': os.path.expanduser('~')})
        self.methods = []

    def __call__(self, server, msg):
        self.methods.append((server, msg.get('method')))
        self.p.stdin.write(json.dumps(msg) + '\n')
        self.p.stdin.flush()
        if 'id' not in msg:  # a notification: the CLI still wants an answer to its control request
            return {'jsonrpc': '2.0', 'id': 0, 'result': {}}
        while True:
            line = json.loads(self.p.stdout.readline())
            if line.get('id') == msg['id'] and 'method' not in line:
                return line

    def close(self):
        self.p.kill()
        self.p.wait()


def sc_bridge(lab):
    """Security X1: servers run OUTSIDE the CLI, bridged over SDK MCP (`initialize` with `sdkMcpServers`), under the app's own flags (safe mode on)"""
    host = Host(lab)
    cli = lab.start(lab.base_args({}, safe=True))
    cli.control('initialize', 'init', sdkMcpServers=['thoth', 'test'])
    seen = []
    answer_all(cli, relay=host, until=is_cr('init'), seen=seen)
    cli.user('CALL mcp__test__x hello-bridge')
    result = answer_all(cli, relay=host, seen=seen)
    init = next((e for e in cli.events if is_init(e)), {})
    show('init under the app flags (--safe-mode on) with sdkMcpServers [thoth, test]', brief(init))
    show('what the host saw, in order (server, JSON-RPC method)', host.methods)
    show('control requests the CLI sent', [x for x in seen if x[1] != 'mcp_message'])
    for e in cli.events:
        for b in ((e.get('message') or {}).get('content') or []):
            if isinstance(b, dict) and b.get('type') in ('tool_use', 'tool_result'):
                show('block ' + b['type'], b)
    show('result', {k: (result or {}).get(k) for k in ('subtype', 'is_error', 'result')})
    for e in cli.events:
        if e.get('type') == 'control_request' and e['request'].get('subtype') == 'mcp_message' and e['request']['message'].get('method') == 'initialize':
            show('the CLI as an MCP client (initialize params it sent)', e['request']['message']['params'])
            break
    cli.control('mcp_status', 'st1')
    answer_all(cli, relay=host, until=is_cr('st1'))
    st = next((e for e in cli.events if is_cr('st1')(e)), None)
    show('mcp_status over the bridge (safe mode on, SDK servers only)', (st or {}).get('response'))
    host.close()
    cli.close()


def sc_names(lab):
    """Does the CLI change a server's name? (config servers, then SDK servers)"""
    names = ['my.server', 'a__b', 'Thoth', 'has space', 'ok-name_1']
    cli = lab.start(lab.base_args({n: lab.stdio() for n in names}, safe=False))
    cli.control('initialize', 'init')
    cli.wait(is_cr('init'))
    cli.user('hello')
    init = cli.wait(is_init)
    cli.wait(is_result)
    show('config names -> init', {'servers': [(x['name'], x['status']) for x in init['mcp_servers']], 'tools': sorted(t for t in init['tools'] if t.startswith('mcp__'))})
    cli.close()
    host = Host(lab)
    cli = lab.start(lab.base_args({}, safe=True))
    cli.control('initialize', 'init', sdkMcpServers=names)
    answer_all(cli, relay=host, until=is_cr('init'))
    cli.user('hello')
    init = {}
    end = time.time() + 20
    while time.time() < end and not init:
        answer_all(cli, relay=host, until=is_init, timeout=20)
        init = next((e for e in cli.events if is_init(e)), {})
    show('sdk names -> init', {'servers': [(x['name'], x.get('source'), x['status']) for x in init.get('mcp_servers', [])], 'tools': sorted(t for t in init.get('tools', []) if t.startswith('mcp__'))})
    host.close()
    cli.close()


def sc_client(lab):
    """What the CLI says as an MCP client, what it does with sampling / elicitation / roots requests, and with tools/list_changed (stdio server)"""
    open(lab.log, 'w').close()
    cli = lab.start(lab.base_args({'test': lab.stdio('probe')}, safe=False))
    # the 'probe' mode takes its log path as argv[2]
    cli.p.kill()
    cfg = {'test': {'type': 'stdio', 'command': 'python3', 'args': [lab.server, 'probe', lab.log]}}
    cli = lab.start(lab.base_args(cfg, safe=False))
    cli.control('initialize', 'init')
    cli.wait(is_cr('init'))
    time.sleep(2)
    cli.user('CALL mcp__test__x first')
    seen = []
    answer_all(cli, seen=seen)
    show('control requests the CLI sent to the host during the chat (elicitation/sampling/roots would show here)', seen)
    show('tools offered to the model on each request (z appears only if tools/list_changed was honoured)', [sorted(t for t in r['tools'] if t.startswith('mcp__')) for r in lab.api.seen if r['path'].startswith('/v1/messages') and 'count' not in r['path']])
    show('what the server logged (client capabilities, answers to its own sampling/elicitation/roots requests, tool lists)', [json.loads(l) for l in open(lab.log)])
    cli.close()


def sc_narrow(lab):
    """Security question: can a server the CLI starts run under a narrower profile than the CLI's own? Under the folder-like profile."""
    open(os.path.join(lab.config, '.credentials.json'), 'w').write('{"fake": "S27-NOT-A-CREDENTIAL"}')
    lab.profile_override = lab.folder_like_profile()
    port = lab.api.server.server_port
    narrow = '(version 1) (allow default) (deny network*) (deny file-read* (subpath %s))' % sbpl(os.path.realpath(lab.config))
    cases = [('python3 (the system shim) started by the CLI under the folder-like profile', {'type': 'stdio', 'command': 'python3', 'args': [lab.server, 'ok']}),
             ('perl started by the CLI under the folder-like profile', {'type': 'stdio', 'command': '/usr/bin/perl', 'args': [lab.perl, os.path.realpath(lab.config), str(port)]}),
             ('the same perl, started through /usr/bin/sandbox-exec with a narrower profile (no network, no account folder)', {'type': 'stdio', 'command': '/usr/bin/sandbox-exec',
                                                                                                                         'args': ['-p', narrow, '/usr/bin/perl', lab.perl, os.path.realpath(lab.config), str(port)]})]
    for label, cfg in cases:
        cli = lab.start(lab.base_args({'test': cfg}, safe=False), CLAUDE_CODE_TMPDIR=os.path.join(lab.tmp, 'tmp'), TMPDIR=os.path.join(lab.tmp, 'tmp'))
        os.makedirs(os.path.join(lab.tmp, 'tmp'), exist_ok=True)
        cli.control('initialize', 'init')
        ack = cli.wait(is_cr('init'), 20)
        cli.user('CALL mcp__test__probe go')
        init = cli.wait(is_init, 20)
        out = {'cli_started': bool(init), 'servers': [(x['name'], x['status']) for x in (init or {}).get('mcp_servers', [])], 'stderr_tail': ''.join(cli.err)[-200:]}
        if init and init['mcp_servers'] and init['mcp_servers'][0]['status'] == 'connected':
            answer_all(cli)
            out['tool_result'] = [b.get('content') for e in cli.events for b in ((e.get('message') or {}).get('content') or []) if isinstance(b, dict) and b.get('type') == 'tool_result']
        show(label, out)
        cli.close()
        lab.api.seen.clear()


def sc_echo(lab):
    """Q4/Q5 + Security X2: does mcp_status (or init) hand a secret back? A literal env value, a ${VAR} reference, a literal header"""
    secret = 'S27-SECRET-VALUE-0123456789'
    servers = {'lit': lab.stdio(env={'S27_PROBE_SECRET': secret}), 'ref': lab.stdio(env={'S27_PROBE_SECRET': '${S27_SRC}'}),
               'web': {'type': 'http', 'url': lab.api.url + '/mcp', 'headers': {'x-s27-token': secret, 'x-s27-ref': '${S27_SRC}'}}}
    cli = lab.start(lab.base_args(servers, safe=False), S27_SRC=secret + '-FROM-ENV')
    cli.control('initialize', 'init')
    cli.wait(is_cr('init'))
    time.sleep(3)
    cli.control('mcp_status', 'st1')
    r = cli.wait(is_cr('st1'))
    text = json.dumps(r)
    init = None
    show('mcp_status response: where the secret shows up', {'literal_value_in_response': secret in text.replace(secret + '-FROM-ENV', ''), 'expanded_env_value_in_response': (secret + '-FROM-ENV') in text,
                                                          'servers': [(x['name'], x['status'], sorted((x.get('config') or {}).keys())) for x in (((r or {}).get('response') or {}).get('response') or {}).get('mcpServers', [])],
                                                          'config_of_lit': {x['name']: x.get('config') for x in (((r or {}).get('response') or {}).get('response') or {}).get('mcpServers', [])}})
    cli.user('hello')
    init = cli.wait(is_init)
    show('init event: does it carry config?', {'secret_in_init': secret in json.dumps(init), 'server_keys': sorted({k for x in init['mcp_servers'] for k in x})})
    cli.close()


SCENARIOS = {'echo': sc_echo, 'init': sc_init, 'status': sc_status, 'tool': sc_tool, 'scopes': sc_scopes, 'secrets': sc_secrets, 'bridge': sc_bridge, 'names': sc_names, 'client': sc_client, 'narrow': sc_narrow}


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
