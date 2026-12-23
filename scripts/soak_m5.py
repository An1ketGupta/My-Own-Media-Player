"""M5 soak: one long session with repeated opens, seeks, pauses and panel toggles.

Samples working set, private bytes, handles and GDI/USER objects every 5 seconds from outside the
process and reports 5-minute medians. Growth alone is not proof of a leak; the report shows whether
private bytes and handles plateau. Reuses benchmark_m5's runner and fixtures. Windows only.
"""
import argparse
import json
import os
from pathlib import Path
import statistics
import sys
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parent))
import benchmark_m5 as bench  # noqa: E402

MIB = bench.MIB


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=bench.ROOT / 'target/release/velour.exe')
    parser.add_argument('--output-dir', type=Path)
    parser.add_argument('--ffmpeg', default='ffmpeg')
    parser.add_argument('--minutes', type=int, default=60)
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows native soak required'
    output = (args.output_dir or bench.ROOT / '.build' / ('m5-soak-' + uuid.uuid4().hex[:8])).resolve()
    assert output.is_relative_to(bench.ROOT / '.build'), 'Outputs must be inside .build'
    output.mkdir(parents=True, exist_ok=False)
    video = bench.fixtures(output / 'fixtures', args.ffmpeg)
    audio = video.parent / 'tone.m4a'
    seconds = args.minutes * 60
    steps = [dict(at=2.0, action='play_files', paths=[str(video), str(audio)]),
             dict(at=2.5, action='repeat', mode='all')]
    cycle = ['next', 'seek', 'pause', 'pause', 'queue', 'queue', 'previous', 'seek']
    at, index = 30.0, 0
    while at < seconds - 5 and len(steps) < 240:
        kind = cycle[index % len(cycle)]
        if kind == 'next':
            steps.append(dict(at=at, action='key', key='PageDown'))
        elif kind == 'previous':
            steps.append(dict(at=at, action='key', key='PageUp'))
        elif kind == 'seek':
            steps.append(dict(at=at, action='seek', seconds=float(20 + (index * 37) % 300)))
        elif kind == 'pause':
            steps.append(dict(at=at, action='key', key='Space'))
        else:
            steps.append(dict(at=at, action='key', key='L', ctrl=True))
        if index % 10 == 0:
            steps.append(dict(at=at + 1.0, action='record', name=f'cycle-{index}'))
        index += 1
        at += max(15.0, (seconds - 40) / 200)
    steps.append(dict(at=seconds - 2, action='record', name='end'))
    steps.append(dict(at=seconds, action='close'))
    runner = bench.Runner(args.binary.resolve(), output)
    summary = {'status': 'incomplete', 'binary_sha256': bench.sha256(args.binary.resolve()),
               'minutes': args.minutes, 'actions': len(steps)}
    try:
        report, samples, times = runner.session('soak', steps, sample_every=5.0)
        windows = []
        for start in range(0, seconds, 300):
            window = [s for s in samples if start <= s['seconds'] < start + 300]
            if window:
                windows.append({'minute': start // 60,
                                'working_set_mib': statistics.median(s['working_set'] for s in window) / MIB,
                                'private_mib': statistics.median(s['private'] for s in window) / MIB,
                                'handles': statistics.median(s['handles'] for s in window),
                                'gdi': max(s['gdi'] for s in window), 'user': max(s['user'] for s in window)})
        records = report['records']
        summary.update({'windows': windows, 'ui_frames': report['ui_frames'],
                        'close_seconds': (times['exited_ms'] - records[-1]['unix_ms']) / 1000 - 2,  # recorded 2 s before closing
                        'end': {k: records[-1][k] for k in ('phase', 'decoder', 'media', 'error', 'warning',
                                                            'frame_counters')},
                        'records': [{k: r.get(k) for k in ('name', 'phase', 'media', 'position', 'error')}
                                    for r in records],
                        'status': 'completed'})
        if len(windows) >= 3:
            summary['growth_after_first_window'] = {
                'private_mib': windows[-1]['private_mib'] - windows[1]['private_mib'],
                'handles': windows[-1]['handles'] - windows[1]['handles']}
    finally:
        (output / 'summary.json').write_text(json.dumps(summary, indent=2), encoding='utf-8')
        print('Evidence: ' + str(output / 'summary.json'), flush=True)


if __name__ == '__main__':
    main()
