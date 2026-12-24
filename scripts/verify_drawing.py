"""Check that decoded frames reach the window unchanged, with and without copying them first.

Every picture is compared with the same moment decoded by the processor (`--software`), and lines
at known heights must appear where they belong. Then files of both kinds follow each other in one
window, and a 4K picture is adjusted, resized, minimized and closed.
"""
import argparse
import ctypes
import json
import random
import subprocess
import time
import uuid
from concurrent.futures import ThreadPoolExecutor
from ctypes import wintypes
from pathlib import Path

import numpy as np

ROOT = Path(__file__).resolve().parents[1]
user32 = ctypes.WinDLL('user32')
HDR = 'colorprim=bt2020:transfer=smpte2084:colormatrix=bt2020nc:max-cll=1000,400:repeat-headers=1:log-level=error'
SMALL = ('small.mp4', 'ten.mkv')
LARGE = ('large.mp4', 'hdr.mkv')
# Decoders work in blocks, so most of these sizes get rows that must not be seen.
LINES = {'h264': ('1920x1080', '3840x1608', '640x360'), 'hevc': ('1920x1080', '3840x2160')}


def make(directory):
    def video(name, size, seconds, *options, sound=False):
        subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-f', 'lavfi', '-i',
                        f'testsrc2=s={size}:r=30:d={seconds}', *(['-f', 'lavfi', '-i', f'sine=d={seconds}'] if sound else []),
                        *options, str(directory / name)], check=True)
    h264 = ['-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p']
    video('small.mp4', '1920x1080', 20, *h264, sound=True)
    video('short.mp4', '1920x1080', 4, *h264)
    video('ten.mkv', '1920x1080', 20, '-c:v', 'libx265', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p10le',
          '-x265-params', 'log-level=error')
    video('large.mp4', '3840x2160', 20, *h264, sound=True)
    video('hdr.mkv', '3840x2160', 8, '-c:v', 'libx265', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p10le',
          '-x265-params', HDR)
    for codec, sizes in LINES.items():
        for size in sizes:
            encoder = ['libx264'] if codec == 'h264' else ['libx265', '-x265-params', 'log-level=error']
            # A white line, a 120th of the height, at each eighth.
            subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-f', 'lavfi', '-i', f'color=black:s={size}:r=30:d=6',
                            '-vf', ','.join(f'drawbox=0:ih*{i}/8-ih/240:iw:ih/120:white:fill' for i in range(1, 8)),
                            '-c:v', *encoder, '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', str(directory / f'lines-{codec}-{size}.mkv')],
                           check=True)
    subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-f', 'lavfi', '-i', 'sine=d=20',
                    str(directory / 'song.mp3')], check=True)
    (directory / 'words.srt').write_text('1\n00:00:00,000 --> 00:00:19,000\nWords on the picture\n', encoding='utf-8')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/velour.exe')
    parser.add_argument('--closes', type=int, default=30)
    parser.add_argument('--evidence', type=Path)
    args = parser.parse_args()
    output = ROOT / '.build' / ('drawing-' + uuid.uuid4().hex[:8])
    output.mkdir(parents=True)
    make(output)

    def run(name, steps, *files, options=(), during=None):
        steps = [*steps, (steps[-1][0] + 0.4, 'close', {})]
        script = output / f'{name}.json'
        script.write_text(json.dumps({'output': str(output / name), 'steps': [
            {'at': round(at, 3), 'action': action, **values} for at, action, values in steps]}), encoding='utf-8')
        process = subprocess.Popen(
            [str(args.binary.resolve()), '--runtime-dir', str(ROOT / 'runtime/mpv'), '--data-dir', str(output / f'{name}-data'),
             '--verify-interface', str(script), *options, *(str(output / f) for f in files)],
            creationflags=subprocess.CREATE_NO_WINDOW)
        try:
            if during:
                during(process.pid)
            assert process.wait(60) == 0, f'{name}: exit code {process.returncode}'
        finally:
            if process.poll() is None:
                process.kill()
        report = json.loads((output / name / 'report.json').read_text(encoding='utf-8'))
        assert report['completed_steps'] == report['expected_steps'], f'{name}: not every step ran'
        records = {r['name']: r for r in report['records'] if 'phase' in r}
        assert not any(r['error'] or r['warning'] for r in records.values()), f'{name}: {records}'
        pictures = {c['name']: np.frombuffer((output / name / f'{c["name"]}.rgba').read_bytes(), np.uint8)
                    .reshape(c['height'], c['width'], 4)[..., :3].astype(int) for c in report['captures']}
        return records, pictures

    def still(at, name):
        """Pause and go to one exact place, then keep the picture."""
        return [(at, 'key', {'key': 'Space'}), (at + 0.2, 'seek', {'seconds': 1.0}),
                (at + 1.3, 'record', {'name': name}), (at + 1.4, 'capture', {'name': name})]

    def alone(name, *options):
        return run(f'alone-{name.split(".")[0]}{"-software" if options else ""}', still(1.6, 'a'), name, options=options)

    def middle(picture):
        """Without the title, controls and the edges of the window."""
        height, width = picture.shape[:2]
        return picture[int(height * .14):int(height * .68), int(width * .05):int(width * .95)]

    def blocks(picture):
        height, width = (n // 16 * 16 for n in picture.shape[:2])
        return picture[:height, :width].reshape(height // 16, 16, width // 16, 16, 3).mean((1, 3))

    def compare(first, second):
        a, b = middle(first), middle(second)
        assert a.shape == b.shape, (a.shape, b.shape)
        return {'mean': round(float(np.abs(a - b).mean()), 2),
                'median_block': round(float(np.median(np.abs(blocks(a) - blocks(b)))), 2),
                'brightness': [round(float(a.mean()), 1), round(float(b.mean()), 1)]}

    def on_card(record):
        return record['decoder'] == 'd3d11va'

    def lines(picture):
        """Heights of the lines, left of the controls, in parts of the window's height."""
        rows = np.where(picture[:, int(picture.shape[1] * .1)].min(1) > 128)[0]
        return [float(g.mean() + .5) / picture.shape[0] for g in np.split(rows, np.where(np.diff(rows) > 1)[0] + 1)]

    checks = {}
    with ThreadPoolExecutor(3) as pool:
        jobs = {(n, o): pool.submit(alone, n, *o) for n in SMALL + LARGE for o in ((), ('--software',))}
        marked = {f'{c}-{s}': pool.submit(alone, f'lines-{c}-{s}.mkv') for c, sizes in LINES.items() for s in sizes}
        single = {n: jobs[n, ()].result() for n in SMALL + LARGE}
        plain = {n: jobs[n, ('--software',)].result() for n in SMALL + LARGE}
    for name in SMALL + LARGE:
        assert on_card(single[name][0]['a']), f'{name}: {single[name][0]["a"]["decoder"]}'
        assert plain[name][0]['a']['decoder'] == 'no', name
        found = checks[name] = compare(single[name][1]['a'], plain[name][1]['a'])
        assert found['mean'] <= 1.5 and abs(np.subtract(*found['brightness'])) <= 1, (name, found)
    for name, job in marked.items():
        records, pictures = job.result()
        assert on_card(records['a']), (name, records['a']['decoder'])
        picture = pictures['a']
        height, width = picture.shape[:2]
        columns, rows = map(int, name.split('-')[1].split('x'))
        # The picture is centered. The controls cover some of its lines, but not at this side.
        edges = 20 * width / 1100  # 10 points at each side of the window
        part = min(height - edges, (width - edges) * rows / columns) / height
        expected = [.5 + (i / 8 - .5) * part for i in range(1, 8)]
        found = lines(picture)
        nearest = [min(abs(e - f) for f in found) * height for e in expected]
        checks[f'lines_{name}'] = {'largest_error_in_pixels': round(max(nearest), 2)}
        # Lines start at whole rows of the video, half a row off at most.
        assert max(nearest) <= max(1, .5 + .5 * part * height / rows), (name, expected, found)

    # One window plays all of them in turn, and each looks the same as alone.
    order = ['small.mp4', 'large.mp4', 'ten.mkv', 'hdr.mkv', 'large.mp4', 'song.mp3', 'large.mp4', 'small.mp4']
    steps, at = [], 1.5
    for i, name in enumerate(order):
        steps += [(at, 'play_files', {'paths': [str(output / name)]}), *still(at + 1.2, f's{i}')]
        at += 3.0
    records, pictures = run('row', steps)
    for i, name in enumerate(order):
        record = records[f's{i}']
        assert record['media'] == name and record['phase'] == 'Ready', record
        if name.endswith('mp3'):
            continue
        assert on_card(record), (i, name, record['decoder'])
        found = compare(pictures[f's{i}'], single[name][1]['a'])
        assert found['mean'] <= 0.1, (i, name, found)
    checks['files_in_a_row'] = len(order)

    # Adjustments reach a 4K picture, with the same result as with the processor's frames.
    changes = {'colors': {'colors': [20, 10, 0, 0, 0]}, 'turned': {'turns': 1}, 'mirrored': {'flip': [True, False]},
               'sharp': {'sharpen': 60}, 'smooth': {'smooth': True}}
    steps, at = still(1.6, 'none'), 3.4
    for name, values in changes.items():
        steps += [(at, 'picture', values), (at + 1.2, 'record', {'name': name}), (at + 1.3, 'capture', {'name': name})]
        at += 1.6
    steps += [(at, 'picture', {}), (at + 1.2, 'capture', {'name': 'back'}),
              (at + 1.4, 'subtitle', {'path': str(output / 'words.srt')}), (at + 2.6, 'capture', {'name': 'words'})]
    with ThreadPoolExecutor(2) as pool:
        first, second = pool.map(lambda o: run('adjust' + ('-software' if o else ''), steps, 'large.mp4', options=o), ((), ('--software',)))
    for name in [*changes, 'words']:
        found = checks[f'4k_{name}'] = compare(first[1][name], second[1][name])
        assert found['median_block'] <= 2 and abs(np.subtract(*found['brightness'])) <= 2, (name, found)
        if name not in ('smooth', 'words'):
            assert compare(first[1][name], first[1]['none'])['mean'] > 0.2, f'{name} changed nothing'
    assert np.abs(first[1]['words'] - first[1]['back']).max() > 100, 'No subtitles were drawn'
    assert compare(first[1]['back'], first[1]['none'])['mean'] <= 0.1, 'The picture did not return to normal'

    # The picture follows the window's size.
    steps, at = still(1.6, 'start'), 3.4
    for name, action, values in (('smaller', 'size', {'width': 700, 'height': 500}), ('larger', 'size', {'width': 1200, 'height': 760}),
                                 ('full', 'command', {'id': 'fullscreen'}), ('left', 'command', {'id': 'fullscreen'}),
                                 ('mini', 'command', {'id': 'mini_view'}), ('normal', 'command', {'id': 'mini_view'})):
        steps += [(at, action, values), (at + 1.2, 'record', {'name': name}), (at + 1.3, 'capture', {'name': name})]
        at += 1.6
    records, pictures = run('sizes', steps, 'large.mp4')
    assert all(on_card(r) for r in records.values())
    sizes = {name: list(p.shape[1::-1]) for name, p in pictures.items()}
    assert len({tuple(s) for s in sizes.values()}) >= 4, sizes
    middles = {name: float(p[p.shape[0] // 3:p.shape[0] // 2].mean()) for name, p in pictures.items()}
    assert all(m > 60 for m in middles.values()), middles
    checks['window_sizes'] = sizes

    # Another kind of file begins while the window is minimized.
    def minimize(pid):
        time.sleep(3)

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def visit(hwnd, _):
            owner = wintypes.DWORD()
            user32.GetWindowThreadProcessId(wintypes.HWND(hwnd), ctypes.byref(owner))
            if owner.value == pid and user32.IsWindowVisible(wintypes.HWND(hwnd)):
                user32.ShowWindow(wintypes.HWND(hwnd), 6)
            return True
        user32.EnumWindows(visit, 0)
    records, pictures = run('minimized', [
        (0.6, 'play_files', {'paths': [str(output / 'short.mp4'), str(output / 'hdr.mkv')]}),
        (8.0, 'record', {'name': 'after'}), (8.4, 'capture', {'name': 'after'})], during=minimize)
    assert records['after']['media'] == 'hdr.mkv' and records['after']['position'] > 0.5, records
    assert pictures['after'].mean() > 40, 'Nothing is drawn after the window is restored'
    checks['minimized'] = {'position': records['after']['position'], 'decoder': records['after']['decoder']}

    # Closing at any moment ends the program, also while the next file needs the other way.
    def closing(i):
        moment = random.Random(i).uniform(0.3, 2.0)
        first = 'small.mp4' if i % 2 else 'large.mp4'
        begin = time.perf_counter()
        run(f'close{i}', [(1.0, 'play_files', {'paths': [str(output / first)]}),
                          (1.6, 'play_files', {'paths': [str(output / ('hdr.mkv' if i % 2 else 'ten.mkv'))]}),
                          (1.6 + moment - 0.3, 'record', {'name': 'r'})])
        return time.perf_counter() - begin
    with ThreadPoolExecutor(3) as pool:
        checks['closes'] = len(list(pool.map(closing, range(args.closes))))

    result = json.dumps({'schema_version': 1, 'status': 'passed', 'checks': checks}, indent=1)
    if args.evidence:
        args.evidence.write_text(result + '\n', encoding='utf-8')
    print(result)


if __name__ == '__main__':
    main()
