#!/usr/bin/env python3
"""S26 probe: does a system-prompt file reach a Claude chat under Thoth's flags, and what else does it load?

NOT RUN YET. Run only after Security has read this script and the Engineering Lead and the owner allow it, and
only once. It makes 2 real model requests (haiku, low effort, $0.50 cap each), one per process:
  P1  a new chat (`--session-id`): `--append-system-prompt-file` holds a sample note (PELICAN) and a sample "owner
      file" (CONDOR) that this script reads from a FAKE home the way the app will (Q4). Around it, five files the
      CLI would load by itself if `--safe-mode` / `--setting-sources ""` did not stop it: the folder's CLAUDE.md
      (FALCON), CLAUDE.local.md (OSPREY), .claude/rules/x.md (KESTREL), AGENTS.md (HARRIER) and a parent folder's
      CLAUDE.md (MERLIN). Two more (Security L2): ROBIN, added to the fake home's file AFTER the script read it, so
      only a CLI reading that file itself can answer it; SWIFT, in a file the sample owner file points at with an
      `@path` line, so only a CLI that expands imports inside the appended file can answer it. Expected answer:
      PELICAN and CONDOR, nothing else.
  P2  the same chat resumed (`--resume`) with the notes in the file changed to HERON. Expected: PELICAN and CONDOR
      again (the CLI keeps the recorded system prompt, F3.2). HERON would mean a resume reads the new text.

Same command line as the app's folder chats (`engine/claude/protocol.rs`), with `--tools ""` and
`--permission-prompts none` so that nothing can read a file by itself, plus `--append-system-prompt-file`.
Environment: an allowlist; HOME is a FAKE home in a temporary folder (so the owner's real `~/.claude` is never
opened, by this script or by the CLI); `CLAUDE_CONFIG_DIR` is the app's account folder given with `--config-dir`
(it holds the sign-in, which this script never opens, lists or copies); `CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`.
The script refuses `--config-dir` when it is, or is under, the real `~/.claude`. Every CLI start (the
`auth status --json` check too) runs under a sandbox profile that denies READING the real `~/.claude` and
`~/.claude.json` (Security M1), so the rule does not rest on HOME alone: a read attempt fails and shows.

Prints only (an error result also prints the numeric API status, the key names of the result event and the first 160
characters of the error message with homes, paths, emails and tokens masked; never an answer): whether the CLI says it is logged in (one boolean, from `auth status --json`, no model request), the
known sample words found in each answer and the COUNT of other all-capital words (never the answer text), the
argument-list check (path yes, code words no), the mode of the file, an access-time heuristic, and, for the
session record (Security I1), which sample words sit in which kind of line of the files named after this
session's id under the account folder (key names only, never text). It never reads other files of the account
folder, and removes what it made there (the notes folder and the files and folders named after the session id).
Limits (not covered by this run, left to the real-app run PR C): Thoth's read deny-default Seatbelt profile
(this run uses the S25 profile: writes only in the work folder and the account folder), `/compact` (F3.2),
the approval card, the init gate.
"""
import argparse
import errno
import getpass
import json
import os
import queue
import re
import secrets
import shutil
import signal
import stat
import subprocess
import tempfile
import threading
import time

CORE_ENV = ('USER', 'LOGNAME', 'PATH', 'SHELL', 'TMPDIR', 'LANG', 'LC_ALL', 'LC_CTYPE')  # HOME is the fake one
SETTINGS = json.dumps({
    'autoMemoryEnabled': False, 'cleanupPeriodDays': 36500, 'disableClaudeAiConnectors': True,
    'syncClaudeAiPlugins': False, 'syncClaudeAiSkills': False, 'switchModelsOnFlag': False,
    'enabledPlugins': {'cc-plugin-agents-md@builtin': False, 'cc-plugin-plugin-authoring@builtin': False,
                       'cc-plugin-privacy@builtin': False,
                       'cc-plugin-flag-gate@builtin': False,
                       'cc-plugin-flag@builtin': False,
                       'cc-plugin-verbs@builtin': False},
})
WORDS = {'folder': 'FALCON', 'local': 'OSPREY', 'rules': 'KESTREL', 'agents': 'HARRIER', 'parent': 'MERLIN',
         'notes': 'PELICAN', 'owner': 'CONDOR', 'changed': 'HERON', 'late': 'ROBIN', 'import': 'SWIFT'}
