"""Check the short wait between the first picture and the sound device, and the saved place of a file named at launch.

Input lands at several moments of that wait. Each session uses its own window and data folder.
"""
import argparse
import json
import os
import subprocess
import sys
import uuid
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OPEN = 1.5
MOMENTS = (0.1, 0.15, 0.2, 0.25, 0.3, 0.4, 0.5)


def make(directory):
    picture = ['-f', 'lavfi', '-i', 'testsrc2=s=1280x720:r=30:d=300']
    sound = ['-f', 'lavfi', '-i', 'sine=frequency=440:duration=300']
    video = ['-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p']
    for name, args in {'first ü 日本.mp4': [*picture, *sound, *video, '-c:a', 'aac', '-shortest'],
                       'silent.mp4': [*picture, *video],
                       'song.mp3': [*sound, '-c:a', 'libmp3lame']}.items():
        subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', *args, str(directory / name)], check=True)
    os.link(directory / 'first ü 日本.mp4', directory / 'second.mp4')


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/velour.exe')
    args = parser.parse_args()
    output = ROOT / '.build' / ('opening-' + uuid.uuid4().hex[:8])
    output.mkdir(parents=True)
    make(output)
    first, second, silent, song = (output / n for n in ('first ü 日本.mp4', 'second.mp4', 'silent.mp4', 'song.mp3'))

    def run(name, steps, files=(), data=None):
        steps = [*steps, (steps[-1][0] + 0.3, 'close', {})]
        script = output / f'{name}.json'
        script.write_text(json.dumps({'output': str(output / name), 'steps': [
            {'at': at, 'action': action, **values} for at, action, values in steps]}), encoding='utf-8')
        done = subprocess.run([str(args.binary.resolve()), '--runtime-dir', str(ROOT / 'runtime/mpv'), '--data-dir',
                               str(data or output / f'{name}-data'), '--verify-interface', str(script),
                               *map(str, files)], timeout=25, creationflags=subprocess.CREATE_NO_WINDOW)
        assert done.returncode == 0, f'{name}: exit code {done.returncode}'
        report = json.loads((output / name / 'report.json').read_text(encoding='utf-8'))
        assert report['completed_steps'] == report['expected_steps'], f'{name}: not every step ran'
        records = {r['name']: r for r in report['records']}
        assert not any(r['error'] or r['warning'] for r in records.values()), f'{name}: {records}'
        return records

    def play(path):
        return OPEN, 'play_files', {'paths': [str(path)]}

    def record(at, name):
        return at, 'record', {'name': name}

    def key(at, name):
        return at, 'key', {'key': name}

    def sounding(r):
        return r['phase'] == 'Ready' and not r['paused'] and r['features']['audio_output'] == 'wasapi'

    def runs(r):
        """One second passes between the records. The app reads its position four times a second."""
        return 0.7 < r['b']['position'] - r['a']['position'] < 1.3

    def brief(r):
        return {k: (v['phase'], v['paused'], v['position'], v['new_frames']) for k, v in r.items()}

    def during(name, moment, *actions):
        """Act `moment` seconds after opening. Tells whether that was during the wait."""
        at = OPEN + moment
        r = run(f'{name}-{int(moment * 100)}', [play(first), record(at, 'before'), *[(at, *a) for a in actions],
                                                record(3.6, 'after'), key(3.7, 'Space'), record(4.8, 'toggled')])
        before = r['before']
        return r, before['phase'] == 'Ready', before['phase'] == 'Ready' and not before['features']['audio_output']

    def pause(moment):
        r, ready, waiting = during('pause', moment, ('key', {'key': 'Space'}))
        if ready:
            assert r['after']['paused'] and r['after']['position'] < 1.0, ('Pause was lost', r['after'])
            assert sounding(r['toggled']) and r['toggled']['position'] > r['after']['position'] + 0.4, r['toggled']
        else:
            assert sounding(r['after']), r['after']
        return waiting

    def mute(moment):
        r, ready, waiting = during('mute', moment, ('key', {'key': 'M'}))
        assert r['after']['muted'] and sounding(r['after']) and r['toggled']['paused'], r['after']
        return waiting

    def seek(moment):
        r, ready, waiting = during('seek', moment, ('key', {'key': 'ArrowRight'}))
        assert sounding(r['after']) and (not ready or r['after']['position'] > 5.0), r['after']
        return waiting

    def replace(moment):
        r, ready, waiting = during('replace', moment, ('play_files', {'paths': [str(second)]}))
        assert r['after']['media'] == 'second.mp4' and sounding(r['after']), r['after']
        assert r['toggled']['paused'], r['toggled']
        return waiting

    def without_sound():
        r = run('silent', [play(silent), record(3.0, 'a'), record(4.0, 'b')])
        assert runs(r) and 25 <= r['b']['new_frames'] - r['a']['new_frames'] <= 35, brief(r)

    def only_sound():
        r = run('song', [play(song), record(3.0, 'a'), record(4.0, 'b')])
        assert sounding(r['a']) and runs(r), brief(r)

    def launch(index):
        """The first frame opens the file while the engine thread is at its busiest."""
        r = run(f'launch-{index}', [record(2.0, 'a')], [first])['a']
        assert sounding(r) and r['media'] == first.name, (index, r)

    def places():
        """A file named at launch continues at its place. Opened again later, it uses the newer place."""
        data = output / 'places-data'
        steps = [key(2.0 + i * 0.3, 'ArrowRight') for i in range(4)]
        old = run('place-1', [*steps, record(4.5, 'end')], [first], data)['end']
        assert old['position'] > 12, old
        r = run('place-2', [record(2.5, 'resumed'), *[key(2.6 + i * 0.3, 'ArrowRight') for i in range(4)],
                            record(4.5, 'moved'), (4.7, 'play_files', {'paths': [str(second)]}),
                            (6.0, 'play_files', {'paths': [str(first)]}), record(7.5, 'again')],
                [first], data)
        assert r['resumed']['resumed'] and r['resumed']['position'] >= old['position'], (old, r['resumed'])
        assert sounding(r['again']) and r['again']['position'] >= r['moved']['position'] - 0.5, (r['moved'], r['again'])
        return {'closed_at': old['position'], 'resumed_at': r['resumed']['resumed'], 'moved_to': r['moved']['position'],
                'reopened_at': r['again']['resumed']}

    kinds = {'pause': pause, 'mute': mute, 'seek': seek, 'replace': replace}
    with ThreadPoolExecutor(3) as pool:
        acts = {(k, m): pool.submit(f, m) for k, f in kinds.items() for m in MOMENTS}
        others = [pool.submit(without_sound), pool.submit(only_sound)]
        place = pool.submit(places)
        starts = [pool.submit(launch, index) for index in range(18)]
        checks = {'place': place.result(), 'without_sound': others[0].result() is None,
                  'only_sound': others[1].result() is None}
        checks['launches_that_played'] = sum(s.result() is None for s in starts)
        checks['during_the_wait'] = {k: [m for m in MOMENTS if acts[k, m].result()] for k in kinds}
    assert all(checks['during_the_wait'].values()), f'Some input never landed in the wait: {checks}'
    (output / 'summary.json').write_text(json.dumps({'status': 'completed', 'sessions': len(acts) + len(starts) + 4, 'checks': checks},
                                                    indent=2), encoding='utf-8')
    for file in (first, second, silent, song):
        file.unlink()
    print(json.dumps(checks, indent=2))
    print(f'Evidence: {output / "summary.json"}')


if __name__ == '__main__':
    sys.exit(main())
