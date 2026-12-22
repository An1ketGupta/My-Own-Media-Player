"""M5 media matrix: codecs, containers, 4K, subtitle load, audio formats and GPU memory. Windows only.

Generates fixtures with ffmpeg, then plays each in Software and Auto through the developer interface
probe with an isolated data directory. For each session it records the decoder the engine actually
used, its codec description, frame counters after warm-up, the engine-reported A/V difference
(`avsync`, a diagnostic estimate rather than an observed offset), process working set/private
bytes/CPU and per-process GPU memory from the Windows "GPU Process Memory" counters.
Results go to .build/m5-matrix-*/summary.json. Standard library plus ffmpeg and PowerShell.
"""
import argparse
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
import sys
import threading
import time
import uuid

sys.path.insert(0, str(Path(__file__).resolve().parent))
from benchmark_m5 import MIB, ROOT, Sampler, gpu_memory, sha256  # noqa: E402

LAVFI_VIDEO = 'testsrc2=s={size}:r={rate}:d={seconds}'
LAVFI_AUDIO = 'sine=frequency=440:sample_rate=48000:duration={seconds}'

# name, size, rate, video args, audio args, extension. Durations are filled from --seconds.
VIDEO = [
    ('h264-1080p30-aac.mp4', '1920x1080', 30, ['-c:v', 'libx264', '-preset', 'veryfast', '-pix_fmt', 'yuv420p', '-b:v', '8M'], ['-c:a', 'aac']),
    ('hevc-1080p30-aac.mkv', '1920x1080', 30, ['-c:v', 'libx265', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-b:v', '6M', '-x265-params', 'log-level=error'], ['-c:a', 'aac']),
    ('hevc10-1080p30-opus.mkv', '1920x1080', 30, ['-c:v', 'libx265', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p10le', '-profile:v', 'main10', '-b:v', '6M', '-x265-params', 'log-level=error'], ['-c:a', 'libopus']),
    ('vp9-1080p30-opus.webm', '1920x1080', 30, ['-c:v', 'libvpx-vp9', '-deadline', 'realtime', '-cpu-used', '8', '-row-mt', '1', '-b:v', '6M'], ['-c:a', 'libopus']),
    ('av1-1080p30-opus.mkv', '1920x1080', 30, ['-c:v', 'libsvtav1', '-preset', '12', '-b:v', '5M', '-svtav1-params', 'verbosity=0'], ['-c:a', 'libopus']),
    ('h264-1080p60-aac.mp4', '1920x1080', 60, ['-c:v', 'libx264', '-preset', 'veryfast', '-pix_fmt', 'yuv420p', '-b:v', '10M'], ['-c:a', 'aac']),
    ('h264-720p25-pcm.mov', '1280x720', 25, ['-c:v', 'libx264', '-preset', 'veryfast', '-pix_fmt', 'yuv420p', '-b:v', '4M'], ['-c:a', 'pcm_s16le']),
    ('h264-720p24-ac3.ts', '1280x720', 24, ['-c:v', 'libx264', '-preset', 'veryfast', '-pix_fmt', 'yuv420p', '-b:v', '4M'], ['-c:a', 'ac3']),
    ('mpeg2-720x576p25-mp2.mpg', '720x576', 25, ['-c:v', 'mpeg2video', '-b:v', '6M'], ['-c:a', 'mp2']),
    ('mpeg4-640x480p30-mp3.avi', '640x480', 30, ['-c:v', 'mpeg4', '-q:v', '4'], ['-c:a', 'libmp3lame']),
    ('hevc-2160p30-aac.mkv', '3840x2160', 30, ['-c:v', 'libx265', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-b:v', '20M', '-x265-params', 'log-level=error'], ['-c:a', 'aac']),
    ('h264-2160p30-aac.mp4', '3840x2160', 30, ['-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-b:v', '25M'], ['-c:a', 'aac']),
]
AUDIO = [
    ('tone.mp3', ['-c:a', 'libmp3lame']), ('tone.flac', ['-c:a', 'flac']), ('tone.wav', ['-c:a', 'pcm_s16le']),
    ('tone.m4a', ['-c:a', 'aac']), ('tone.ogg', ['-c:a', 'libvorbis']), ('tone.opus', ['-c:a', 'libopus']),
]
SRT_LINE = '{n}\n{a} --> {b}\nSubtitle line {n} with ordinary dialogue text\n\n'
ASS_HEAD = """[Script Info]
ScriptType: v4.00+
PlayResX: 1920
PlayResY: 1080

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, OutlineColour, BackColour, Bold, Italic, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV
Style: Default,Arial,56,&H00FFFFFF,&H00000000,&H80000000,0,0,1,3,2,2,40,40,60
Style: Sign,Arial,44,&H0000FFFF,&H00202020,&H00000000,1,0,1,2,0,8,40,40,60

[Events]
Format: Layer, Start, End, Style, Text
"""


def stamp(seconds, ass=False):
    hours, rest = divmod(seconds, 3600)
    minutes, secs = divmod(rest, 60)
    if ass:
        return f'{int(hours)}:{int(minutes):02d}:{secs:05.2f}'
    return f'{int(hours):02d}:{int(minutes):02d}:{secs:06.3f}'.replace('.', ',')


def fixtures(directory, ffmpeg, seconds):
    directory.mkdir()

    def run(*args):
        subprocess.run([ffmpeg, '-hide_banner', '-loglevel', 'error', '-y', *args], check=True, cwd=directory)

    made = []
    for name, size, rate, video, audio in VIDEO:
        run('-f', 'lavfi', '-i', LAVFI_VIDEO.format(size=size, rate=rate, seconds=seconds), '-f', 'lavfi', '-i',
            LAVFI_AUDIO.format(seconds=seconds), *video, '-g', str(rate * 2), *audio, '-shortest', name)
        made.append(name)
    for name, audio in AUDIO:
        run('-f', 'lavfi', '-i', LAVFI_AUDIO.format(seconds=seconds), *audio, name)
    # Dense subtitles: a new SRT line every 2 s; ASS adds a styled, moving, overlapping sign track.
    srt = ''.join(SRT_LINE.format(n=n + 1, a=stamp(n * 2), b=stamp(n * 2 + 1.8)) for n in range(seconds // 2))
    (directory / 'dense.srt').write_text(srt, encoding='utf-8')
    events = []
    for n in range(seconds // 2):
        events.append(f'Dialogue: 0,{stamp(n * 2, True)},{stamp(n * 2 + 1.8, True)},Default,'
                      f'{{\\fad(150,150)}}Styled line {n + 1} with {{\\i1}}italic{{\\i0}} and {{\\b1}}bold{{\\b0}}')
        events.append(f'Dialogue: 1,{stamp(n * 2, True)},{stamp(n * 2 + 2, True)},Sign,'
                      f'{{\\move(200,200,1600,260)\\blur2}}Moving sign {n + 1}')
    (directory / 'styled.ass').write_text(ASS_HEAD + '\n'.join(events) + '\n', encoding='utf-8')
    return made


def session(binary, output, name, steps, software, gpu_at):
    directory = output / 'sessions' / name
    directory.mkdir(parents=True)
    script = directory / 'script.json'
    script.write_text(json.dumps({'output': str(directory / 'probe'), 'steps': steps}), encoding='utf-8')
    command = [str(binary), '--runtime-dir', str(ROOT / 'runtime/mpv'), '--data-dir', str(directory / 'data'),
               *(['--software'] if software else []), '--verify-interface', str(script)]
    process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=open(directory / 'stderr.txt', 'wb'),
                               creationflags=subprocess.CREATE_NO_WINDOW)
    sampler = Sampler(process.pid)
    samples, gpu = [], {}
    started = time.perf_counter()
    due = 0.0

    def read_gpu():
        gpu['value'] = gpu_memory(process.pid)
    reader = None
    try:
        while process.poll() is None and time.perf_counter() - started < steps[-1]['at'] + 60:
            now = time.perf_counter() - started
            if now >= due:
                sample = sampler.sample()
                sample['seconds'] = now
                samples.append(sample)
                due += 1.0
            if reader is None and now >= gpu_at:
                reader = threading.Thread(target=read_gpu)
                reader.start()
            time.sleep(0.05)
        code = process.wait(timeout=30)
    finally:
        sampler.close()
        if process.poll() is None:
            process.kill()
        if reader:
            reader.join(timeout=90)
    if code != 0:
        detail = (directory / 'stderr.txt').read_text(encoding='utf-8', errors='replace').strip()
        return {'failed': f'exit {code}: {detail.splitlines()[0] if detail else "no output"}'}
    report = json.loads((directory / 'probe' / 'report.json').read_text(encoding='utf-8'))
    return {'report': report, 'samples': samples, 'gpu': gpu.get('value')}


def summarize(result, warm, end, cpus):
    if 'failed' in result:
        return result
    report = result['report']
    records = {r['name']: r for r in report['records']}
    first, last = records.get('warm'), records.get('end')
    window = [s for s in result['samples'] if warm <= s['seconds'] <= end]
    row = {'phase': last and last['phase'], 'error': last and last['error'], 'video': last and last['video'],
           'decoder': last and last['decoder'], 'video_codec': last and last.get('video_codec'),
           'position_warm_end': [first and first['position'], last and last['position']],
           'open_seconds': next((t['seconds'] for t in report['timings'] if t['label'] == 'open'), None)}
    if first and last and first['frame_counters'] and last['frame_counters']:
        frames = (last['new_frames'] or 0) - (first['new_frames'] or 0)
        dropped = last['frame_counters']['dropped'] - first['frame_counters']['dropped']
        row |= {'new_frames_window': frames, 'dropped_window': dropped,
                'decoder_dropped_window': last['frame_counters']['decoder_dropped'] - first['frame_counters']['decoder_dropped'],
                'delayed_window': last['frame_counters']['delayed'] - first['frame_counters']['delayed'],
                'dropped_percent': 100 * dropped / max(1, frames)}
    offsets = [r['av_offset'] for r in report['records'] if r.get('av_offset') is not None and r['name'].startswith('sync')]
    if offsets:
        row['avsync_seconds'] = {'n': len(offsets), 'min': min(offsets), 'max': max(offsets),
                                 'max_abs': max(abs(o) for o in offsets)}
    if len(window) > 1:
        span = window[-1]['seconds'] - window[0]['seconds']
        row |= {'working_set_mib_median': statistics.median(s['working_set'] for s in window) / MIB,
                'private_mib_median': statistics.median(s['private'] for s in window) / MIB,
                'cpu_percent_mean': 100 * (window[-1]['cpu_seconds'] - window[0]['cpu_seconds']) / span / cpus}
    if result['gpu']:
        row['gpu_dedicated_mib'] = result['gpu']['dedicated'] / MIB
        row['gpu_shared_mib'] = result['gpu']['shared'] / MIB
    return row


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/hushframe.exe')
    parser.add_argument('--ffmpeg', default='ffmpeg')
    parser.add_argument('--seconds', type=int, default=40, help='fixture length; play window is seconds-10')
    parser.add_argument('--only', action='append', help='substring filter on fixture names')
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows native matrix required'
    output = (ROOT / '.build' / ('m5-matrix-' + uuid.uuid4().hex[:8])).resolve()
    output.mkdir(parents=True)
    binary = args.binary.resolve()
    names = fixtures(output / 'fixtures', args.ffmpeg, args.seconds)
    warm, end = 8.0, float(args.seconds) - 2
    cpus = os.cpu_count()
    rows = []
    summary = {'status': 'incomplete', 'binary_sha256': sha256(binary),
               'environment': {'platform': platform.platform(), 'processor': platform.processor(),
                               'logical_processors': cpus},
               'window_seconds': [warm, end],
               'notes': ['Frame counts use render submissions; drops use engine counters after warm-up.',
                         'avsync is the engine-reported audio/video difference, not an observed offset.',
                         'GPU memory is one Windows counter sample per session at mid-window.']}

    def wanted(name):
        return not args.only or any(part in name for part in args.only)

    def run(name, steps, software, subtitles=None):
        mode = 'software' if software else 'auto'
        label = f'{len(rows) + 1:03d}-{mode}-{name}'
        result = session(binary, output, label, steps, software, gpu_at=(warm + end) / 2)
        row = {'fixture': name, 'mode': mode, 'subtitles': subtitles} | summarize(result, warm, end, cpus)
        rows.append(row)
        print(json.dumps({k: row.get(k) for k in ('fixture', 'mode', 'subtitles', 'phase', 'decoder', 'dropped_window',
                                                  'working_set_mib_median', 'gpu_dedicated_mib', 'error')}), flush=True)

    def steps_for(path, subtitles=None):
        opened = (dict(at=2.0, action='open_with', path=str(path), subtitles=[str(s) for s in subtitles],
                       measure='frame', label='open') if subtitles else
                  dict(at=2.0, action='open', path=str(path), measure='frame', label='open'))
        steps = [opened, dict(at=warm, action='record', name='warm')]
        at = warm + 5
        while at < end:
            steps.append(dict(at=at, action='record', name=f'sync {at:.0f}'))
            at += 5
        steps += [dict(at=end, action='record', name='end'), dict(at=end + 0.5, action='close')]
        return steps

    fixtures_dir = output / 'fixtures'
    try:
        for name in names:
            if wanted(name):
                for software in (True, False):
                    run(name, steps_for(fixtures_dir / name), software)
        base = fixtures_dir / 'h264-1080p30-aac.mp4'
        for subtitle in ('dense.srt', 'styled.ass'):
            if wanted(subtitle):
                for software in (True, False):
                    run(base.name, steps_for(base, [fixtures_dir / subtitle]), software, subtitle)
        for name, _ in AUDIO:
            if wanted(name):
                run(name, steps_for(fixtures_dir / name), False)
        unopened = [f"{row['mode']} {row['fixture']}" for row in rows if row['phase'] not in ('Ready', 'Ended')]
        assert not unopened, f'These sessions did not play their file: {unopened}'
        summary['status'] = 'completed'
    finally:
        summary['fixtures'] = {p.name: sha256(p) for p in sorted(fixtures_dir.iterdir())}
        summary['rows'] = rows
        (output / 'summary.json').write_text(json.dumps(summary, indent=2), encoding='utf-8')
        print('Evidence: ' + str(output / 'summary.json'), flush=True)


if __name__ == '__main__':
    main()
