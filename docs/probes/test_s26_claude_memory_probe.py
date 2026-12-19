"""Offline checks for s26-claude-memory-probe.py: do not launch Claude, read credentials or open the real home."""
import importlib.util
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

PATH = pathlib.Path(__file__).with_name('s26-claude-memory-probe.py')
spec = importlib.util.spec_from_file_location('s26_probe', PATH)
probe = importlib.util.module_from_spec(spec)
spec.loader.exec_module(probe)


class SafetyTests(unittest.TestCase):
    def test_explicit_approval_required(self):
        r = subprocess.run([sys.executable, str(PATH), '--cli', 'x', '--config-dir', '/tmp'], capture_output=True, text=True, timeout=5)
        self.assertEqual(r.returncode, 2)
        self.assertIn('--run-with-owner-approval', r.stderr)

    def test_real_dot_claude_is_refused(self):
        with tempfile.TemporaryDirectory(prefix='s26-test-home-') as home:
            os.mkdir(os.path.join(home, '.claude'))
            with patch.dict(os.environ, {'HOME': home}), patch.object(sys, 'argv', ['p', '--run-with-owner-approval', '--cli', 'x', '--config-dir', os.path.join(home, '.claude')]):
                with self.assertRaises(SystemExit) as e:
                    probe.main()
            self.assertEqual(e.exception.code, 2)

    def test_env_is_an_allowlist_with_a_fake_home(self):
        with patch.dict(os.environ, {'HOME': '/real', 'PATH': '/usr/bin', 'GITHUB_TOKEN': 's', 'ANTHROPIC_API_KEY': 's', 'CLAUDE_CONFIG_DIR': '/real/.claude'}, clear=True):
            env = probe.safe_env('/cfg', '/fake')
        self.assertEqual(env, {'PATH': '/usr/bin', 'HOME': '/fake', 'CLAUDE_CONFIG_DIR': '/cfg', 'CLAUDE_CODE_DISABLE_AUTO_MEMORY': '1'})

    def test_the_cli_gets_the_apps_own_credential_helper_first_in_path(self):
        with tempfile.TemporaryDirectory() as root:
            h = probe.make_helper(root)
            with patch.dict(os.environ, {'PATH': '/usr/bin'}, clear=True):
                env = probe.safe_env('/cfg', '/fake', h)
            self.assertEqual(env['PATH'], h + os.pathsep + '/usr/bin')
            exe = os.path.join(h, 'security')
            self.assertEqual(os.stat(exe).st_mode & 0o777, 0o500)
            run = lambda *a: subprocess.run([exe, *a]).returncode
            self.assertEqual(run('find-generic-password', '-s', 'x'), 44)
            self.assertEqual(run('add-generic-password', '-U'), 1)
            self.assertEqual(run('-i'), 1)

    @unittest.skipUnless(sys.platform == 'darwin' and os.path.exists('/usr/bin/sandbox-exec'), 'needs macOS sandbox-exec')
    def test_the_real_security_cannot_run_under_the_profile_but_the_stub_can(self):
        with tempfile.TemporaryDirectory() as root:
            root = os.path.realpath(root)
            p = probe.profile_for(os.path.join(root, 'work'), os.path.join(root, 'cfg'), os.path.join(root, 'fake'), '/Users/x')
            self.assertIn('(deny process-exec (literal "/usr/bin/security"))', p)
            real = os.path.realpath('/usr/bin/security')
            self.assertIn('(deny process-exec (literal "%s"))' % real, p)  # its real path too, when it differs
            self.assertGreater(p.index('(deny process-exec'), p.index('(allow file-write*'), 'after the file rules, nothing else follows it')
            self.assertNotIn(os.path.join(root, 'bin'), p, 'the stub folder is never named in the profile: it stays runnable')
            run = lambda *cmd: subprocess.run(['/usr/bin/sandbox-exec', '-p', p, *cmd], capture_output=True).returncode
            self.assertEqual(run('/usr/bin/security', '-h'), 71, 'refused to start (-h only prints usage; nothing is opened)')
            self.assertEqual(subprocess.run(['/usr/bin/sandbox-exec', '-p', '(version 1) (allow default)', '/usr/bin/security', '-h'], capture_output=True).returncode, 0, 'it runs without the rule')
            self.assertEqual(run(os.path.join(probe.make_helper(root), 'security'), 'find-generic-password'), 44)

    def test_profile_denies_writes_under_both_homes(self):
        p = probe.profile_for('/w/work', '/cfg', '/w/fake', '/Users/x')
        self.assertLess(p.index('(deny file-write*'), p.index('(allow file-write*'))
        self.assertIn('"/Users/x"', p.split('(allow file-write*')[0])
        self.assertNotIn('"/Users/x"', p.split('(allow file-write*')[1])

    def test_profile_denies_reading_the_real_dot_claude_and_json_before_any_allow(self):
        with tempfile.TemporaryDirectory(prefix='s26-test-real-') as real:
            p = probe.profile_for('/w/work', '/cfg', '/w/fake', real)
            deny_read = p.split('(deny file-read*')[1].split('(deny file-write*')[0]
            for path in (os.path.join(real, '.claude'), os.path.realpath(os.path.join(real, '.claude'))):
                self.assertIn('(subpath "%s")' % path, deny_read)
            self.assertIn('(literal "%s")' % os.path.realpath(os.path.join(real, '.claude.json')), deny_read)
            self.assertLess(p.index('(allow default)'), p.index('(deny file-read*'))
            self.assertNotIn('file-read', p.split('(allow file-write*')[1])

    def test_auth_status_runs_under_the_sandbox_profile(self):
        calls = []
        class R: stdout = '{"loggedIn": true}'
        with patch.object(probe.subprocess, 'run', lambda cmd, **kw: calls.append(cmd) or R()):
            self.assertTrue(probe.auth_logged_in('/cli', '/w', {}, 'PROFILE'))
        self.assertEqual(calls[0][:3], ['/usr/bin/sandbox-exec', '-p', 'PROFILE'])
        self.assertEqual(calls[0][3:], ['/cli', 'auth', 'status', '--json'])

    def test_config_dir_under_the_real_dot_claude_is_refused(self):
        with tempfile.TemporaryDirectory(prefix='s26-test-home-') as home:
            sub = os.path.join(home, '.claude', 'accounts')
            os.makedirs(sub)
            with patch.dict(os.environ, {'HOME': home}), patch.object(sys, 'argv', ['p', '--run-with-owner-approval', '--cli', 'x', '--config-dir', sub]):
                with self.assertRaises(SystemExit):
                    probe.main()

    def test_error_report_masks_private_text_and_cuts_at_160(self):
        msg = ('API Error: 401 for /Users/someone/x and me@example.com with Bearer abc123 sk-ant-AAAAAAAAAAAA '
               'and /private/var/folders/q/t and ' + 'z' * 40 + ' ' + 'tail ' * 60)
        out = probe.mask_error(msg, '/Users/someone')
        for bad in ('someone', 'example.com', 'abc123', 'AAAAAAAA', 'folders', 'zzzz'):
            self.assertNotIn(bad, out)
        self.assertLessEqual(len(out), 160)
        self.assertIn('API Error: 401', out)
        rep = probe.error_report({'is_error': True, 'api_error_status': 429, 'result': 'rate limited', 'type': 'result'})
        self.assertIn('api_error_status=429', rep)
        self.assertIn("keys=['api_error_status', 'is_error', 'result', 'type']", rep)
        self.assertIn('api_error_status=None', probe.error_report({'api_error_status': 'x"; rm', 'result': ''}))

    def test_error_mask_hides_the_login_name_on_its_own_and_request_ids(self):
        import getpass
        me = getpass.getuser()
        msg = ('Hello %s, "%s" signed in at https://example.org/u/%s/x; user=%s. Request req_011CVabc123 failed; '
               'REQ_ZZ9 too; other %sx stays' % (me, me.upper(), me, me, me))
        out = probe.mask_error(msg)
        self.assertEqual(out.lower().count(me.lower()), 1, out)  # only the one inside a longer word stays
        self.assertIn('<user>', out)
        self.assertNotIn('req_011', out)
        self.assertNotIn('abc123', out)
        self.assertIn('<req>', out)
        self.assertNotIn('zz9', out.lower())
        # an email with the login name in it is hidden whole, before the name (Security L6)
        out = probe.mask_error('mail %s@corp.example.com now' % me)
        self.assertNotIn('corp', out)
        self.assertIn('<email>', out)
        # a name taken from a home given by the caller is hidden too
        self.assertNotIn('zorbaxa', probe.mask_error('hi Zorbaxa, "zorbaxa"', '/somewhere/zorbaxa'))

    def test_mask_hides_the_session_id_and_the_second_level(self):
        self.assertEqual(probe.mask('projects/-private-var-x/SID1.jsonl', 'SID1'), 'projects/<dir>/<sid>.jsonl')
        self.assertEqual(probe.mask('session-env/SID1', 'SID1'), 'session-env/<sid>')

    def test_args_hold_the_path_never_a_note_and_no_tools(self):
        a = probe.tail_args('/cfg/p/abc.md', 'sid', False)
        self.assertEqual(a[a.index('--append-system-prompt-file') + 1], '/cfg/p/abc.md')
        self.assertEqual(a[a.index('--tools') + 1], '')
        self.assertIn('--safe-mode', a)
        self.assertEqual(a[a.index('--setting-sources') + 1], '')
        self.assertFalse(any(w in x for x in a for w in probe.WORDS.values()))
        self.assertIn('--resume', probe.tail_args('/p', 'sid', True))


