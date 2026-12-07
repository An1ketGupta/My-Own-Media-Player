"""Version-to-version upgrade check with two installers on this machine. Windows only.

Not a clean-machine certification. Steps:
  1. Silent per-user install of the OLD installer; launch it once so it creates its state.
  2. Add a marker playlist to the real per-user database (as a person saving one would).
  3. Silent install of the NEW installer over it: the uninstall entry and executable report the
     new version, the engine initializes, and the state files are byte-for-byte unchanged.
  4. Launch the new version: the marker playlist survives its startup (and any migration).
  5. Silent uninstall: application files go, user state stays.
Existing per-user Hushframe state is moved aside first and restored afterwards, so the person's
own settings, history and playlists are never read or changed. Results go to
.build/upgrade-*/summary.json.

    python scripts/verify_upgrade.py --old .build/upgrade-test/old/Hushframe-0.1.0-alpha.1-x64-setup.exe \\
        --new .build/upgrade-test/new/Hushframe-0.1.0-alpha.2-x64-setup.exe
"""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import time
import uuid

from verify_m6_package import (PRODUCT, ROOT, normal_launch, run, sha256, uninstall_entry,
                               wait_for_removal)

MARKER = 'Upgrade check marker'


def state_paths():
    return (Path(os.environ['LOCALAPPDATA']) / PRODUCT / 'player.sqlite3',
            Path(os.environ['APPDATA']) / PRODUCT / 'settings.toml')


def snapshot():
    return {str(p): sha256(p) for p in state_paths() if p.exists()}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--old', type=Path, required=True, help='older setup.exe')
    parser.add_argument('--new', type=Path, required=True, help='newer setup.exe')
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows only'
    old, new = args.old.resolve(), args.new.resolve()
    assert old.is_file() and new.is_file(), 'Both installers are required'
    target = Path(os.environ['LOCALAPPDATA']) / 'Programs' / PRODUCT
    assert not target.exists() and uninstall_entry() is None, f'{PRODUCT} is installed; uninstall it first'

    output = ROOT / '.build' / ('upgrade-' + uuid.uuid4().hex[:8])
    output.mkdir(parents=True)
    elsewhere = output / 'cwd'
    elsewhere.mkdir()
    backup = output / 'person-state-backup'
    moved = []
    backup_complete = False
    summary = {'old': {'installer': old.name, 'sha256': sha256(old)},
               'new': {'installer': new.name, 'sha256': sha256(new)}, 'status': 'incomplete',
               'limits': 'Development machine, silent installs only; interactive installer pages and a clean '
                         'machine are separate manual checks.'}
    try:
        # Keep the person's own state out of the experiment.
        for directory in (Path(os.environ['LOCALAPPDATA']) / PRODUCT, Path(os.environ['APPDATA']) / PRODUCT):
            for name in ('player.sqlite3', 'player.sqlite3-wal', 'player.sqlite3-shm', 'settings.toml'):
                source = directory / name
                if source.exists():
                    destination = backup / directory.parent.name / name
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    shutil.move(str(source), str(destination))
                    moved.append((source, destination))
        backup_complete = True
        summary['person_state_moved_aside'] = len(moved)

        code = subprocess.run([str(old), '/S'], timeout=300).returncode
        exe = target / 'hushframe.exe'
        summary['old']['install'] = {'code': code, 'entry': uninstall_entry(),
                                     'help': run([exe, '--help'], elsewhere)['stdout'].splitlines()[:1]}
        summary['old']['launch'] = normal_launch(exe, elsewhere)
        database, settings = state_paths()
        assert database.exists(), 'The old version did not create its database'
        # `closing`: a sqlite3 context manager only commits; an open handle would block cleanup.
        with closing(sqlite3.connect(database)) as db, db:
            now = int(time.time() * 1000)
            db.execute('INSERT INTO playlist (name, revision, created_ms, updated_ms) VALUES (?, 1, ?, ?)',
                       (MARKER, now, now))
            summary['old']['schema_version'] = db.execute('PRAGMA user_version').fetchone()[0]
        settings_existed = settings.exists()
        before = snapshot()

        code = subprocess.run([str(new), '/S'], timeout=300).returncode
        entry = uninstall_entry()
        summary['new']['install'] = {
            'code': code, 'entry': entry,
            'help': run([exe, '--help'], elsewhere)['stdout'].splitlines()[:1],
            'check_engine': run([exe, '--check-engine'], elsewhere)['code'],
            'state_unchanged_by_installer': snapshot() == before, 'state_files': len(before)}
        summary['new']['launch'] = normal_launch(exe, elsewhere)
        with closing(sqlite3.connect(database)) as db:
            summary['new']['marker_playlist_kept'] = db.execute(
                'SELECT COUNT(*) FROM playlist WHERE name = ?', (MARKER,)).fetchone()[0] == 1
            summary['new']['schema_version'] = db.execute('PRAGMA user_version').fetchone()[0]

        code = subprocess.run([str(target / 'Uninstall.exe'), '/S'], timeout=300).returncode
        summary['uninstall'] = {'code': code, 'executable_removed': wait_for_removal(exe),
                                'directory_removed': wait_for_removal(target),
                                'entry_removed': uninstall_entry() is None,
                                'user_state_kept': database.exists() and (settings.exists() or not settings_existed)}
        checks = [summary['old']['install']['code'] == 0, summary['new']['install']['code'] == 0,
                  summary['new']['install']['check_engine'] == 0,
                  summary['new']['install']['state_unchanged_by_installer'],
                  summary['new']['marker_playlist_kept'],
                  summary['new']['schema_version'] >= summary['old']['schema_version'],
                  (entry or {}).get('DisplayVersion', '') in new.name,
                  summary['uninstall']['code'] == 0,
                  all(v for k, v in summary['uninstall'].items() if k != 'code')]
        summary['status'] = 'passed' if all(checks) else 'failed'
        summary['checks'] = checks
    finally:
        # Remove the experiment's state and put the person's own state back.
        cleanup_errors = []
        # A failed backup leaves real files at their original paths. Only clear paths
        # once every original has been moved aside and the experiment could create state.
        if backup_complete:
            for path in state_paths():
                for suffix in ('', '-wal', '-shm'):
                    candidate = Path(str(path) + suffix)
                    try:
                        candidate.unlink(missing_ok=True)
                    except OSError as error:
                        cleanup_errors.append(f'{candidate}: {error}')
        for source, destination in moved:
            try:
                source.parent.mkdir(parents=True, exist_ok=True)
                shutil.move(str(destination), str(source))
            except OSError as error:
                cleanup_errors.append(f'restore {source} from {destination}: {error}')
        summary['person_state_restored'] = all(source.exists() for source, _ in moved)
        summary['cleanup_errors'] = cleanup_errors
        if cleanup_errors:
            print('Restore your state manually from ' + str(backup), flush=True)
        (output / 'summary.json').write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding='utf-8')
        print('Evidence: ' + str(output / 'summary.json'), flush=True)


if __name__ == '__main__':
    main()
