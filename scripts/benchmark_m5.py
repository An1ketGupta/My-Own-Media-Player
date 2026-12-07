"""M5 benchmark runner for the performance protocol (docs/performance.md). Windows only.

Runs the release app with generated fixtures and an isolated data directory per session. Timing
uses the interface probe's markers (render-submission and painted-UI proxies, never on-screen
presentation). Process resources are sampled from outside with Win32 counters (ctypes, no shell).
Standard library plus ffmpeg. Raw samples and a summary are written under .build.
"""
import argparse
import ctypes
from ctypes import wintypes
import hashlib
import json
import math
import os
from pathlib import Path
import platform
import statistics
import subprocess
import threading
import time
import uuid

ROOT = Path(__file__).resolve().parent.parent
MIB = 1024 * 1024


class Counters(ctypes.Structure):
    _fields_ = [('cb', wintypes.DWORD), ('PageFaultCount', wintypes.DWORD),
                ('PeakWorkingSetSize', ctypes.c_size_t), ('WorkingSetSize', ctypes.c_size_t),
                ('QuotaPeakPagedPoolUsage', ctypes.c_size_t), ('QuotaPagedPoolUsage', ctypes.c_size_t),
                ('QuotaPeakNonPagedPoolUsage', ctypes.c_size_t), ('QuotaNonPagedPoolUsage', ctypes.c_size_t),
                ('PagefileUsage', ctypes.c_size_t), ('PeakPagefileUsage', ctypes.c_size_t),
                ('PrivateUsage', ctypes.c_size_t)]


kernel32 = ctypes.WinDLL('kernel32', use_last_error=True)
psapi = ctypes.WinDLL('psapi', use_last_error=True)
user32 = ctypes.WinDLL('user32', use_last_error=True)
kernel32.OpenProcess.restype = wintypes.HANDLE
kernel32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]


class Sampler:
    """Read-only counters for one child process."""

    def __init__(self, pid):
        # PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ is not needed; limited is enough.
        self.handle = kernel32.OpenProcess(0x1000 | 0x0400, False, pid)
        assert self.handle, 'Cannot open process for sampling'

    def sample(self):
        counters = Counters()
        counters.cb = ctypes.sizeof(Counters)
        assert psapi.GetProcessMemoryInfo(self.handle, ctypes.byref(counters), counters.cb)
        times = [wintypes.FILETIME() for _ in range(4)]
        assert kernel32.GetProcessTimes(self.handle, *[ctypes.byref(t) for t in times])
        cpu = sum((t.dwHighDateTime << 32 | t.dwLowDateTime) for t in times[2:]) / 1e7
        handles = wintypes.DWORD()
        kernel32.GetProcessHandleCount(self.handle, ctypes.byref(handles))
        return {'cpu_seconds': cpu, 'working_set': counters.WorkingSetSize, 'private': counters.PrivateUsage,
                'handles': handles.value, 'gdi': user32.GetGuiResources(self.handle, 0),
                'user': user32.GetGuiResources(self.handle, 1)}

    def close(self):
        kernel32.CloseHandle(self.handle)


def gpu_memory(pid):
    """Sum per-process dedicated and shared GPU memory across adapters (bytes), or None."""
    command = ("$s=(Get-Counter '\\GPU Process Memory(pid_%d_*)\\Dedicated Usage','\\GPU Process Memory(pid_%d_*)"
               "\\Shared Usage' -ErrorAction SilentlyContinue).CounterSamples;"
               "$d=($s|?{$_.Path -like '*dedicated usage'}|Measure-Object CookedValue -Sum).Sum;"
               "$h=($s|?{$_.Path -like '*shared usage'}|Measure-Object CookedValue -Sum).Sum;"
               "Write-Output \"$d $h\"") % (pid, pid)
    result = subprocess.run(['powershell', '-NoProfile', '-NonInteractive', '-Command', command],
                            capture_output=True, text=True, timeout=60, creationflags=subprocess.CREATE_NO_WINDOW)
    parts = result.stdout.split()
    try:
        return {'dedicated': float(parts[0] or 0), 'shared': float(parts[1] or 0)}
    except (IndexError, ValueError):
        return None