class ReadTests(unittest.TestCase):
    def test_answer_is_reduced_to_words_and_a_count(self):
        self.assertEqual(probe.reduce_answer('PELICAN, condor'), (['CONDOR', 'PELICAN'], 0))
        self.assertEqual(probe.reduce_answer('PELICAN, SECRETWORD, OTHERTHING'), (['PELICAN'], 2))
        self.assertEqual(probe.reduce_answer('NONE'), ([], 0))

    def test_owner_file_rules_on_a_fake_home(self):
        with tempfile.TemporaryDirectory(prefix='s26-test-home-') as home:
            self.assertEqual(probe.owner_file(home), (None, 'missing'))
            d = os.path.join(home, '.claude')
            os.mkdir(d, 0o700)
            f = os.path.join(d, 'CLAUDE.md')
            self.assertEqual(probe.owner_file(home), (None, 'missing'))
            open(f, 'w').write('  \n')
            self.assertEqual(probe.owner_file(home), (None, 'empty'))
            open(f, 'w').write('Be brief.')
            self.assertEqual(probe.owner_file(home), ('Be brief.', None))
            os.chmod(f, 0o666)
            self.assertEqual(probe.owner_file(home), (None, 'permissions'))
            os.chmod(f, 0o600)
            open(f, 'w').write('a' * (probe.OWNER_FILE_BYTES + 1))
            self.assertEqual(probe.owner_file(home), (None, 'too_long'))
            os.remove(f)
            open(os.path.join(d, 'other.md'), 'w').write('x')
            os.symlink('other.md', f)
            self.assertEqual(probe.owner_file(home), (None, 'link'))
            os.remove(f)
            os.mkfifo(f)
            self.assertEqual(probe.owner_file(home), (None, 'permissions'))
            os.remove(f)
            os.chmod(d, 0o777)
            self.assertEqual(probe.owner_file(home), (None, 'permissions'))

    def test_a_linked_dot_claude_is_not_followed(self):
        with tempfile.TemporaryDirectory(prefix='s26-test-home-') as home:
            real = os.path.join(home, 'dotfiles')
            os.mkdir(real, 0o700)
            open(os.path.join(real, 'CLAUDE.md'), 'w').write('x')
            os.symlink(real, os.path.join(home, '.claude'))
            self.assertEqual(probe.owner_file(home), (None, 'permissions'))

    def test_fixture_and_notes_file(self):
        with tempfile.TemporaryDirectory(prefix='s26-test-') as root:
            home, work = probe.make_fixture(root)
            self.assertEqual(probe.owner_file(home)[1], None)
            for rel in ('CLAUDE.md', 'CLAUDE.local.md', 'AGENTS.md', '.claude/rules/x.md', '../CLAUDE.md'):
                self.assertTrue(os.path.isfile(os.path.join(work, rel)), rel)
            owner = probe.owner_file(home)[0]
            swift = os.path.join(root, 'import', 'swift.md')
            self.assertIn('\n@' + swift + '\n', owner)  # an `@path` line that points at a fixture inside the temp root
            self.assertIn('SWIFT', open(swift).read())
            self.assertNotIn('SWIFT', owner)
            self.assertNotIn('ROBIN', owner)  # ROBIN is added to the fake file only after it was read
            path = probe.write_notes_file(os.path.join(root, 'n'), 'PELICAN', 'CONDOR text')
            self.assertEqual(oct(os.stat(path).st_mode & 0o777), '0o600')
            self.assertEqual(oct(os.stat(os.path.dirname(path)).st_mode & 0o777), '0o700')
            self.assertIn('PELICAN', open(path).read())

    def test_session_lookup_skips_top_level_files_and_cleanup_only_touches_the_session(self):
        with tempfile.TemporaryDirectory(prefix='s26-test-cfg-') as cfg:
            os.makedirs(os.path.join(cfg, 'projects', '-x-thoth-s26-abc'))
            mine = os.path.join(cfg, 'projects', '-x-thoth-s26-abc', 'SID1.jsonl')
            open(mine, 'w').write('{"type":"system","subtype":"init","t":"PELICAN"}\n')
            other = os.path.join(cfg, 'projects', '-x-thoth-s26-abc', 'other.jsonl')
            open(other, 'w').write('{"type":"user"}\n')
            top = os.path.join(cfg, 'SID1-creds.json')
            open(top, 'w').write('PELICAN')
            found, lines = probe.session_lines(cfg, 'SID1')
            self.assertEqual(found, [mine])
            self.assertEqual(lines[0][1], {'system/init': ['PELICAN']})
            self.assertEqual(probe.remove_ours(found), 1)
            self.assertFalse(os.path.exists(mine))
            self.assertTrue(os.path.exists(other) and os.path.exists(top))


if __name__ == '__main__':
    unittest.main()
