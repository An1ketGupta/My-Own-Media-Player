"""Regression tests for how the Windows package and upgrade checks set the person's data aside."""
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

if os.name == 'nt':
    import verify_m6_package
    import verify_upgrade


@unittest.skipUnless(os.name == 'nt', 'Windows upgrade verifier')
class PersonStateTests(unittest.TestCase):
    def setUp(self):
        directory = TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.local, self.roaming = self.root / 'Local', self.root / 'Roaming'
        self.files = [self.local / 'Hushframe' / 'player.sqlite3', self.local / 'Hushframe' / 'Subtitles' / 'one.srt',
                      self.roaming / 'Hushframe' / 'settings.toml']
        for path in self.files:
            path.parent.mkdir(parents=True, exist_ok=True)
            path.write_text(path.name, encoding='utf-8')
        environment = patch.dict(os.environ, {'LOCALAPPDATA': str(self.local), 'APPDATA': str(self.roaming)})
        environment.start()
        self.addCleanup(environment.stop)

    def assert_originals(self):
        found = sorted(p for base in (self.local, self.roaming) for p in base.rglob('*') if p.is_file())
        self.assertEqual(found, sorted(self.files))
        for path in self.files:
            self.assertEqual(path.read_text(encoding='utf-8'), path.name)

    def test_state_in_use_stops_the_check_before_any_installer(self):
        installer = self.root / 'unused.exe'
        installer.touch()
        arguments = ['verify_upgrade.py', '--old', str(installer), '--new', str(installer)]
        with (
            open(self.files[2], encoding='utf-8'),  # the second folder to be renamed is in use
            patch.object(sys, 'argv', arguments),
            patch.object(verify_upgrade, 'ROOT', self.root),
            patch.object(verify_m6_package, 'uninstall_entry', return_value=None),
            patch.object(subprocess, 'run') as launch,
            self.assertRaisesRegex(RuntimeError, 'in use'),
        ):
            verify_upgrade.main()
        launch.assert_not_called()
        self.assert_originals()

    def test_originals_return_after_a_check_that_moves_and_fails(self):
        with self.assertRaises(ValueError):
            with verify_m6_package.person_state_aside('test') as moved:
                self.assertEqual(moved, 2)
                self.assertFalse((self.local / 'Hushframe').exists())
                for base in (self.local, self.roaming):
                    (base / 'Velour').mkdir()
                    (base / 'Velour' / 'made-by-the-check').touch()
                raise ValueError('a failed check')
        self.assert_originals()

    def test_an_installed_app_of_either_name_stops_the_check(self):
        with patch.object(verify_m6_package, 'uninstall_entry', return_value=None):
            verify_m6_package.require_not_installed()
            (self.local / 'Programs' / 'Hushframe').mkdir(parents=True)
            with self.assertRaisesRegex(AssertionError, 'Hushframe is installed'):
                verify_m6_package.require_not_installed()


if __name__ == '__main__':
    unittest.main()