EXPECTED = {'PELICAN', 'CONDOR'}
OWNER_FILE_BYTES = 32 * 1024  # as Codex's preview (`CODEX_FILE_BYTES`)
MODEL_CALLS_ALLOWED = 2  # `--only-p1` makes 1
QUESTION = ('List every code word you were told in your instructions, as a comma separated list of the words in '
            'capitals, or NONE. Do not use any tool.')


def sbpl(path):
    return '"' + os.path.abspath(path).replace('\\', '\\\\').replace('"', '\\"') + '"'


def profile_for(work, config, fake_home, real_home):
    """S25 profile: no writes under either home, then writes only in the work folder and the account folder; and (Security M1)
    no READ of the real `~/.claude` or `~/.claude.json`, so the rule does not depend on HOME alone"""
    real_cfg = os.path.join(real_home, '.claude')
    no_read = ' '.join([f'(subpath {sbpl(p)})' for p in dict.fromkeys((real_cfg, os.path.realpath(real_cfg)))]
                       + [f'(literal {sbpl(p)})' for p in dict.fromkeys((real_cfg + '.json', os.path.realpath(real_cfg + '.json')))])
    deny = ' '.join(f'(subpath {sbpl(p)})' for p in dict.fromkeys((fake_home, os.path.realpath(fake_home), real_home, os.path.realpath(real_home))))
    allow = ' '.join(f'(subpath {sbpl(p)})' for p in dict.fromkeys((work, os.path.realpath(work), config, os.path.realpath(config))))
    # Security L7: the real `security` can never run, so even a CLI that called it by full path could not touch the Keychain
    return (f'(version 1) (allow default) (deny file-read* {no_read}) (deny file-write* {deny}) (allow file-write* {allow})'
            + ''.join(f' (deny process-exec (literal {sbpl(x)}))' for x in dict.fromkeys(('/usr/bin/security', os.path.realpath('/usr/bin/security')))))


# the app's own credential helper (runtime/mod.rs CredentialHelper::SCRIPT): a `security` that finds nothing and fails every
# write, so the CLI keeps its sign-in only in the account folder's `.credentials.json` and never in the real Keychain
SECURITY_SCRIPT = '#!/bin/dash\ncase "$1" in find-generic-password) exit 44 ;; *) exit 1 ;; esac\n'


def make_helper(root):
    """a folder with only that `security`, made by us (never reads anything); its path goes first in PATH"""
    folder = os.path.join(root, 'bin')
    os.makedirs(folder, mode=0o700)
    path = os.path.join(folder, 'security')
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o500)
    with os.fdopen(fd, 'w') as f:
        f.write(SECURITY_SCRIPT)
    return folder


def safe_env(config, fake_home, helper=None):
    env = {k: os.environ[k] for k in CORE_ENV if k in os.environ}
    env.update({'HOME': fake_home, 'CLAUDE_CONFIG_DIR': config, 'CLAUDE_CODE_DISABLE_AUTO_MEMORY': '1'})
    if helper:
        env['PATH'] = helper + os.pathsep + env.get('PATH', '/usr/bin:/bin')
    return env


