"""Run real M1 GUI/native scenarios; keep generated media and raw captures under .build.

Uses only Python's standard library plus an installed ffmpeg. Never counts a missing native
runtime, process timeout or absent report as a pass. No shell interpretation of media paths.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import struct
import subprocess
import time
import uuid
import zlib

ROOT = Path(__file__).resolve().parent.parent


def sha256(path):
    with path.open('rb') as stream:
        digest = hashlib.sha256()
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(block)
    return digest.hexdigest()


def export_capture(report, path):
    frame = report.get('capture')
    assert frame, 'No rendered-video capture was produced'
    width, height = frame['width'], frame['height']
    pixels = path.with_suffix('.rgba').read_bytes()
    assert len(pixels) == width * height * 4
    colored = [(index // 4 % width, index // 4 // width)
               for index in range(0, len(pixels), 4) if max(pixels[index:index + 3]) > 30]
    assert colored, 'Rendered framebuffer is entirely black'
    x0 = min(x for x, _ in colored)
    x1 = max(x for x, _ in colored)
    y0 = min(y for _, y in colored)
    y1 = max(y for _, y in colored)
    ratio = (x1 - x0 + 1) / (y1 - y0 + 1)
    assert abs(ratio - 16 / 9) < 0.03, ('Incorrect rendered aspect', ratio)
    inset_x, inset_y = max(1, (x1-x0)//30), max(1, (y1-y0)//30)
    def rgb(x, y):
        start = (y * width + x) * 4
        return list(pixels[start:start + 3])
    corners = [rgb(x0+inset_x, y1-inset_y), rgb(x1-inset_x, y1-inset_y),
               rgb(x0+inset_x, y0+inset_y), rgb(x1-inset_x, y0+inset_y)]
    red, green, blue, white = corners
    assert red[0] > 150 and max(red[1:]) < 90, ('Top-left orientation', red)
    assert green[1] > 60 and green[0] < 60 and green[2] < 60, ('Top-right orientation', green)
    assert blue[2] > 150 and max(blue[:2]) < 90, ('Bottom-left orientation', blue)
    assert min(white) > 180, ('Bottom-right orientation', white)
    def chunk(kind, data):
        return struct.pack('!I', len(data)) + kind + data + struct.pack('!I', zlib.crc32(kind + data) & 0xffffffff)
    # OpenGL rows start at the bottom. PNG rows start at the top. This is export only;
    # normal playback uses the GPU framebuffer/blit path without CPU readback.
    rows = b''.join(b'\0' + pixels[y*width*4:(y+1)*width*4] for y in reversed(range(height)))
    png = b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('!2I5B', width, height, 8, 6, 0, 0, 0))
    png += chunk(b'IDAT', zlib.compress(rows)) + chunk(b'IEND', b'')
    path.with_suffix('.png').write_bytes(png)
    return {'framebuffer': [width, height], 'content_bounds_gl': [x0,y0,x1,y1],
            'content_aspect': ratio, 'corner_rgb': corners, 'nonblack_pixels': len(colored)}


def check_session(report, recovery=False):
    assert report['steps'] == 9, 'Exercise did not finish'
    assert report['rendering_error'] is None, report['rendering_error']
    assert report['minimized'] and report['restored'], 'Minimize/restore was not exercised'
    assert report['shutdown_seconds'] is not None and report['shutdown_seconds'] < 5, 'Slow or unobserved shutdown'
    records = report['records']
    ready = [row for row in records if row['phase'] == 'Ready']
    assert any(row['video'] and not row['paused'] and row['position'] is not None and row['position'] > 0.3 for row in ready)
    assert any(row['paused'] and row['position'] is not None and 0.2 < row['position'] < 3 for row in ready), 'Pause before seek not confirmed'
    assert any(row['paused'] and row['position'] is not None and abs(row['position']-6) < 0.3 for row in ready), 'Seek failed to preserve pause'
    assert any(not row['paused'] and row['position'] is not None and row['position'] > 6.4 for row in ready), 'Resume after seek not confirmed'
    assert any(not row['video'] and row['loads'] >= 2 for row in ready), 'Audio-only replacement not confirmed'
    # Recovery deliberately reopens the invalid fixture: that attempt cannot count as loaded.
    assert any(row['loads'] >= (3 if recovery else 4) for row in ready), 'Rapid replacement/reopen not confirmed'
    assert records[-1]['phase'] == 'Empty' and records[-1]['position'] is None, 'Stop did not remain empty'
    if recovery:
        assert any(row['phase'] == 'Failed' for row in records), 'Invalid-file failure was not observed'
    else:
        assert not any(row['error'] for row in records), 'Unexpected playback error'
    decoders = sorted({row['decoder'] for row in ready if row['video']})
    if report['mode'] == 'software':
        assert decoders == ['no'], ('Software decode was not honored', decoders)
    audio = sorted({row['audio_output'] for row in ready if row.get('audio_output')})
    assert audio, 'No native audio output selected'
    first_open = report['opened_seconds'][0]
    first_ready = next(row['seconds'] for row in records if row['phase'] == 'Ready')
    return {'decoders': decoders, 'audio_outputs': audio, 'loads': max(row['loads'] for row in records),
            'shutdown_seconds': report['shutdown_seconds'], 'app_start_to_ready_sample_seconds': first_ready,
            'open_to_ready_sample_proxy_seconds': first_ready-first_open,
            'timing_limits': '200ms snapshot sampling; readiness proxy, not first presented frame; one run per mode'}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--output-dir', type=Path)
    parser.add_argument('--binary', type=Path, default=ROOT/'target/release/media-player.exe')
    args = parser.parse_args()
    output = (args.output_dir or ROOT/'.build'/('m1-verification-'+uuid.uuid4().hex)).resolve()
    if not output.is_relative_to(ROOT/'.build'):
        raise ValueError('Verification outputs must stay in the workspace .build directory')
    output.mkdir(parents=True, exist_ok=False)
    binary = args.binary.resolve()
    runtime = ROOT/'runtime/mpv'
    assert binary.is_file() and (runtime/'acquisition.json').is_file(), 'Build/runtime missing'
    ffmpeg = shutil.which('ffmpeg')
    assert ffmpeg, 'Fixture generation requires ffmpeg on PATH'
    video, audio, bad = output/'video test.mp4', output/'audio test.wav', output/'invalid media.bin'
    subprocess.run([ffmpeg,'-hide_banner','-loglevel','error','-f','lavfi','-i',
        'testsrc2=size=1920x1080:rate=30,drawbox=x=0:y=0:w=200:h=150:c=red:t=fill,drawbox=x=1720:y=0:w=200:h=150:c=green:t=fill,drawbox=x=0:y=930:w=200:h=150:c=blue:t=fill,drawbox=x=1720:y=930:w=200:h=150:c=white:t=fill',
        '-f','lavfi','-i','sine=frequency=440:sample_rate=48000','-t','30','-c:v','libx264','-preset','ultrafast','-crf','25','-g','30','-pix_fmt','yuv420p','-c:a','aac','-b:a','128k',str(video)],check=True,timeout=60)
    subprocess.run([ffmpeg,'-hide_banner','-loglevel','error','-f','lavfi','-i','sine=frequency=660:sample_rate=48000','-t','30','-c:a','pcm_s16le',str(audio)],check=True,timeout=30)
    bad.write_bytes(b'Generated invalid media fixture; no valid container header.\n')
    summary = {'schema_version':1, 'binary_sha256':sha256(binary),
               'fixtures':[{'id':p.name,'sha256':sha256(p),'bytes':p.stat().st_size} for p in (video,audio,bad)],
               'fixture_source':'Generated locally from FFmpeg lavfi testsrc2/drawbox/sine; no personal media',
               'ffmpeg_version':subprocess.check_output([ffmpeg,'-version'],text=True).splitlines()[0],
               'sessions':{}, 'close_stress':[], 'status':'incomplete'}
    def run(name, files, software=False, close_ms=None):
        report_path = output/(name+'.json')
        command = [str(binary),'--runtime-dir',str(runtime),'--verify-session',str(report_path)]
        if software: command.append('--software')
        if close_ms is not None: command.extend(['--verify-close-after-ms',str(close_ms)])
        command.extend(str(path) for path in files)
        print('Running '+name, flush=True)
        started = time.perf_counter()
        result = subprocess.run(command,capture_output=True,text=True,timeout=55,
                                creationflags=getattr(subprocess,'CREATE_NO_WINDOW',0))
        (output/(name+'.stderr')).write_text(result.stderr,encoding='utf-8')
        assert result.returncode == 0, (name,result.returncode,result.stderr[-2000:])
        report = json.loads(report_path.read_text(encoding='utf-8'))
        assert report['status'] == 'session_exited'
        return report,report_path,time.perf_counter()-started
    try:
        for name, software, recovery in [('software',True,False),('auto',False,False),('recovery',True,True)]:
            report,path,wall = run(name,[bad,video,audio] if recovery else [video,audio],software)
            details = check_session(report,recovery)
            details['capture'] = export_capture(report,path)
            details['process_wall_seconds'] = wall
            summary['sessions'][name] = details
        for delay in (0,100,600,2200,4000):
            report,_,wall = run('close-'+str(delay),[video],True,delay)
            assert report['rendering_error'] is None and wall < 10, ('Close stress failed',delay,report)
            summary['close_stress'].append({'close_after_ms':delay,'wall_seconds':wall,'shutdown_seconds':report['shutdown_seconds']})
        summary['status']='passed'
    finally:
        (output/'summary.json').write_text(json.dumps(summary,indent=2),encoding='utf-8')
        print('Evidence: '+str(output/'summary.json'),flush=True)
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
