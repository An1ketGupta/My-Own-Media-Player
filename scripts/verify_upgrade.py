"""Version-to-version upgrade check with two installers on this machine. Windows only.

Not a clean-machine certification. Steps:
  1. Silent per-user install of the OLD installer; launch it once so it creates its state.
  2. Add a marker playlist to its per-user database (as a person saving one would).
  3. Silent install of the NEW installer: the uninstall entry and executable report the new
     version, the engine initializes, and the state files are byte-for-byte unchanged. When OLD has
     the app's earlier name, Hushframe, its program, shortcut and uninstall entry must be gone.
  4. Launch the new version: the marker playlist survives its startup, any migration, and the move
     of the data folder to the new name.
  5. Silent uninstall: application files go, user state stays.
The person's own data folders are renamed first and put back afterwards, so their settings, history
and playlists are never read or changed. Close every window of the app before running it; otherwise
the check stops before changing anything. Results go to .build/upgrade-*/summary.json.

    python scripts/verify_upgrade.py --old <folder>/Hushframe-0.1.0-alpha.1-x64-setup.exe \\
        --new <folder>/Velour-0.1.0-alpha.2-x64-setup.exe
"""
import argparse
from contextlib import closing
import json
import os
from pathlib import Path
import sqlite3
import subprocess
import time
import uuid

from verify_m6_package import (EARLIER, PRODUCT, ROOT, normal_launch, person_state_aside, programs_folder,
                               require_not_installed, run, sha256, shortcut_path, uninstall_entry,
                               wait_for_removal)

MARKER = 'Upgrade check marker'


def state_paths(product):
    return (Path(os.environ['LOCALAPPDATA']) / product / 'player.sqlite3',
            Path(os.environ['APPDATA']) / product / 'settings.toml')


def snapshot(product):
    return {str(p): sha256(p) for p in state_paths(product) if p.exists()}


def check(old, new, elsewhere, summary):
    before_name = old.name.split('-')[0]
    assert before_name in (PRODUCT, EARLIER), f'Unknown product in {old.name}'
    renamed = before_name != PRODUCT
    target, exe = programs_folder(), programs_folder() / f'{PRODUCT.lower()}.exe'
    old_exe = programs_folder(before_name) / f'{before_name.lower()}.exe'

    code = subprocess.run([str(old), '/S'], timeout=300).returncode
    summary['old']['install'] = {'code': code, 'entry': uninstall_entry(before_name),
                                 'help': run([old_exe, '--help'], elsewhere)['stdout'].splitlines()[:1]}
    summary['old']['launch'] = normal_launch(old_exe, elsewhere)
    old_database, old_settings = state_paths(before_name)
    assert old_database.exists(), 'The old version did not create its database'
    # `closing`: a sqlite3 context manager only commits; an open handle would block cleanup.
    with closing(sqlite3.connect(old_database)) as db, db:
        now = int(time.time() * 1000)
        db.execute('INSERT INTO playlist (name, revision, created_ms, updated_ms) VALUES (?, 1, ?, ?)',
                   (MARKER, now, now))
        summary['old']['schema_version'] = db.execute('PRAGMA user_version').fetchone()[0]
    settings_existed = old_settings.exists()
    before = snapshot(before_name)

    code = subprocess.run([str(new), '/S'], timeout=300).returncode
    entry = uninstall_entry()
    summary['new']['install'] = {
        'code': code, 'entry': entry,
        'help': run([exe, '--help'], elsewhere)['stdout'].splitlines()[:1],
        'check_engine': run([exe, '--check-engine'], elsewhere)['code'],
        'state_unchanged_by_installer': snapshot(before_name) == before, 'state_files': len(before),
        'earlier_app_removed': not renamed or not (
            programs_folder(before_name).exists() or shortcut_path(before_name).exists()
            or uninstall_entry(before_name))}
    summary['new']['launch'] = normal_launch(exe, elsewhere)
    database, settings = state_paths(PRODUCT)
    assert database.exists(), 'The new version has no database under its own name'
    with closing(sqlite3.connect(database)) as db:
        summary['new']['marker_playlist_kept'] = db.execute(
            'SELECT COUNT(*) FROM playlist WHERE name = ?', (MARKER,)).fetchone()[0] == 1
        summary['new']['schema_version'] = db.execute('PRAGMA user_version').fetchone()[0]
    summary['new']['state_in_one_place'] = not renamed or not any(p.parent.exists() for p in state_paths(before_name))

    code = subprocess.run([str(target / 'Uninstall.exe'), '/S'], timeout=300).returncode
    summary['uninstall'] = {'code': code, 'executable_removed': wait_for_removal(exe),
                            'directory_removed': wait_for_removal(target),
                            'entry_removed': uninstall_entry() is None,
                            'user_state_kept': database.exists() and (settings.exists() or not settings_existed)}
    checks = [summary['old']['install']['code'] == 0, summary['new']['install']['code'] == 0,
              summary['new']['install']['check_engine'] == 0,
              summary['new']['install']['state_unchanged_by_installer'],
              summary['new']['install']['earlier_app_removed'],
              summary['new']['marker_playlist_kept'], summary['new']['state_in_one_place'],
              summary['new']['schema_version'] >= summary['old']['schema_version'],
              (entry or {}).get('DisplayVersion', '') in new.name,
              summary['uninstall']['code'] == 0,
              all(v for k, v in summary['uninstall'].items() if k != 'code')]
    summary['checks'] = checks
    summary['status'] = 'passed' if all(checks) else 'failed'


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--old', type=Path, required=True, help='older setup.exe')
    parser.add_argument('--new', type=Path, required=True, help='newer setup.exe')
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows only'
    old, new = args.old.resolve(), args.new.resolve()
    assert old.is_file() and new.is_file(), 'Both installers are required'
    require_not_installed()

    output = ROOT / '.build' / ('upgrade-' + uuid.uuid4().hex[:8])
    elsewhere = output / 'cwd'
    elsewhere.mkdir(parents=True)
    summary = {'old': {'installer': old.name, 'sha256': sha256(old)},
               'new': {'installer': new.name, 'sha256': sha256(new)}, 'status': 'incomplete',
               'person_state_restored': False,
               'limits': 'Development machine, silent installs only; interactive installer pages and a clean '
                         'machine are separate manual checks.'}
    try:
        with person_state_aside(output.name) as moved:
            summary['person_state_moved_aside'] = moved
            check(old, new, elsewhere, summary)
        summary['person_state_restored'] = True
    finally:
        (output / 'summary.json').write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding='utf-8')
        print('Evidence: ' + str(output / 'summary.json'), flush=True)


if __name__ == '__main__':
    main()