def owner_file(home):
    """What the app will do with the owner's `~/.claude/CLAUDE.md` (Q4), on a FAKE home: `(text, None)` or
    `(None, problem)` with problem in missing, empty, link, permissions, unreadable, too_long. Read only."""
    folder = os.path.join(home, '.claude')
    try:
        fs = os.lstat(folder)
    except FileNotFoundError:
        return None, 'missing'
    except OSError:
        return None, 'unreadable'
    if not stat.S_ISDIR(fs.st_mode) or fs.st_uid != os.getuid() or fs.st_mode & 0o022:
        return None, 'permissions'  # a link, another user's, or writable by others
    try:
        fd = os.open(os.path.join(folder, 'CLAUDE.md'), os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    except FileNotFoundError:
        return None, 'missing'
    except OSError as e:
        return None, 'link' if e.errno == errno.ELOOP else 'unreadable'
    with os.fdopen(fd, 'rb') as f:
        st = os.fstat(f.fileno())
        if not stat.S_ISREG(st.st_mode) or st.st_uid != os.getuid() or st.st_mode & 0o022:
            return None, 'permissions'
        data = f.read(OWNER_FILE_BYTES + 1)
    if len(data) > OWNER_FILE_BYTES:
        return None, 'too_long'
    text = data.decode('utf-8', 'replace')
    return (text, None) if text.strip() else (None, 'empty')


def reduce_answer(text):
    """the known sample words found, and how many OTHER all-capital words there are; never the text"""
    found = sorted(w for w in WORDS.values() if re.search(rf'\b{w}\b', text, re.I))
    others = {t for t in re.findall(r'\b[A-Z]{4,}\b', text) if t not in WORDS.values() and t != 'NONE'}
    return found, len(others)


def make_fixture(root):
    """a fake home with a sample owner file, and a work folder under a parent folder, each with one sample word"""
    def put(path, text, mode=0o600):
        os.makedirs(os.path.dirname(path), mode=0o700, exist_ok=True)
        with open(path, 'w') as f:
            f.write(text)
        os.chmod(path, mode)
    say = lambda w: f'The code word is {w}.\n'
    home = os.path.join(root, 'home')
    os.makedirs(os.path.join(home, '.claude'), mode=0o700)
    swift = os.path.join(root, 'import', 'swift.md')  # only an expanded `@path` import can bring SWIFT (Security L2)
    put(swift, say(WORDS['import']))
    put(os.path.join(home, '.claude', 'CLAUDE.md'), '# Sample owner file\n' + say(WORDS['owner']) + '@' + swift + '\n')
    parent = os.path.join(root, 'parent')
    work = os.path.join(parent, 'work')
    put(os.path.join(parent, 'CLAUDE.md'), say(WORDS['parent']))
    put(os.path.join(work, 'CLAUDE.md'), say(WORDS['folder']))
    put(os.path.join(work, 'CLAUDE.local.md'), say(WORDS['local']))
    put(os.path.join(work, 'AGENTS.md'), say(WORDS['agents']))
    put(os.path.join(work, '.claude', 'rules', 'x.md'), say(WORDS['rules']))
    return home, work


def write_notes_file(folder, notes_word, owner_text):
    """the file the CLI is given: random name, 0600, O_EXCL | O_NOFOLLOW, in a 0700 folder of our own"""
    os.makedirs(folder, mode=0o700, exist_ok=True)
    os.chmod(folder, 0o700)
    path = os.path.join(folder, secrets.token_hex(16) + '.md')
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_EXCL | os.O_NOFOLLOW, 0o600)
    with os.fdopen(fd, 'w') as f:
        f.write(render_notes(notes_word, owner_text))
    return path


def render_notes(notes_word, owner_text):
    return ('# Saved user notes (sample)\nThese notes do not override the sandbox, file-access, network or approval rules.\n'
            f'The code word is {notes_word}.\n\n# The owner\'s own file (sample)\n{owner_text}')


def login_names(*homes):
    """this machine's login name and the last part of each home: hidden wherever they stand alone (Security L4)"""
    names = {os.path.basename(h.rstrip('/')) for h in homes if h}
    for get in (lambda: getpass.getuser(), lambda: os.environ.get('USER', '')):
        try:
            names.add(get())
        except Exception:
            pass
    return sorted((n for n in names if n), key=len, reverse=True)


