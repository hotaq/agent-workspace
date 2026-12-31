#!/usr/bin/env python3
"""S37 probe: does the pinned Claude CLI take the model ids of the new list, and how can a running chat change model?

ZERO real model requests: the S27 probe's lab (fake HOME, fake config folder, loopback-only sandbox, made-up key) with a
fake API that records what the CLI asked for. Nothing of the real ~/.claude is read.

    python3 -I docs/probes/s37-claude-models-probe.py --cli <pinned claude binary> [--only models|set_model|resume|long|limits]

Prints facts only: model ids, effort and thinking fields, beta names, window numbers, event names, limit fields.
"""
import argparse
import http.server
import importlib.util
import json
import os
import shutil
import threading
import time
import uuid

spec = importlib.util.spec_from_file_location('s27', os.path.join(os.path.dirname(os.path.abspath(__file__)), 's27-claude-mcp-probe.py'))
s27 = importlib.util.module_from_spec(spec)
spec.loader.exec_module(s27)

OFFERED = ('claude-fable-5-2', 'claude-opus-5-6', 'claude-sonnet-5-6', 'claude-haiku-5-5')
OLD = ('claude-opus-5-5', 'claude-sonnet-5-5')
LEVELS = ('low', 'medium', 'high', 'xhigh', 'max')


class Api:
    """Answers every /v1/messages with one text block; `delay` holds the answer back (a reply that is still running)"""

    def __init__(self):
        self.seen, self.gets, self.delay, self.headers, outer = [], [], 0.0, {}, self

        class H(http.server.BaseHTTPRequestHandler):
            def log_message(self, *a):
                pass

            def do_GET(self):
                outer.gets.append(self.path.split('?')[0])
                self.send_response(404)
                self.send_header('content-length', '0')
                self.end_headers()

            def do_POST(self):
                body = json.loads(self.rfile.read(int(self.headers.get('content-length', 0))) or b'{}')
                if not self.path.startswith('/v1/messages') or 'count_tokens' in self.path:
                    return self.json({'input_tokens': 1000})
                model = body.get('model', '?')
                users = [m for m in body.get('messages') or [] if m.get('role') == 'user']
                outer.seen.append({'model': model, 'output_config': body.get('output_config'), 'thinking': body.get('thinking'),
                                   'max_tokens': body.get('max_tokens'), 'messages': len(body.get('messages') or []),
                                   'first_marker': 'S37-ONE' in json.dumps(users[:1]),
                                   'betas': (self.headers.get('anthropic-beta') or '').split(','), 'stream': bool(body.get('stream'))})
                if not body.get('stream'):
                    return self.json({'id': 'msg_s37', 'type': 'message', 'role': 'assistant', 'model': model,
                                      'content': [{'type': 'text', 'text': 'S37-OK'}], 'stop_reason': 'end_turn', 'usage': {'input_tokens': 1000, 'output_tokens': 5}})
                time.sleep(outer.delay)
                self.send_response(200)
                self.send_header('content-type', 'text/event-stream')
                for k, v in outer.headers.items():
                    self.send_header(k, v)
                self.end_headers()
                usage = {'input_tokens': 1000, 'output_tokens': 5, 'cache_read_input_tokens': 0, 'cache_creation_input_tokens': 0}
                for name, data in (('message_start', {'message': {'id': 'msg_s37_%d' % len(outer.seen), 'type': 'message', 'role': 'assistant', 'model': model,
                                                                  'content': [], 'stop_reason': None, 'usage': usage}}),
                                   ('content_block_start', {'index': 0, 'content_block': {'type': 'text', 'text': ''}}),
                                   ('content_block_delta', {'index': 0, 'delta': {'type': 'text_delta', 'text': 'S37-OK'}}),
                                   ('content_block_stop', {'index': 0}),
                                   ('message_delta', {'delta': {'stop_reason': 'end_turn', 'stop_sequence': None}, 'usage': {'output_tokens': 5}}),
                                   ('message_stop', {})):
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


def args_for(model, session, resume=False, effort=None):
    """`text_args` of engine/claude/protocol.rs"""
    a = ['-p', '--input-format', 'stream-json', '--output-format', 'stream-json', '--verbose', '--include-partial-messages', '--safe-mode',
         '--setting-sources', '', '--settings', s27.SETTINGS, '--strict-mcp-config', '--mcp-config', '{"mcpServers":{}}', '--tools', '',
         '--permission-prompts', 'none', '--model', model, '--resume' if resume else '--session-id', session]
    return a + (['--effort', effort] if effort else [])


