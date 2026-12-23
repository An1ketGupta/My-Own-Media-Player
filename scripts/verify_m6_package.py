"""M6 package checks on this machine (best effort; not a clean-machine certification). Windows only.

Uses the artifacts from scripts/package_windows.py. Steps:
  1. Extract the portable ZIP under a directory with spaces and non-ASCII characters.
  2. From an unrelated working directory with PATH reduced to System32, run --check-engine (runtime
     must resolve beside the executable), then play generated media and an SRT through the probe.
  3. Missing and corrupted engine copies must fail with the product message, not crash.
  4. A future-schema database must be preserved byte-for-byte and reported.
  5. A normal launch must write state only to %APPDATA%/%LOCALAPPDATA%\\Hushframe.
  6. Installer: silent per-user install, launch check, reinstall over it (state kept), silent
     uninstall (files, shortcut and uninstall entry removed; user state kept).
Results: .build/m6-package-*/summary.json. Standard library plus ffmpeg.
"""
import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
import os
from pathlib import Path
import shutil
import sqlite3
import subprocess
import time
import uuid
import winreg
import zipfile

ROOT = Path(__file__).resolve().parent.parent
PRODUCT = 'Hushframe'
UNINSTALL_KEY = r'Software\Microsoft\Windows\CurrentVersion\Uninstall\Hushframe'
user32 = ctypes.WinDLL('user32', use_last_error=True)


def sha256(path):
    return hashlib.sha256(Path(path).read_bytes()).hexdigest()


def clean_env():
    system = os.environ.get('SystemRoot', r'C:\Windows')
    keep = {k: v for k, v in os.environ.items()
            if k.upper() in ('SYSTEMROOT', 'WINDIR', 'TEMP', 'TMP', 'USERPROFILE', 'APPDATA', 'LOCALAPPDATA',
                             'HOMEDRIVE', 'HOMEPATH', 'USERNAME', 'COMPUTERNAME', 'PROGRAMDATA', 'SYSTEMDRIVE',
                             'NUMBER_OF_PROCESSORS', 'PROCESSOR_ARCHITECTURE', 'OS', 'PATHEXT')}
    keep['PATH'] = os.pathsep.join([str(Path(system) / 'System32'), system])
    return keep


def run(command, cwd, timeout=120):
    result = subprocess.run([str(c) for c in command], cwd=cwd, env=clean_env(), capture_output=True,
                            text=True, encoding='utf-8', errors='replace', timeout=timeout,
                            creationflags=subprocess.CREATE_NO_WINDOW)
    return {'code': result.returncode, 'stdout': result.stdout.strip(), 'stderr': result.stderr.strip()}


def probe(executable, cwd, directory, steps, data=None):
    directory.mkdir(parents=True)
    script = directory / 'script.json'
    script.write_text(json.dumps({'output': str(directory / 'probe'), 'steps': steps}), encoding='utf-8')
    command = [executable, *(['--data-dir', data] if data else []), '--verify-interface', script]
    result = run(command, cwd, timeout=steps[-1]['at'] + 60)
    report_path = directory / 'probe' / 'report.json'
    result['report'] = json.loads(report_path.read_text(encoding='utf-8')) if report_path.exists() else None
    return result


def close_windows_of(pid):
    """Post WM_CLOSE to the process's top-level windows, as the title-bar close would."""
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visit(hwnd, _):
        owner = wintypes.DWORD()
        user32.GetWindowThreadProcessId(hwnd, ctypes.byref(owner))
        if owner.value == pid and user32.IsWindowVisible(hwnd):
            found.append(hwnd)
        return True
    user32.EnumWindows(visit, 0)
    for hwnd in found:
        user32.PostMessageW(hwnd, 0x0010, 0, 0)
    return len(found)


def opens_console(executable):
    """True when Windows would open a console window beside the program (PE subsystem 3)."""
    data = Path(executable).read_bytes()[:4096]
    header = int.from_bytes(data[60:64], 'little')
    return int.from_bytes(data[header + 92:header + 94], 'little') != 2


def normal_launch(executable, cwd, seconds=5):
    process = subprocess.Popen([str(executable)], cwd=cwd, env=clean_env(), stdout=subprocess.DEVNULL,
                               stderr=subprocess.DEVNULL)
    time.sleep(seconds)
    windows = close_windows_of(process.pid)
    try:
        code = process.wait(timeout=20)
    except subprocess.TimeoutExpired:
        process.kill()
        code = None
    return {'windows_closed': windows, 'exit_code': code}