def sha256(path):
    digest = hashlib.sha256()
    with open(path, 'rb') as handle:
        for block in iter(lambda: handle.read(1 << 20), b''):
            digest.update(block)
    return digest.hexdigest()


def stats(values):
    """Median, nearest-rank p95 and range over all samples (none dropped)."""
    ordered = sorted(values)
    if not ordered:
        return None
    return {'n': len(ordered), 'median': statistics.median(ordered),
            'p95': ordered[max(0, math.ceil(0.95 * len(ordered)) - 1)], 'min': ordered[0], 'max': ordered[-1]}


class SessionFailed(Exception):
    """The app exited unsuccessfully; carries the first stderr line."""


class Runner:
    def __init__(self, binary, output):
        self.binary = binary
        self.output = output
        self.count = 0

    def session(self, name, steps, data=None, sample_every=None, extra=(), gpu_at=None):
        """Run one probe session; return (report, samples, timing dict)."""
        self.count += 1
        directory = self.output / 'sessions' / f'{self.count:03d}-{name}'
        directory.mkdir(parents=True)
        data = data or directory / 'data'
        script = directory / 'script.json'
        script.write_text(json.dumps({'output': str(directory / 'probe'), 'steps': steps}), encoding='utf-8')
        command = [str(self.binary), '--runtime-dir', str(ROOT / 'runtime/mpv'), '--data-dir', str(data),
                   *extra, '--verify-interface', str(script)]
        launched_ms = time.time() * 1000
        with (directory / 'stderr.txt').open('wb') as stderr:
            process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=stderr,
                                       creationflags=subprocess.CREATE_NO_WINDOW)
        samples = []
        sampler = Sampler(process.pid)
        started = time.perf_counter()
        deadline = steps[-1]['at'] + 60
        due = 0.0
        gpu, reader = {}, None
        try:
            # Poll exit every 20 ms so close-to-exit timing is not limited by the sample interval.
            while process.poll() is None and time.perf_counter() - started < deadline:
                now = time.perf_counter() - started
                if sample_every and now >= due:
                    sample = sampler.sample()
                    sample['seconds'] = now
                    samples.append(sample)
                    due += sample_every
                if gpu_at is not None and reader is None and now >= gpu_at:
                    reader = threading.Thread(target=lambda: gpu.update(value=gpu_memory(process.pid)))
                    reader.start()
                time.sleep(0.02)
            exited_ms = time.time() * 1000
            code = process.wait(timeout=30)
        finally:
            sampler.close()
            if process.poll() is None:
                process.kill()
            if reader:
                reader.join(timeout=90)
            # Keep raw samples even when an interrupted probe cannot produce a valid row.
            (directory / 'samples.json').write_text(json.dumps(samples), encoding='utf-8')
        if code != 0:
            detail = (directory / 'stderr.txt').read_text(encoding='utf-8', errors='replace').strip()
            raise SessionFailed(f'{name}: exit {code}: {detail.splitlines()[0] if detail else "no output"}')
        report = json.loads((directory / 'probe' / 'report.json').read_text(encoding='utf-8'))
        assert report['completed_steps'] == report['expected_steps'], f'{name}: probe incomplete'
        return report, samples, {'launched_ms': launched_ms, 'exited_ms': exited_ms, 'gpu': gpu.get('value')}