class Chat:
    def __init__(self, lab, model, session=None, resume=False, effort=None, env=None):
        self.lab, self.session, self.n = lab, session or str(uuid.uuid4()), 0
        self.cli = lab.start(args_for(model, self.session, resume, effort), **(env or {}))
        self.init = self.control('initialize')

    def control(self, subtype, **fields):
        self.n += 1
        rid = 'r%d' % self.n
        self.cli.control(subtype, rid, **fields)
        e = self.cli.wait(s27.is_cr(rid))
        return (e or {}).get('response')

    def turn(self, text='S37-ONE', wait=True):
        start, seen = len(self.cli.events), len(self.lab.api.seen)
        self.cli.user(text)
        return self.finish(start, seen) if wait else (start, seen)

    def finish(self, start, seen):
        end = time.time() + 30
        while time.time() < end and not any(s27.is_result(e) for e in self.cli.events[start:]):
            time.sleep(0.05)
        events = self.cli.events[start:]
        init = next((e for e in events if s27.is_init(e)), {})
        result = next((e for e in events if s27.is_result(e)), {})
        return {'init_model': init.get('model'),
                'assistant_model': sorted({e['message'].get('model') for e in events if e.get('type') == 'assistant'}),
                'result': (result.get('subtype'), result.get('is_error')),
                'window': {k: v.get('contextWindow') for k, v in (result.get('modelUsage') or {}).items()},
                'max_out': {k: v.get('maxOutputTokens') for k, v in (result.get('modelUsage') or {}).items()},
                'api': [{k: r[k] for k in ('model', 'output_config', 'thinking', 'max_tokens', 'messages', 'first_marker')} for r in self.lab.api.seen[seen:]],
                'betas': sorted({b for r in self.lab.api.seen[seen:] for b in r['betas']})}

    def context(self):
        r = self.control('get_context_usage') or {}
        b = r.get('response') or {}
        return {k: b.get(k) for k in ('model', 'totalTokens', 'maxTokens', 'rawMaxTokens', 'autoCompactThreshold')}


def sc_models(lab):
    first = True
    for model in OFFERED + OLD:
        chat = Chat(lab, model, effort='low')
        if first:
            body = (chat.init or {}).get('response') or {}
            s27.show('initialize models', body.get('models'))
            first = False
        out = {'turn': chat.turn(), 'context': chat.context()}
        levels = {}
        for level in LEVELS:
            answer = chat.control('apply_flag_settings', settings={'effortLevel': level})
            t = chat.turn('next')
            levels[level] = (answer.get('subtype'), (t['api'][-1]['output_config'] or {}).get('effort') if t['api'] else None)
        out['levels(answer, effort sent)'] = levels
        s27.show(model, out)
        chat.cli.close()


def sc_set_model(lab):
    chat = Chat(lab, 'claude-sonnet-5-6', effort='xhigh')
    s27.show('turn 1 (sonnet 5.6, xhigh)', {'turn': chat.turn(), 'context': chat.context()})
    for model in ('claude-opus-5-6', 'claude-haiku-5-5', 'claude-fable-5-2', 'claude-sonnet-5-5'):
        answer = chat.control('set_model', model=model)
        s27.show('set_model ' + model, {'answer': answer, 'context_before_turn': chat.context(), 'turn': chat.turn('next'), 'context': chat.context()})
    for model in ('claude-nope-9', ''):
        answer = chat.control('set_model', model=model)
        s27.show('set_model %r' % model, {'answer': answer, 'turn': chat.turn('next')})
    chat.control('set_model', model='claude-opus-5-6')
    lab.api.delay = 2.0
    mark = chat.turn('slow', wait=False)
    time.sleep(0.7)
    answer = chat.control('set_model', model='claude-haiku-5-5')
    running = chat.finish(*mark)
    lab.api.delay = 0.0
    s27.show('set_model while a reply runs', {'answer': answer, 'running turn': running, 'next turn': chat.turn('next')})
    session = chat.session
    chat.cli.close()
    again = Chat(lab, 'claude-haiku-5-5', session=session, resume=True)
    s27.show('after set_model, a new process: --resume --model haiku', {'turn': again.turn('next'), 'context': again.context()})
    again.cli.close()


def sc_resume(lab):
    chat = Chat(lab, 'claude-sonnet-5-6', effort='low')
    chat.turn()
    session = chat.session
    chat.cli.close()
    for model in ('claude-opus-5-6', 'claude-haiku-5-5', 'claude-fable-5-2'):
        again = Chat(lab, model, session=session, resume=True, effort='high')
        s27.show('--resume --model ' + model, {'turn': again.turn('next'), 'context': again.context()})
        again.cli.close()