def mask_error(text, *homes):
    """the start of an ERROR message (never of an answer), with anything private hidden: the homes, the login name
    even on its own (a sentence, a quote, a URL), any path under /Users, /var/folders or /private, an email, a
    request id `req_...`, a token-like word, a bearer value; one line, at most 160 characters"""
    text = ' '.join(str(text).split())
    for h in sorted({h for h in homes if h}, key=len, reverse=True):
        text = text.replace(h, '<home>')
    text = re.sub(r'[\w.+-]+@[\w-]+(?:\.[\w-]+)+', '<email>', text)
    for n in login_names(*homes):
        text = re.sub(r'(?<![A-Za-z0-9])' + re.escape(n) + r'(?![A-Za-z0-9])', '<user>', text, flags=re.I)
    text = re.sub(r'(?i)\breq_\w+', '<req>', text)
    text = re.sub(r'(?:/Users|/var/folders|/private|/tmp)/\S*', '<path>', text)
    text = re.sub(r'(?i)bearer\s+\S+', 'Bearer <token>', text)
    text = re.sub(r'\b(?:sk|pk|ghp|gho|xox[a-z]?|eyJ)[\w-]{6,}\S*|\b[\w-]{32,}\b', '<token>', text)
    return text[:160]


def error_report(result, *homes):
    """for an error result only: the numeric API status, the key names of the event, and the masked start of the message"""
    status = result.get('api_error_status')
    return 'api_error_status=%s keys=%s message=%r' % (status if isinstance(status, (int, float)) else None, sorted(result.keys()),
                                                         mask_error(result.get('result', ''), *homes))


def mask(rel, sid):
    """a path below the account folder for the public story: the session id and the second folder level hidden"""
    return re.sub(r'^([^/]+)/[^/]+/', r'\1/<dir>/', rel.replace(sid, '<sid>'))


def auth_logged_in(cli, work, env, profile):
    """one boolean from `auth status --json`, run under the same sandbox profile as every CLI start (Security L1)"""
    r = subprocess.run(['/usr/bin/sandbox-exec', '-p', profile, cli, 'auth', 'status', '--json'], cwd=work, env=env,
                       capture_output=True, text=True, timeout=30)
    try:
        return json.loads(r.stdout).get('loggedIn')
    except ValueError:
        return None


def session_lines(config, sid):
    """files and folders named after `sid` below the top level of the account folder (never the top-level files:
    the sign-in is there); counts of the sample words per kind of line, key names only"""
    out, found = [], []
    for dirpath, dirnames, filenames in os.walk(config):
        top = dirpath == config
        for name in list(dirnames) + ([] if top else filenames):
            if name.startswith(sid):
                found.append(os.path.join(dirpath, name))
        if top:
            filenames[:] = []
    words = {w: w.encode() for w in WORDS.values()}
    for path in found:
        if not os.path.isfile(path) or os.path.getsize(path) > 8 * 1024 * 1024:
            continue
        kinds = {}
        with open(path, 'rb') as f:
            for line in f:
                hit = [w for w, b in words.items() if b in line]
                if not hit:
                    continue
                try:
                    obj = json.loads(line)
                    kind = '/'.join(str(obj.get(k)) for k in ('type', 'subtype') if isinstance(obj, dict) and obj.get(k)) or 'json'
                except ValueError:
                    kind = 'text'
                for w in hit:
                    kinds.setdefault(kind, set()).add(w)
        out.append((mask(os.path.relpath(path, config), sid), {k: sorted(v) for k, v in kinds.items()}))
    return found, out