def fixtures(directory, ffmpeg):
    directory.mkdir()

    def run(*args):
        subprocess.run([ffmpeg, '-hide_banner', '-loglevel', 'error', '-y', *args], check=True, cwd=directory)

    # Baseline: 1080p30 H.264 High/AAC, 2 s GOP, 6 minutes (warm-up plus a five-minute window).
    run('-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=30:d=360', '-f', 'lavfi', '-i',
        'sine=frequency=440:sample_rate=48000:duration=360', '-c:v', 'libx264', '-preset', 'veryfast',
        '-profile:v', 'high', '-pix_fmt', 'yuv420p', '-g', '60', '-b:v', '8M', '-c:a', 'aac', '-b:a', '160k',
        '-shortest', '-movflags', '+faststart', 'baseline 1080p.mp4')
    run('-f', 'lavfi', '-i', 'sine=frequency=330:sample_rate=48000:duration=30', '-c:a', 'aac', 'tone.m4a')
    return directory / 'baseline 1080p.mp4'


def launch_and_open(runner, video, runs):
    rows = []
    for index in range(runs):
        steps = [dict(at=2.5, action='open', path=str(video), measure='frame', label='open'),
                 dict(at=5.0, action='record', name='opened'),
                 dict(at=5.0, action='close')]
        try:
            report, _, times = runner.session(f'launch-{index + 1}', steps)
        except SessionFailed as failure:
            # Kept as a failed sample, never silently dropped.
            rows.append({'run': index + 1, 'failed': str(failure)})
            continue
        opened = next(t for t in report['timings'] if t['label'] == 'open')
        record = report['records'][0]
        rows.append({'run': index + 1, 'launch_seconds': (report['ready_unix_ms'] - times['launched_ms']) / 1000,
                     'open_seconds': opened['seconds'], 'decoder': record['decoder'], 'phase': record['phase'],
                     'video': record['video'], 'close_seconds': (times['exited_ms'] - record['unix_ms']) / 1000})
    return rows


def seek_and_input(runner, video, count):
    steps = [dict(at=2.5, action='open', path=str(video)),
             dict(at=6.0, action='key', key='Space', measure='paused', label='pause')]
    at = 8.0
    for index in range(count):
        # Distributed targets across 10..330 s; paused, so the only new frame is the seek result.
        target = round(10 + index * (320 / max(1, count - 1)), 1)
        steps.append(dict(at=at, action='seek', seconds=target, measure='frame', label=f'seek {target}'))
        at += 2.0
    steps.append(dict(at=at, action='record', name='after-seeks'))
    at += 1.0
    for index in range(count):
        steps.append(dict(at=at, action='key', key='Space', measure='paused', label='toggle pause'))
        at += 1.0
    for index in range(count):
        steps.append(dict(at=at, action='key', key='Up' if index % 2 == 0 else 'Down', measure='volume',
                          label='volume key'))
        at += 0.6
    steps.append(dict(at=at, action='record', name='end'))
    steps.append(dict(at=at + 0.3, action='close'))
    report, _, _ = runner.session('seek-input', steps)
    return report