def tree(directory):
    return sorted(str(p.relative_to(directory)) for p in Path(directory).rglob('*'))


def uninstall_entry():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, UNINSTALL_KEY) as key:
            return {name: winreg.QueryValueEx(key, name)[0]
                    for name in ('DisplayName', 'DisplayVersion', 'InstallLocation', 'UninstallString')}
    except FileNotFoundError:
        return None


def wait_for_removal(path, seconds=60):
    deadline = time.time() + seconds
    while time.time() < deadline and Path(path).exists():
        time.sleep(0.5)
    return not Path(path).exists()


def check_occupied_destination(installer, output):
    target = output / 'occupied destination'
    sentinel = target / 'runtime' / 'unrelated.txt'
    sentinel.parent.mkdir(parents=True)
    sentinel.write_text('Unrelated file', encoding='utf-8')
    before = sha256(sentinel)
    # NSIS requires /D last and unquoted, even when the destination contains spaces.
    command = subprocess.list2cmdline([str(installer), '/S']) + f' /D={target}'
    code = subprocess.run(command, timeout=120).returncode
    entry = uninstall_entry()
    uninstaller = target / 'Uninstall.exe'
    if uninstaller.is_file() and entry and Path(entry['InstallLocation']).resolve() == target.resolve():
        subprocess.run([str(uninstaller), '/S'], timeout=120, check=True)
        wait_for_removal(uninstaller)
    result = {'code': code, 'unrelated_file_preserved': sentinel.is_file() and sha256(sentinel) == before,
              'registered': entry is not None}
    assert code != 0 and result['unrelated_file_preserved'] and entry is None, result
    return result


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--package-dir', type=Path, help='.build/package/<version> (default: newest)')
    parser.add_argument('--skip-installer', action='store_true')
    args = parser.parse_args()
    assert os.name == 'nt'
    package = args.package_dir or max((ROOT / '.build' / 'package').iterdir(), key=lambda p: p.stat().st_mtime)
    archive = next(package.glob('*-x64.zip'))
    installer = next(package.glob('*-setup.exe'), None)
    output = ROOT / '.build' / ('m6-package-' + uuid.uuid4().hex[:8])
    output.mkdir(parents=True)
    checks = {}
    summary = {'status': 'incomplete', 'package': str(package),
                           'artifacts': {p.name: sha256(p) for p in package.iterdir() if p.is_file()},
                           'checks': checks,
                           'limits': ['Runs on the development machine, not a clean Windows install.',
                                      'Visual DPI, fullscreen, dialogs and drop are not exercised here.']}
    elsewhere = output / 'unrelated cwd'
    elsewhere.mkdir()
    try:
        # 1-2. Portable ZIP in an awkward path, no PATH help.
        portable_root = output / 'Portable Ünïcode 日本 test'
        with zipfile.ZipFile(archive) as handle:
            handle.extractall(portable_root)
        exe = portable_root / PRODUCT / 'hushframe.exe'
        checks['zip_layout'] = tree(portable_root / PRODUCT)[:12]
        assert not opens_console(exe), 'Starting the app would open a console window'
        checks['no_console_window'] = True
        checks['zip_check_engine'] = run([exe, '--check-engine'], elsewhere)
        media = output / 'media ü 日本'
        media.mkdir()
        video = media / 'clip ü.mp4'
        subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-f', 'lavfi', '-i',
                        'testsrc2=s=1280x720:r=30:d=12', '-f', 'lavfi', '-i', 'sine=frequency=440:duration=12',
                        '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest', str(video)], check=True)
        subtitle = media / 'clip ü.srt'
        subtitle.write_text('1\n00:00:00,500 --> 00:00:10,000\nPackaged subtitle ü 日本\n', encoding='utf-8')
        played = probe(exe, elsewhere, output / 'zip-play', [
            dict(at=2.0, action='open_with', path=str(video), subtitles=[str(subtitle)], measure='frame', label='open'),
            dict(at=6.0, action='record', name='playing'), dict(at=6.5, action='close')], data=output / 'zip-data')
        record = (played['report'] or {}).get('records', [{}])[0]
        checks['zip_playback'] = {'code': played['code'], 'phase': record.get('phase'), 'position': record.get('position'),
                                  'decoder': record.get('decoder'), 'error': record.get('error'),
                                  'subtitle_selected': [t['label'] for t in record.get('tracks', [])
                                                        if t['kind'] == 'Subtitle' and t['selected']]}
        # 3. Missing / corrupt engine.
        broken = output / 'broken engine'
        shutil.copytree(portable_root / PRODUCT, broken / 'missing')
        shutil.rmtree(broken / 'missing' / 'runtime')
        checks['missing_runtime'] = run([broken / 'missing' / 'hushframe.exe', '--check-engine'], elsewhere)
        shutil.copytree(portable_root / PRODUCT, broken / 'corrupt')
        dll = broken / 'corrupt' / 'runtime' / 'mpv' / 'libmpv-2.dll'
        with open(dll, 'r+b') as handle:
            handle.seek(4096)
            handle.write(b'\0' * 64)
        checks['corrupt_runtime'] = run([broken / 'corrupt' / 'hushframe.exe', '--check-engine'], elsewhere)
        # 4. Future schema preserved.
        future = output / 'future-data'
        future.mkdir()
        with sqlite3.connect(future / 'player.sqlite3') as connection:
            connection.execute('PRAGMA user_version = 999')
            connection.execute('CREATE TABLE newer_app (value TEXT)')
        before = sha256(future / 'player.sqlite3')
        result = probe(exe, elsewhere, output / 'future-play', [dict(at=3.0, action='record', name='state'),
                                                                 dict(at=3.3, action='close')], data=future)
        state = (result['report'] or {}).get('records', [{}])[0]
        checks['future_schema'] = {'code': result['code'], 'unchanged': sha256(future / 'player.sqlite3') == before,
                                   'warning': state.get('warning'), 'storage_started': state.get('storage_started')}
        assert checks['future_schema']['unchanged'] and 'newer version' in (state.get('warning') or ''), checks['future_schema']
        # 5. Normal launch writes only to per-user application data.
        appdata = Path(os.environ['APPDATA']) / PRODUCT
        localdata = Path(os.environ['LOCALAPPDATA']) / PRODUCT
        existed = {'appdata': appdata.exists(), 'localappdata': localdata.exists()}
        bundle_before = tree(portable_root / PRODUCT)
        launch = normal_launch(exe, elsewhere)
        checks['normal_launch'] = launch | {'appdata_existed_before': existed,
                                            'localappdata_after': tree(localdata) if localdata.exists() else None,
                                            'bundle_unchanged': tree(portable_root / PRODUCT) == bundle_before,
                                            'cwd_unchanged': tree(elsewhere) == []}
        # 6. Installer.
        if installer and not args.skip_installer:
            target = Path(os.environ['LOCALAPPDATA']) / 'Programs' / PRODUCT
            shortcut = Path(os.environ['APPDATA']) / 'Microsoft' / 'Windows' / 'Start Menu' / 'Programs' / f'{PRODUCT}.lnk'
            assert not target.exists(), f'{target} already exists; uninstall first'
            assert uninstall_entry() is None and not shortcut.exists(), 'Existing Hushframe registration or shortcut'
            checks['occupied_destination'] = check_occupied_destination(installer, output)
            first = subprocess.run([str(installer), '/S'], timeout=300).returncode
            installed = {'code': first, 'files': len(tree(target)) if target.exists() else 0,
                         'shortcut': shortcut.exists(), 'entry': uninstall_entry()}
            installed['check_engine'] = run([target / 'hushframe.exe', '--check-engine'], elsewhere)
            installed['normal_launch'] = normal_launch(target / 'hushframe.exe', elsewhere)
            state_files = {str(p): sha256(p) for p in list(localdata.rglob('player.sqlite3')) +
                           list(appdata.rglob('settings.toml'))}
            again = subprocess.run([str(installer), '/S'], timeout=300).returncode
            installed['reinstall'] = {'code': again, 'state_preserved': all(
                Path(p).exists() and sha256(p) == h for p, h in state_files.items()), 'state_files': len(state_files),
                'check_engine': run([target / 'hushframe.exe', '--check-engine'], elsewhere)['code']}
            uninstall = subprocess.run([str(target / 'Uninstall.exe'), '/S'], timeout=300).returncode
            removed = wait_for_removal(target / 'hushframe.exe')
            wait_for_removal(target)
            installed['uninstall'] = {'code': uninstall, 'executable_removed': removed,
                                      'directory_removed': not target.exists(),
                                      'shortcut_removed': not shortcut.exists(), 'entry_removed': uninstall_entry() is None,
                                      'user_state_kept': all(Path(p).exists() for p in state_files)}
            checks['installer'] = installed
        summary['status'] = 'completed'
    finally:
        (output / 'summary.json').write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding='utf-8')
        print('Evidence: ' + str(output / 'summary.json'), flush=True)


if __name__ == '__main__':
    main()
