#!/usr/bin/env python3
"""S37 probe for the CLI bump: the lines a text chat reads that changed between CLI 2.1.309 and 2.1.358.

ZERO real model requests: the S27 probe's lab (fake HOME, fake config folder, loopback-only sandbox, made-up key), the
app's `TEXT_SETTINGS` as written in engine/claude/protocol.rs, and a fake API. Run it once with each CLI:

    python3 -I docs/probes/s37-cli-bump-probe.py --cli <claude binary> [--model claude-opus-5-5]

Prints facts only: the init line's lists, record types and keys, model ids, event names.
"""
import argparse
import http.server
import importlib.util
import json
import os
import re
import shutil
import threading
import time
import uuid

here = os.path.dirname(os.path.abspath(__file__))
spec = importlib.util.spec_from_file_location('s27', os.path.join(here, 's27-claude-mcp-probe.py'))
s27 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(s27)

PROTOCOL = os.path.join(here, '..', '..', 'src-tauri', 'src', 'engine', 'claude', 'protocol.rs')
SETTINGS = re.search(r'const TEXT_SETTINGS: &str = r#"(.*?)"#;', open(PROTOCOL).read(), re.S).group(1)


class Api:
    """One text block per request; `used` is the input size it reports, `refuse` a safeguard category for marked messages"""

    def __init__(self):
        self.seen, self.turns, self.used, self.refuse, outer = [], [], 1000, None, self

        class H(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_GET(self):
                self.send_response(404)
                self.send_header('content-length', '0')
                self.end_headers()

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers.get('content-length', 0))) or b'{}')
                if not self.path.startswith('/v1/messages') or 'count_tokens' in self.path:
                    return self.json({'input_tokens': outer.used})
                model = body.get('model', '?')
                # On for the whole refused turn, so that a retry by the CLI is refused too
                refused = outer.refuse
                outer.turns.append([m for m in ('S37-OLD-TALK', 'S37-NEW-TALK') if m in json.dumps(body.get('messages'))])
                outer.seen.append({'model': model, 'max_tokens': body.get('max_tokens'), 'refused': bool(refused)})
                stop = {'stop_reason': 'refusal', 'stop_details': {'type': 'refusal', 'category': outer.refuse, 'explanation': 'x'}} if refused else {'stop_reason': 'end_turn'}
                usage = {'input_tokens': outer.used, 'output_tokens': 5, 'cache_read_input_tokens': 0, 'cache_creation_input_tokens': 0}
                text = '' if refused else '<summary>S37-SUMMARY</summary>'
                if not body.get('stream'):
                    return self.json(dict({'id': 'msg_s37', 'type': 'message', 'role': 'assistant', 'model': model,
                                           'content': [{'type': 'text', 'text': text}] if text else [], 'usage': usage}, **stop))
                self.send_response(200)
                self.send_header('content-type', 'text/event-stream')
                self.end_headers()
                blocks = [('content_block_start', {'index': 0, 'content_block': {'type': 'text', 'text': ''}}),
                          ('content_block_delta', {'index': 0, 'delta': {'type': 'text_delta', 'text': text}}),
                          ('content_block_stop', {'index': 0})] if text else []
                for name, data in ([('message_start', {'message': {'id': 'msg_s37_%d' % len(outer.seen), 'type': 'message', 'role': 'assistant', 'model': model,
                                                                    'content': [], 'stop_reason': None, 'usage': usage}})] + blocks
                                   + [('message_delta', {'delta': stop, 'usage': {'output_tokens': 5}}), ('message_stop', {})]):
                    self.wfile.write(('event: %s\ndata: %s\n\n' % (name, json.dumps(dict(data, type=name)))).encode())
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


s27.FakeApi = Api