def resources(runner, video, runs, idle_seconds, playback_seconds, warmup):
    idle, playback = [], []
    cpus = os.cpu_count()

    def summarize(samples, start):
        window = [s for s in samples if s['seconds'] >= start]
        span = window[-1]['seconds'] - window[0]['seconds']
        intervals = [100 * (b['cpu_seconds'] - a['cpu_seconds']) / (b['seconds'] - a['seconds']) / cpus
                     for a, b in zip(window, window[1:])]
        return {'window_seconds': [window[0]['seconds'], window[-1]['seconds']],
                'cpu_percent_mean': 100 * (window[-1]['cpu_seconds'] - window[0]['cpu_seconds']) / span / cpus,
                'cpu_percent_median_interval': statistics.median(intervals),
                'working_set_mib_median': statistics.median(s['working_set'] for s in window) / MIB,
                'private_mib_median': statistics.median(s['private'] for s in window) / MIB,
                'working_set_mib_last': window[-1]['working_set'] / MIB,
                'handles_first_last': [window[0]['handles'], window[-1]['handles']],
                'gdi_user_last': [window[-1]['gdi'], window[-1]['user']]}

    for index in range(runs):
        steps = [dict(at=idle_seconds + 2, action='record', name='idle'), dict(at=idle_seconds + 2.3, action='close')]
        report, samples, _ = runner.session(f'idle-{index + 1}', steps, sample_every=1.0)
        row = summarize(samples, 2.0)
        row['ui_frames'] = report['records'][0]['ui_frames']
        # The protocol's idle value: the working set after 60 s idle.
        row['working_set_mib_at_end'] = row['working_set_mib_last']
        idle.append(row)
    for index in range(runs):
        end = 2 + warmup + playback_seconds
        steps = [dict(at=2.0, action='open', path=str(video)), dict(at=2 + warmup, action='record', name='warm')]
        steps += [dict(at=2 + warmup + t, action='record', name=f'play-{t}') for t in range(60, playback_seconds + 1, 60)]
        steps.append(dict(at=end + 0.3, action='close'))
        report, samples, times = runner.session(f'playback-{index + 1}', steps, sample_every=1.0,
                                                gpu_at=2 + warmup + playback_seconds / 2)
        row = summarize(samples, 2 + warmup)
        if times['gpu']:
            row['gpu_dedicated_mib_mid'] = times['gpu']['dedicated'] / MIB
            row['gpu_shared_mib_mid'] = times['gpu']['shared'] / MIB
        warm, last = report['records'][0], report['records'][-1]
        row.update({'decoder': last['decoder'], 'phase': last['phase'], 'position': last['position'],
                    'frame_counters_warm': warm['frame_counters'], 'frame_counters_end': last['frame_counters'],
                    'new_frames_window': last['new_frames'] - warm['new_frames'],
                    # A minimized window is not painted, so its frames count as dropped. Such a
                    # run measures the desktop, not rendering; it is reported but flagged.
                    'window_restores': report['window_restores']})
        playback.append(row)
    return idle, playback


