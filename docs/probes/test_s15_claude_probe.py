"""Offline checks: do not launch Claude or read credentials."""
import importlib.util
import os
import pathlib
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

PATH = pathlib.Path(__file__).with_name('s15-claude-probe.py')
spec = importlib.util.spec_from_file_location('s15_probe', PATH)
probe = importlib.util.module_from_spec(spec)
spec.loader.exec_module(probe)


class SafetyTests(unittest.TestCase):
    def test_explicit_approval_required(self):
        result = subprocess.run(['python3', str(PATH)], capture_output=True, text=True, timeout=5)
        self.assertEqual(result.returncode, 2)
        self.assertIn('--run-with-owner-approval', result.stderr)

    def test_environment_is_allowlisted(self):
        with patch.dict(os.environ, {'HOME': '/tmp', 'PATH': '/usr/bin', 'GITHUB_TOKEN': 'sample', 'OPENAI_API_KEY': 'sample'}, clear=True):
            env = probe.safe_env()
        self.assertEqual(env, {'HOME': '/tmp', 'PATH': '/usr/bin'})

    def test_home_and_exception_paths_are_denied_and_allowed(self):
        with tempfile.TemporaryDirectory(prefix='s15-test-home-') as home:
            config = os.path.join(home, '.claude')
            os.mkdir(config)
            project = os.path.join(config, 'projects', 'probe')
            os.makedirs(project)
            profile = probe.profile_for(config, os.path.join(home, '.claude.json'), project, home=home)
            self.assertIn(probe.sbpl_string(home), profile)
            if os.path.exists('/usr/bin/sandbox-exec'):
                for path, expected in [(os.path.join(home, 'blocked'), False), (os.path.join(project, 'allowed'), True)]:
                    result = subprocess.run(['/usr/bin/sandbox-exec', '-p', profile, '/usr/bin/touch', path], capture_output=True)
                    self.assertEqual(result.returncode == 0, expected)

    def test_resume_process_captures_success(self):
        with tempfile.TemporaryDirectory(prefix='s15-process-') as cwd:
            code, output = probe.run_captured([sys.executable, '-c', 'print(123)'], cwd, dict(os.environ), timeout=2)
            self.assertEqual((code, output), (0, '123\n'))

    def test_resume_process_group_terminates_on_timeout(self):
        with tempfile.TemporaryDirectory(prefix='s15-process-') as cwd:
            with self.assertRaises(subprocess.TimeoutExpired):
                probe.run_captured([sys.executable, '-c', 'import time; time.sleep(10)'], cwd, dict(os.environ), timeout=0.1)

    def test_file_and_project_use_both_original_and_real_paths(self):
        with tempfile.TemporaryDirectory(prefix='s15-paths-') as root:
            target_file = os.path.join(root, 'realfile')
            pathlib.Path(target_file).touch()
            file_link = os.path.join(root, 'filelink')
            os.symlink(target_file, file_link)
            target_dir = os.path.join(root, 'realdir')
            os.mkdir(target_dir)
            dir_link = os.path.join(root, 'dirlink')
            os.symlink(target_dir, dir_link)
            profile = probe.profile_for(dir_link, file_link, dir_link, home=root)
            for path in (file_link, dir_link):
                self.assertIn(probe.sbpl_string(path), profile)
                self.assertIn(probe.sbpl_string(os.path.realpath(path)), profile)

    def test_profile_quotes_and_resolves_symlinks(self):
        with tempfile.TemporaryDirectory(prefix='s15-test-') as root:
            target = os.path.realpath(os.path.join(root, 'target"dir'))
            os.mkdir(target)
            link = os.path.join(root, 'alias')
            os.symlink(target, link)
            profile = probe.profile_for(link, os.path.join(root, 'claude.json'))
            self.assertIn('"' + link + '"', profile)
            self.assertIn(probe.sbpl_string(target), profile)
            if os.path.exists('/usr/bin/sandbox-exec'):
                denied = subprocess.run(['/usr/bin/sandbox-exec', '-p', profile, '/usr/bin/touch', os.path.join(target, 'blocked')], capture_output=True)
                self.assertNotEqual(denied.returncode, 0)


if __name__ == '__main__':
    unittest.main()