class Chat:
    def __init__(self, lab, model):
        self.lab = lab
        # `text_args` and the env of the app (runtime/mod.rs)
        args = ['-p', '--input-format', 'stream-json', '--output-format', 'stream-json', '--verbose', '--include-partial-messages', '--safe-mode',
                '--setting-sources', '', '--settings', SETTINGS, '--strict-mcp-config', '--mcp-config', '{"mcpServers":{}}', '--tools', '',
                '--permission-prompts', 'none', '--model', model, '--session-id', str(uuid.uuid4())]
        self.cli = lab.start(args, CLAUDE_AGENT_SDK_DISABLE_BUILTIN_AGENTS='1', CLAUDE_CODE_DISABLE_REFUSAL_FALLBACK='1', DISABLE_TELEMETRY=None)

    def turn(self, label, text):
        start, seen = len(self.cli.events), len(self.lab.api.seen)
        self.cli.user(text)
        end = time.time() + 30
        while time.time() < end and not any(s27.is_result(e) for e in self.cli.events[start:]):
            time.sleep(0.05)
        time.sleep(0.3)
        lines = []
        for e in self.cli.events[start:]:
            kind = e.get('type')
            if kind == 'stream_event':
                if e['event']['type'] == 'message_start':
                    lines.append(('message_start', e['event']['message'].get('model')))
                continue
            if kind == 'system' and e.get('subtype') == 'init':
                lines.append(('init', {k: e.get(k) for k in ('model', 'tools', 'mcp_servers', 'agents', 'skills')},
                              'plugins', [p.get('source') for p in e.get('plugins') or []]))
            elif kind == 'user':
                lines.append(('user', sorted(e), {k: e[k] for k in e if k in ('isSynthetic', 'isReplay', 'origin', 'local_command_run', 'refusal_retry')},
                              'content', 'string' if isinstance(e['message']['content'], str) else [p.get('type') for p in e['message']['content']]))
            elif kind == 'assistant':
                lines.append(('assistant', e['message'].get('model'), e.get('error')))
            elif kind == 'result':
                lines.append(('result', e.get('subtype'), e.get('is_error'), e.get('stop_reason'),
                              {m: (v.get('contextWindow'), v.get('maxOutputTokens')) for m, v in (e.get('modelUsage') or {}).items()}))
            elif e.get('subtype') == 'informational' or e.get('subtype') == 'model_refusal_no_fallback':
                lines.append((kind, e.get('subtype'), {k: e[k] for k in e if k not in ('uuid', 'session_id', 'type', 'subtype')}))
            else:
                lines.append((kind, e.get('subtype'), e.get('status'), e.get('compact_result'), (e.get('compact_metadata') or {}).get('trigger')))
        print('\n== %s' % label)
        for line in lines:
            print('  ', line)
        print('   api:', self.lab.api.seen[seen:])


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--cli', required=True)
    p.add_argument('--model', default='claude-opus-5-5')
    a = p.parse_args()

    def run(name, scenario):
        print('\n######## ' + name)
        lab = s27.Lab(os.path.realpath(a.cli))
        try:
            scenario(lab, Chat(lab, a.model))
        finally:
            lab.api.server.shutdown()
            shutil.rmtree(lab.tmp, ignore_errors=True)

    def manual(lab, chat):
        chat.turn('first message', 'S37-ONE')
        chat.turn('/compact', '/compact')
        chat.turn('message after', 'next')
        chat.cli.close()
        kept = sorted(os.path.relpath(os.path.join(root, f), lab.config).split(os.sep, 2)[-1]
                      for root, _, files in os.walk(os.path.join(lab.config, 'projects')) for f in files)
        print('   files of the session:', [re.sub(r'[0-9a-f]{8}-[0-9a-f-]{27}', '<id>', k) for k in kept])

    def auto(lab, chat, used):
        lab.api.used = used
        chat.turn('a message that reports %d tokens used' % used, 'S37-ONE')
        lab.api.used = 1000
        chat.turn('the next message', 'next')
        chat.turn('and one more', 'more')
        chat.cli.close()

    run('manual compaction', manual)
    for used in (420000, 990000):
        run('auto compaction at %d' % used, lambda lab, chat, used=used: auto(lab, chat, used))
    for category in ('cyber', 'bio', 'cryptanalysis'):
        def refusal(lab, chat, category=category):
            lab.api.refuse = category
            chat.turn('refused (%s)' % category, 'S37-REFUSE')
            lab.api.refuse = None
            chat.turn('message after', 'next')
            chat.cli.close()
        run('refusal ' + category, refusal)


if __name__ == '__main__':
    main()