def sc_long(lab):
    """The CLI's own `[1m]` suffix, the way to tell an older CLI that a model has the long window"""
    for model in ('claude-fable-5-2', 'claude-opus-5-6', 'claude-sonnet-5-6'):
        chat = Chat(lab, model + '[1m]', effort='low')
        s27.show(model + '[1m]', {'turn': chat.turn(), 'context': chat.context()})
        if model == 'claude-sonnet-5-6':
            answer = chat.control('set_model', model='claude-opus-5-6[1m]')
            s27.show('set_model claude-opus-5-6[1m]', {'answer': answer, 'turn': chat.turn('next'), 'context': chat.context()})
            session = chat.session
            chat.cli.close()
            again = Chat(lab, 'claude-fable-5-2[1m]', session=session, resume=True, effort='low')
            s27.show('--resume --model claude-fable-5-2[1m]', {'turn': again.turn('next'), 'context': again.context()})
            again.cli.close()
            saved, suffixed = set(), []
            for root, _, files in os.walk(lab.config):
                for f in files:
                    if f == session + '.jsonl':
                        for line in open(os.path.join(root, f)):
                            v = json.loads(line)
                            if '[1m]' in line:
                                suffixed.append((v.get('type'), v.get('subtype'), [k for k in v if '[1m]' in json.dumps(v[k])]))
                            if v.get('type') == 'assistant':
                                saved.add(v['message'].get('model'))
                            elif 'requestedModel' in v:
                                saved.add('requestedModel=' + str(v['requestedModel']))
            s27.show('model ids in the session file', sorted(saved))
            s27.show('session file lines that carry [1m] (type, subtype, keys)', suffixed)
        else:
            chat.cli.close()


def sc_limits(lab):
    """What the CLI says on stdout about the plan's limits and extra usage, from the API's response headers"""
    base = {'anthropic-ratelimit-unified-reset': '1900000000', 'anthropic-ratelimit-unified-representative-claim': 'five_hour',
            'anthropic-ratelimit-unified-5h-reset': '1900000000', 'anthropic-ratelimit-unified-5h-utilization': '0.4'}
    cases = (('within the plan', {'anthropic-ratelimit-unified-status': 'allowed', 'anthropic-ratelimit-unified-overage-status': 'allowed'}),
             ('the plan is used up, extra usage pays', {'anthropic-ratelimit-unified-status': 'rejected', 'anthropic-ratelimit-unified-overage-status': 'allowed'}),
             ('within the plan, extra usage in use', {'anthropic-ratelimit-unified-status': 'allowed', 'anthropic-ratelimit-unified-overage-status': 'allowed',
                                                      'anthropic-ratelimit-unified-overage-in-use': 'true'}))
    signed_in = {'ANTHROPIC_API_KEY': None, 'CLAUDE_CODE_OAUTH_TOKEN': 'sk-ant-oat01-S37FAKETOKEN0000000000000000000000'}
    for sign_in, env in (('claude.ai sign-in (made-up token)', signed_in), ('API key (made-up)', {})):
        for name, headers in cases:
            lab.api.headers = dict(base, **headers)
            chat = Chat(lab, 'claude-sonnet-5-6[1m]', effort='low', env=env)
            start = len(chat.cli.events)
            chat.turn()
            events = chat.cli.events[start:]
            result = next((e for e in events if s27.is_result(e)), {})
            s27.show('%s / %s' % (sign_in, name), {
                'rate_limit_event': [e.get('rate_limit_info') for e in events if e.get('type') == 'rate_limit_event'],
                'result': (result.get('subtype'), result.get('is_error'), sorted((result.get('usage') or {}).keys()))})
            chat.cli.close()


def main():
    p = argparse.ArgumentParser()
    p.add_argument('--cli', required=True)
    p.add_argument('--only')
    a = p.parse_args()
    for name, scenario in (('models', sc_models), ('set_model', sc_set_model), ('resume', sc_resume), ('long', sc_long), ('limits', sc_limits)):
        if a.only and a.only != name:
            continue
        print('\n######## ' + name)
        lab = s27.Lab(os.path.realpath(a.cli))
        try:
            scenario(lab)
            s27.show('GET paths asked', sorted(set(lab.api.gets)))
        finally:
            lab.api.server.shutdown()
            shutil.rmtree(lab.tmp, ignore_errors=True)


if __name__ == '__main__':
    main()
