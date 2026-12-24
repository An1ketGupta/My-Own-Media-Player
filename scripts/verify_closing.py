"""Close the real program many times and check that nothing is lost and nothing hangs.

Developer checks close step by step, so this uses ordinary runs with their own data folder. Player windows open and
close on screen with the sound at zero. Do not use the computer meanwhile: a click can take the keyboard away.
"""
import argparse
import ctypes
import json
import os
import sqlite3
import statistics
import subprocess
import sys
import time
import uuid
from ctypes import wintypes
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
user32 = ctypes.WinDLL('user32')
SETTINGS = 'schema_version = 1\n\n[playback]\nvolume = 0.0\n\n[shortcuts]\nsnapshot = "F9"\n'
F9, SCAN = 0x78, 0x43


def window(pid):
    found = []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visit(hwnd, _):
        owner, area = wintypes.DWORD(), wintypes.RECT()
        user32.GetWindowThreadProcessId(wintypes.HWND(hwnd), ctypes.byref(owner))
        user32.GetWindowRect(wintypes.HWND(hwnd), ctypes.byref(area))
        if owner.value == pid and user32.IsWindowVisible(wintypes.HWND(hwnd)) and area.right - area.left > 250:
            found.append(hwnd)
        return True
    user32.EnumWindows(visit, 0)
    return found[0] if found else None


def session(program, data, seconds, media=None, snapshots=0):
    """Start, stay open for `seconds` after the window appears, optionally take snapshots, then close at once."""
    process = subprocess.Popen([str(program), '--data-dir', str(data), *([str(media)] if media else [])])
    deadline = time.time() + 15
    while not (hwnd := window(process.pid)) and time.time() < deadline and process.poll() is None:
        time.sleep(0.01)
    assert hwnd, 'No window appeared'
    time.sleep(seconds)
    for _ in range(snapshots):
        user32.PostMessageW(wintypes.HWND(hwnd), 0x0100, F9, 1 | SCAN << 16)
        user32.PostMessageW(wintypes.HWND(hwnd), 0x0101, F9, 1 | SCAN << 16 | 3 << 30)
        time.sleep(0.12)
    asked, begin = time.time(), time.perf_counter()
    user32.PostMessageW(wintypes.HWND(hwnd), 0x0010, 0, 0)
    try:
        code = process.wait(15)
    except subprocess.TimeoutExpired:
        process.kill()
        code = None
    return {'close_seconds': round(time.perf_counter() - begin, 3), 'code': code, 'asked': asked}


def saved(data):
    with sqlite3.connect(data / 'player.sqlite3') as db:
        assert db.execute('PRAGMA integrity_check').fetchone()[0] == 'ok'
        return {'queue': [row[0] for row in db.execute(
                    'SELECT path_display FROM queue_entry JOIN media ON media.id = media_id ORDER BY ordinal')],
                'progress': db.execute('SELECT position_ms, updated_ms FROM playback_progress').fetchone()}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--program', type=Path, required=True, help='velour.exe beside its runtime folder')
    parser.add_argument('--repeats', type=int, default=20)
    args = parser.parse_args()
    assert os.name == 'nt'
    output = ROOT / '.build' / ('closing-' + uuid.uuid4().hex[:8])
    data = output / 'data'
    data.mkdir(parents=True)
    (data / 'settings.toml').write_text(SETTINGS, encoding='utf-8')
    video = output / 'clip ü 日本.mp4'
    subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=1280x720:r=30:d=300',
                    '-f', 'lavfi', '-i', 'sine=frequency=440:duration=300', '-c:v', 'libx264', '-preset', 'ultrafast',
                    '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest', str(video)], check=True)
    checks, sessions = {}, []

    def keep(kind, result):
        sessions.append(result | {'kind': kind})
        assert result['code'] == 0, f'{kind}: did not close by itself {result}'
        return result

    # The place in the file is captured at the moment of closing, not only every five seconds.
    first = keep('playing', session(args.program, data, 13.0, video))
    state = saved(data)
    age = first['asked'] - state['progress'][1] / 1000
    checks['place'] = {'position_ms': state['progress'][0], 'saved_before_close_request_seconds': round(age, 2)}
    assert state['progress'][0] >= 10_000 and age < 0.3, checks['place']
    assert len(state['queue']) == 1 and state['queue'][0].endswith(video.name), state['queue']
    # Reopened: continues there, and the later place replaces the earlier one.
    keep('resumed', session(args.program, data, 3.0, video))
    later = saved(data)
    checks['resumed_position_ms'] = later['progress'][0]
    assert later['progress'][0] > state['progress'][0] + 1000, later
    # Without a file the queue is still there afterwards.
    keep('no file', session(args.program, data, 1.0))
    assert saved(data)['queue'] == state['queue']
    settings = (data / 'settings.toml').read_text(encoding='utf-8')
    assert 'volume = 0.0' in settings and 'snapshot = "F9"' in settings, settings
    # Closing right after asking for snapshots still saves each of them, whole.
    pictures = data / 'Snapshots'
    for _ in range(4):
        keep('snapshot', session(args.program, data, 2.0, video, snapshots=2))
    files = sorted(pictures.iterdir()) if pictures.exists() else []
    for file in files:
        with Image.open(file) as picture:
            picture.load()
    checks['whole_snapshots'] = len(files)
    assert len(files) == 8, f'Only {len(files)} of 8 snapshots were saved; was the computer in use?'
    # Any moment: before the engine is ready, while loading, and during playback.
    for index in range(args.repeats):
        keep('any moment', session(args.program, data, (0.0, 0.1, 0.25, 0.45, 0.7, 1.2)[index % 6], video))
    saved(data)
    playing = [s['close_seconds'] for s in sessions if s['kind'] in ('playing', 'resumed')]
    everything = [s['close_seconds'] for s in sessions if s['kind'] != 'snapshot']
    checks['close_seconds'] = {'playing': playing, 'median': statistics.median(everything), 'slowest': max(everything),
                               'snapshot': [s['close_seconds'] for s in sessions if s['kind'] == 'snapshot']}
    for item in sessions:
        item.pop('asked')
    (output / 'summary.json').write_text(json.dumps({'status': 'completed', 'checks': checks, 'sessions': sessions},
                                                    indent=2), encoding='utf-8')
    video.unlink()
    print(json.dumps(checks, indent=2))
    print(f'{len(sessions)} closes, evidence: {output / "summary.json"}')


if __name__ == '__main__':
    sys.exit(main())