def large_queue(runner, video, entries):
    data = runner.output / 'queue-data'
    paths = [str(video)] * entries
    steps = [dict(at=2.5, action='add_files', paths=paths, measure='painted', label='add 10k'),
             dict(at=4.0, action='key', key='L', ctrl=True, measure='painted', label='open queue panel')]
    at = 5.0
    for index in range(10):
        steps.append(dict(at=at, action='key', key='Up' if index % 2 == 0 else 'Down', measure='volume',
                          label='volume key, 10k queue visible'))
        at += 0.6
    steps += [dict(at=at, action='select', index=entries, measure='ready', label='open last entry'),
              dict(at=at + 4, action='record', name='loaded'), dict(at=at + 5, action='close')]
    first, _, first_times = runner.session('queue-10k', steps, data=data, sample_every=0.5)
    restore = [dict(at=4.0, action='record', name='restored'), dict(at=4.3, action='close')]
    second, samples, _ = runner.session('queue-10k-restore', restore, data=data, sample_every=0.5)
    return {'first': {'timings': first['timings'], 'loaded': {k: first['records'][-1][k] for k in ('phase', 'repeat')},
                      'queue_length': len(first['records'][-1]['queue'])},
            'restore': {'queue_length': len(second['records'][0]['queue']), 'phase': second['records'][0]['phase'],
                        'working_set_mib_max': max(s['working_set'] for s in samples) / MIB}}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/hushframe.exe')
    parser.add_argument('--output-dir', type=Path)
    parser.add_argument('--ffmpeg', default='ffmpeg')
    parser.add_argument('--runs', type=int, default=20)
    parser.add_argument('--resource-runs', type=int, default=3)
    parser.add_argument('--idle-seconds', type=int, default=60)
    parser.add_argument('--playback-seconds', type=int, default=300)
    parser.add_argument('--warmup', type=int, default=30)
    parser.add_argument('--only', choices=['launch', 'seek', 'resources', 'queue'], action='append')
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows native benchmark required'
    output = (args.output_dir or ROOT / '.build' / ('m5-bench-' + uuid.uuid4().hex[:8])).resolve()
    assert output.is_relative_to(ROOT / '.build'), 'Outputs must be inside .build'
    output.mkdir(parents=True, exist_ok=False)
    binary = args.binary.resolve()
    video = fixtures(output / 'fixtures', args.ffmpeg)
    runner = Runner(binary, output)
    only = set(args.only or ['launch', 'seek', 'resources', 'queue'])
    summary = {'status': 'incomplete', 'binary_sha256': sha256(binary),
               'environment': {'platform': platform.platform(), 'processor': platform.processor(),
                               'logical_processors': os.cpu_count(), 'python': platform.python_version()},
               'fixture': {'name': video.name, 'sha256': sha256(video), 'bytes': video.stat().st_size},
               'settings': vars(args) | {'binary': str(binary), 'output_dir': str(output), 'only': sorted(only)},
               'notes': ['Repeated launches run with warm OS file caches.',
                         'Open/seek use the render-submission time of the first new video frame; this is a '
                         'proxy, not on-screen presentation.',
                         'Input feedback ends at the UI pass that painted the observed state; it excludes '
                         'compositor and display latency.']}
    try:
        if 'launch' in only:
            rows = launch_and_open(runner, video, args.runs)
            ok = [r for r in rows if 'failed' not in r]
            summary['launch'] = {'samples': rows, 'failed_launches': len(rows) - len(ok),
                                 'launch_seconds': stats([r['launch_seconds'] for r in ok]),
                                 'open_seconds': stats([r['open_seconds'] for r in ok if r['open_seconds'] is not None]),
                                 'open_timeouts': sum(r['open_seconds'] is None for r in ok),
                                 'close_seconds': stats([r['close_seconds'] for r in ok])}
        if 'seek' in only:
            report = seek_and_input(runner, video, args.runs)
            timings = report['timings']

            def values(label):
                return [t['seconds'] for t in timings if t['label'].startswith(label) and t['seconds'] is not None]
            summary['seek'] = {'samples': [t for t in timings if t['label'].startswith('seek')],
                               'seconds': stats(values('seek')),
                               'timeouts': sum(t['seconds'] is None for t in timings),
                               'unfinished': report['unfinished_measures']}
            summary['input'] = {'pause_toggle_seconds': stats(values('toggle pause')),
                                'volume_key_seconds': stats(values('volume key')),
                                'samples': [t for t in timings if not t['label'].startswith('seek')]}
        if 'resources' in only:
            idle, playback = resources(runner, video, args.resource_runs, args.idle_seconds, args.playback_seconds,
                                       args.warmup)
            summary['idle'] = {'runs': idle,
                               'working_set_mib_median_of_runs': statistics.median(r['working_set_mib_at_end'] for r in idle),
                               'cpu_percent_median_of_runs': statistics.median(r['cpu_percent_median_interval'] for r in idle)}
            dropped = [(r['frame_counters_end'] or {}).get('dropped', 0) - (r['frame_counters_warm'] or {}).get('dropped', 0)
                       for r in playback]
            summary['playback'] = {'runs': playback,
                                   'working_set_mib_median_of_runs': statistics.median(r['working_set_mib_median'] for r in playback),
                                   'cpu_percent_median_of_runs': statistics.median(r['cpu_percent_median_interval'] for r in playback),
                                   'dropped_after_warmup': dropped,
                                   'dropped_percent': [100 * d / max(1, r['new_frames_window'])
                                                       for d, r in zip(dropped, playback)],
                                   'runs_with_hidden_window': [i + 1 for i, r in enumerate(playback)
                                                               if r['window_restores'] > 0]}
        if 'queue' in only:
            summary['queue_10k'] = large_queue(runner, video, 10000)
        summary['status'] = 'completed'
    finally:
        (output / 'summary.json').write_text(json.dumps(summary, indent=2), encoding='utf-8')
        print('Evidence: ' + str(output / 'summary.json'), flush=True)


if __name__ == '__main__':
    main()