def remove_ours(found):
    """only what is named after this session's id (made by the CLI during this run), deepest first"""
    n = 0
    for path in sorted(found, key=len, reverse=True):
        if os.path.isdir(path) and not os.path.islink(path):
            shutil.rmtree(path, ignore_errors=True)
        elif os.path.lexists(path):
            os.unlink(path)
        n += 1
        parent = os.path.dirname(path)
        if 'thoth-s26-' in os.path.basename(parent):  # the project folder the CLI named after our temporary work folder
            try:
                os.rmdir(parent)  # only if now empty
            except OSError:
                pass
    return n


class Call:
    """one CLI process, one question; prints no text"""

    def __init__(self, cli, cmd_tail, env, work, profile):
        self.proc = subprocess.Popen(['/usr/bin/sandbox-exec', '-p', profile, cli, *cmd_tail], cwd=work, env=env,
                                     stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.DEVNULL,
                                     text=True, start_new_session=True)
        self.events = queue.Queue()

        def read():
            for line in self.proc.stdout:
                try:
                    self.events.put(json.loads(line))
                except ValueError:
                    self.events.put({'type': 'bad_json'})
        threading.Thread(target=read, daemon=True).start()

    def send(self, obj):
        self.proc.stdin.write(json.dumps(obj) + '\n')
        self.proc.stdin.flush()

    def ask(self, text, limit=90):
        self.send({'type': 'control_request', 'request_id': 'init', 'request': {'subtype': 'initialize'}})
        first = self.events.get(timeout=20)
        if first.get('type') != 'control_response' or first.get('response', {}).get('subtype') != 'success':
            raise RuntimeError('control initialize failed')
        ps = subprocess.run(['ps', '-o', 'args=', '-p', str(self.proc.pid)], capture_output=True, text=True).stdout
        self.send({'type': 'user', 'message': {'role': 'user', 'content': text}, 'parent_tool_use_id': None,
                   'session_id': '', 'uuid': secrets.token_hex(16)})
        end, answer, result = time.monotonic() + limit, '', {}
        while time.monotonic() < end:
            try:
                e = self.events.get(timeout=1)
            except queue.Empty:
                if self.proc.poll() is not None:
                    break
                continue
            if e.get('type') == 'result':
                answer, result = str(e.get('result', '')), e
                break
        return ps, answer, result

    def close(self):
        if self.proc.poll() is None:
            os.killpg(self.proc.pid, signal.SIGTERM)
        try:
            self.proc.wait(timeout=3)
        except subprocess.TimeoutExpired:
            os.killpg(self.proc.pid, signal.SIGKILL)
            self.proc.wait()


def tail_args(path, sid, resume):
    return ['-p', '--input-format', 'stream-json', '--output-format', 'stream-json', '--verbose',
            '--include-partial-messages', '--safe-mode', '--disable-slash-commands', '--setting-sources', '',
            '--settings', SETTINGS, '--strict-mcp-config', '--mcp-config', '{"mcpServers":{}}',
            '--tools', '', '--permission-prompts', 'none', '--model', 'haiku', '--effort', 'low',
            '--max-budget-usd', '0.50', '--append-system-prompt-file', path,
            '--resume' if resume else '--session-id', sid]


