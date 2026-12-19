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

    def test_profile_denies_writes_under_both_homes(self):
        p = probe.profile_for('/w/work', '/cfg', '/w/fake', '/Users/x')
        self.assertLess(p.index('(deny file-write*'), p.index('(allow file-write*'))
        self.assertIn('"/Users/x"', p.split('(allow file-write*')[0])
        self.assertNotIn('"/Users/x"', p.split('(allow file-write*')[1])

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
