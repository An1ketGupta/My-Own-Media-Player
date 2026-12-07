"""Regression tests for the Windows upgrade verifier's state backup."""
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

if os.name == 'nt':
    import verify_upgrade


@unittest.skipUnless(os.name == 'nt', 'Windows upgrade verifier')
class UpgradeBackupTests(unittest.TestCase):
    def test_partial_backup_failure_preserves_originals(self):
        with TemporaryDirectory() as directory:
            root = Path(directory)
            local, roaming = root / 'Local', root / 'Roaming'
            database = local / 'Hushframe' / 'player.sqlite3'
            settings = roaming / 'Hushframe' / 'settings.toml'
            for path in (database, settings):
                path.parent.mkdir(parents=True)
                path.write_text(path.name, encoding='utf-8')
            installer = root / 'unused.exe'
            installer.touch()
            original_move = verify_upgrade.shutil.move

            def move(source, destination):
                if Path(source) == settings:
                    raise PermissionError('Simulated failure backing up preferences')
                return original_move(source, destination)

            arguments = ['verify_upgrade.py', '--old', str(installer), '--new', str(installer)]
            with (
                patch.dict(os.environ, {'LOCALAPPDATA': str(local), 'APPDATA': str(roaming)}),
                patch.object(sys, 'argv', arguments),
                patch.object(verify_upgrade, 'ROOT', root),
                patch.object(verify_upgrade, 'uninstall_entry', return_value=None),
                patch.object(verify_upgrade.shutil, 'move', side_effect=move),
                patch.object(subprocess, 'run') as launch,
                self.assertRaises(PermissionError),
            ):
                verify_upgrade.main()

            launch.assert_not_called()
            self.assertEqual(database.read_text(encoding='utf-8'), database.name)
            self.assertEqual(settings.read_text(encoding='utf-8'), settings.name)


if __name__ == '__main__':
    unittest.main()