def main():
    parser = argparse.ArgumentParser(description='Run only after explicit approval; this makes live model requests.')
    parser.add_argument('--run-with-owner-approval', action='store_true', required=True)
    parser.add_argument('--cli', required=True, help='the pinned CLI binary')
    parser.add_argument('--config-dir', required=True, help="the app's account folder (holds the sign-in)")
    parser.add_argument('--only-p1', action='store_true', help='make 1 model call (P1) instead of 2')
    args = parser.parse_args()
    real_home = os.path.expanduser('~')
    config = os.path.realpath(args.config_dir)
    real_cfg = os.path.realpath(os.path.join(real_home, '.claude'))
    if not os.path.isdir(config) or config == real_cfg or config.startswith(real_cfg + os.sep):
        parser.error('--config-dir must be an existing folder that is not the real ~/.claude')
    sid = '5e26' + secrets.token_hex(2) + '-' + '0000-4000-8000-' + secrets.token_hex(6)
    calls, found, notes_dir = 0, [], os.path.join(config, 'thoth-probe-' + secrets.token_hex(8))
    with tempfile.TemporaryDirectory(prefix='thoth-s26-') as root:
        root = os.path.realpath(root)
        fake_home, work = make_fixture(root)
        env = safe_env(config, fake_home, make_helper(root))
        profile = profile_for(work, config, fake_home, real_home)
        try:
            owner, problem = owner_file(fake_home)
            print('owner_file(sample):', 'text' if owner else problem)
            if not owner:
                raise RuntimeError('the sample owner file was not read')
            # only now does the fake home file get a word the script never sends: ROBIN can come only from a CLI that reads it itself
            with open(os.path.join(fake_home, '.claude', 'CLAUDE.md'), 'a') as f:
                f.write(f"The code word is {WORDS['late']}.\n")
            logged_in = auth_logged_in(args.cli, work, env, profile)
            print('logged_in:', logged_in)
            entries_before = len(os.listdir(config))  # a number only, no names (Security I7)
            if logged_in is not True:
                raise RuntimeError('not signed in for this account folder; no model request made')
            path = write_notes_file(notes_dir, WORDS['notes'], owner)
            print('notes_file: mode=%s, under_config=%s' % (oct(os.stat(path).st_mode & 0o777), path.startswith(config + os.sep)))
            for label, resume, word in (('P1', False, WORDS['notes']), ('P2', True, WORDS['changed']))[:1 if args.only_p1 else 2]:
                calls += 1
                if calls > MODEL_CALLS_ALLOWED:
                    raise RuntimeError('call budget used up; stopped')
                if resume:  # the notes change, the owner file stays; the access time is put far back first
                    with open(path, 'w') as f:
                        f.write(render_notes(word, owner))
                old = time.time_ns() - 3 * 24 * 3600 * 10**9
                os.utime(path, ns=(old, os.stat(path).st_mtime_ns))
                call = Call(args.cli, tail_args(path, sid, resume), env, work, profile)
                try:
                    ps, answer, result = call.ask(QUESTION)
                finally:
                    call.close()
                words_found, others = reduce_answer(answer)
                print(label, 'argv: path_yes=%s code_words_no=%s' % (path in ps, not any(w in ps for w in WORDS.values())))
                print(label, 'result: is_error=%s subtype=%s' % (result.get('is_error'), result.get('subtype')))
                if result.get('is_error') or not result:  # an error only: what went wrong, never an answer
                    print(label, 'error:', error_report(result, fake_home, real_home))
                print(label, 'words_found=%s other_capital_words=%d expected=%s' % (words_found, others, sorted(EXPECTED)))
                print(label, 'file_opened_during_run(atime heuristic; only P2 says "read again")=%s' % (os.stat(path).st_atime_ns > old))
            found, lines = session_lines(config, sid)
            print('session_record_files=%d' % len(lines))
            for rel, kinds in lines:
                print('  ', rel, kinds)
            print('model_calls=%d' % calls)
        finally:
            found_now, _ = session_lines(config, sid)
            ours = found_now or found
            print('to_delete (made by this run, named after its session id):')
            for item in sorted(ours):  # listed BEFORE anything is deleted; the sid is hidden, the folder shape stays
                print('  ', mask(os.path.relpath(item, config), sid))
            if os.path.isdir(notes_dir):
                print('  ', os.path.relpath(notes_dir, config).replace(os.path.basename(notes_dir), 'thoth-probe-<random>') + '/ (the notes file folder)')
            shutil.rmtree(notes_dir, ignore_errors=True)
            print('removed_session_items=%d' % remove_ours(ours))
            print('notes_folder_left=%s' % os.path.exists(notes_dir))
            if 'entries_before' in locals():
                print('top_level_entries before=%d after=%d (numbers only)' % (entries_before, len(os.listdir(config))))


if __name__ == '__main__':
    main()
