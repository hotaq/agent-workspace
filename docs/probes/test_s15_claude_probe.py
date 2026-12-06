"""Offline checks: do not launch Claude or read credentials."""
import importlib.util
import os
import pathlib
import subprocess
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

    def test_profile_quotes_and_resolves_symlinks(self):
        with tempfile.TemporaryDirectory(prefix='s15-test-') as root:
            target = os.path.realpath(os.path.join(root, 'target"dir'))
            os.mkdir(target)
            link = os.path.join(root, 'alias')
            os.symlink(target, link)
            profile = probe.profile_for(link, os.path.join(root, 'claude.json'))
            self.assertIn(probe.sbpl_string(target), profile)
            if os.path.exists('/usr/bin/sandbox-exec'):
                denied = subprocess.run(['/usr/bin/sandbox-exec', '-p', profile, '/usr/bin/touch', os.path.join(target, 'blocked')], capture_output=True)
                self.assertNotEqual(denied.returncode, 0)


if __name__ == '__main__':
    unittest.main()
