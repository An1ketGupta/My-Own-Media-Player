"""Native checks of sound effects, picture effects, deinterlacing, passthrough and bookmarks.

Drives the app through --verify-interface with generated fixtures and isolated data directories,
then plays the exact filter text the app sent through the same engine library into a sound file and
measures it. Standard library plus ffmpeg.
"""
import argparse
import array
from concurrent.futures import ThreadPoolExecutor
import ctypes
import json
import math
import os
from pathlib import Path
import subprocess
import time
import uuid

from verify_m4 import ROOT, png, sha256

COLORS = {'R': (220, 0, 0), 'G': (0, 200, 0), 'B': (0, 0, 220), 'Y': (220, 220, 0)}
MODES = {
    'swapped': ('', 'swapped', 0), 'left': ('', 'left', 0), 'right': ('', 'right', 0), 'mono': ('', 'mono', 0),
    'pitch': ('', 'original', 5),
    'equalizer': ('equalizer = true\nbands = [0, 0, -12, -12, 0, 0, 0, 0, 0, 0]', 'original', 0),
    'headphones': ('spatial = "headphones"', 'original', 0), 'wide': ('spatial = "wide"', 'original', 0),
    'room': ('spatial = "room"', 'original', 0),
    'even': ('even_volume = true', 'original', 0), 'compressor': ('compressor = "strong"', 'original', 0),
}


def fixtures(directory, ffmpeg):
    directory.mkdir(parents=True)

    def run(*args):
        subprocess.run([ffmpeg, '-hide_banner', '-loglevel', 'error', '-y', *args], check=True, cwd=directory)
    video = ['-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p']
    boxes = ','.join(f'drawbox=x={x}:y={y}:w=320:h=180:color=0x{r:02x}{g:02x}{b:02x}:t=fill' for (x, y), (r, g, b) in
                     zip([(0, 0), (320, 0), (0, 180), (320, 180)], COLORS.values()))
    # Low sound on the left and high on the right; quiet for the first half.
    tone = 'aevalsrc=0.5*sin(200*2*PI*t)*(0.1+0.9*gte(t\\,6))|0.5*sin(1000*2*PI*t)*(0.1+0.9*gte(t\\,6)):s=48000:d=20'
    jobs = [
        ('-f', 'lavfi', '-i', f'color=c=black:s=640x360:r=25:d=60,{boxes}', '-f', 'lavfi', '-i', 'sine=frequency=440:duration=60', *video, '-c:a', 'aac', 'colors.mp4'),
        ('-f', 'lavfi', '-i', 'testsrc=s=640x360:r=25:d=30,gblur=sigma=1.5,noise=alls=30:allf=t', *video, '-crf', '10', 'noisy.mkv'),
        ('-f', 'lavfi', '-i', 'testsrc2=s=720x576:r=50:d=30,interlace', *video, '-flags', '+ildct+ilme', '-x264opts', 'tff=1', 'interlaced.mkv'),
        ('-f', 'lavfi', '-i', tone, 'tones.wav'),
        ('-f', 'lavfi', '-i', 'sine=frequency=440:duration=30', '-ac', '6', '-c:a', 'ac3', '-b:a', '448k', 'surround.ac3'),
        ('-f', 'lavfi', '-i', 'testsrc=s=320x240:r=25:d=30', '-f', 'lavfi', '-i', 'sine=frequency=440:duration=30', *video, '-ac', '6', '-c:a', 'ac3', 'surround.mkv')]
    with ThreadPoolExecutor(3) as pool:
        list(pool.map(lambda job: run(*job), jobs))
    run('-display_rotation', '90', '-i', 'colors.mp4', '-c', 'copy', 'phone.mp4')


def layout(image):
    """Which fixture colour is where: 'top-left top-right / bottom-left bottom-right', and the picture size."""
    width, height, rgba = image
    found = {name: [] for name in COLORS}
    for y in range(0, height, 6):
        for x in range(0, width, 6):
            at = (y * width + x) * 4
            pixel = rgba[at:at + 3]
            for name, color in COLORS.items():
                if all(abs(a - b) < 45 for a, b in zip(pixel, color)):
                    found[name].append((x, y))
    assert all(len(v) > 100 for v in found.values()), {k: len(v) for k, v in found.items()}
    everything = [p for v in found.values() for p in v]
    centre = [(min(p[i] for p in everything) + max(p[i] for p in everything)) / 2 for i in (0, 1)]
    places = {}
    for name, points in found.items():
        x, y = (sum(p[i] for p in points) / len(points) for i in (0, 1))
        places[(y > centre[1], x > centre[0])] = name
    spread = [max(p[i] for p in everything) - min(p[i] for p in everything) for i in (0, 1)]
    return ''.join(places.get(k, '?') for k in [(False, False), (False, True), (True, False), (True, True)]), spread


def detail(image):
    """Mean brightness step between neighbouring pixels in the middle of the picture."""
    width, height, rgba = image
    total = count = 0
    for y in range(height // 3, height // 2, 2):
        for x in range(width // 3, width * 2 // 3):
            at = (y * width + x) * 4
            total += abs(rgba[at + 1] - rgba[at + 5])
            count += 1
    return round(total / count, 3)


def play(path, output, values):
    """Play one file through the app's engine library with these values into a sound file."""
    library = ctypes.WinDLL(str(ROOT / 'runtime/mpv/libmpv-2.dll'), winmode=0x100 | 0x800)
    library.mpv_create.restype = ctypes.c_void_p

    class Event(ctypes.Structure):
        _fields_ = [('id', ctypes.c_int), ('error', ctypes.c_int), ('data', ctypes.c_uint64), ('pointer', ctypes.c_void_p)]
    library.mpv_wait_event.restype = ctypes.POINTER(Event)
    handle = ctypes.c_void_p(library.mpv_create())
    options = {'config': 'no', 'vo': 'null', 'ao': 'pcm', 'ao-pcm-file': str(output), 'ao-pcm-waveheader': 'no', 'audio-format': 's16', 'audio-samplerate': '48000', 'untimed': 'yes', 'terminal': 'no',
               'idle': 'once'} | values
    for name, value in options.items():
        assert library.mpv_set_option_string(handle, name.encode(), value.encode()) >= 0, (name, value)
    assert library.mpv_initialize(handle) == 0
    library.mpv_command(handle, (ctypes.c_char_p * 3)(b'loadfile', str(path).encode(), None))
    deadline = time.monotonic() + 30
    while library.mpv_wait_event(handle, ctypes.c_double(.2)).contents.id != 1:
        assert time.monotonic() < deadline, f'{output.name} did not finish'
    library.mpv_terminate_destroy(handle)


def measure(path):
    """Tone strength {channel: {hertz: level}} for the loud half, and the quiet:loud ratio."""
    rate, data = 48000, array.array('h', path.read_bytes())
    frames = len(data) // 2

    def tone(channel, start, hertz):
        part = data[int(start * rate) * 2 + channel:int((start + .5) * rate) * 2 + channel:2]
        step = 2 * math.pi * hertz / rate
        real = sum(v * math.cos(step * i) for i, v in enumerate(part))
        imaginary = sum(v * math.sin(step * i) for i, v in enumerate(part))
        return 2 * math.hypot(real, imaginary) / len(part) / 32768
    result = {side: {hz: round(tone(i, 9, hz), 4) for hz in (200, 267, 1000, 1335)} for i, side in enumerate('LR')}
    return result | {'quiet': round(tone(0, 4, 200) / max(tone(0, 9, 200), 1e-6), 3), 'seconds': round(frames / rate, 2),
                     'peak': max(max(data), -min(data)) / 32768}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/hushframe.exe')
    parser.add_argument('--output-dir', type=Path)
    parser.add_argument('--ffmpeg', default='ffmpeg')
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows native verification required'
    output = (args.output_dir or ROOT / '.build' / ('effects-' + uuid.uuid4().hex)).resolve()
    assert output.is_relative_to(ROOT / '.build'), 'Outputs must be inside .build'
    output.mkdir(parents=True, exist_ok=False)
    binary, media = args.binary.resolve(), output / 'fixtures'
    fixtures(media, args.ffmpeg)
    colors = media / 'colors.mp4'
    summary = {'binary_sha256': sha256(binary), 'sessions': {}, 'status': 'incomplete',
               'limits': 'Generated fixtures, values read back from the engine, app-owned captures and filter output written to files. '
                         'Listening, a real surround receiver and real broadcast recordings are not exercised here.'}

    def run(name, data, steps):
        session, script = output / name, output / (name + '-script.json')
        script.write_text(json.dumps({'output': str(session), 'steps': [dict(at=round(t, 2), action=x, **v) for t, x, v in steps]}), encoding='utf-8')
        with (output / (name + '.stderr')).open('w', encoding='utf-8') as stderr:
            process = subprocess.Popen([str(binary), '--runtime-dir', str(ROOT / 'runtime/mpv'), '--data-dir', str(data), '--verify-interface', str(script)],
                                       stdout=subprocess.DEVNULL, stderr=stderr)
            try:
                assert process.wait(timeout=steps[-1][0] + 20) == 0, f'App process failed in {name}'
            finally:
                if process.poll() is None:
                    process.terminate()
        report = json.loads((session / 'report.json').read_text(encoding='utf-8'))
        assert report['completed_steps'] == report['expected_steps'], f'Probe did not finish {name}'
        images = {}
        for capture in report['captures']:
            rgba = (session / (capture['name'] + '.rgba')).read_bytes()
            png(session / (capture['name'] + '.png'), capture['width'], capture['height'], rgba)
            images[capture['name']] = (capture['width'], capture['height'], rgba)
        summary['sessions'][name] = report['records']
        return {r['name']: r | r['features']['effects'] for r in report['records'] if 'features' in r}, images

    def s(t, action, **values):
        return (t, action, values)

    def key(t, name, **modifiers):
        return s(t, 'key', key=name, **modifiers)

    def rec(t, name):
        return s(t, 'record', name=name)

    def values(t, name):
        """Read the engine values back and record them; takes .8 seconds."""
        return [s(t, 'information'), rec(t + .7, name), s(t + .75, 'information')]

    def check_picture():
        steps, at = [s(2.5, 'open', path=str(colors)), key(4, 'Space'), s(4.5, 'capture', name='plain')], 4.7
        for name, action in [('r90', key(0, 'R')), ('r180', key(0, 'R')), ('flip-h', s(0, 'picture', flip=[True, False])),
                             ('flip-v', s(0, 'picture', flip=[False, True])), ('r90-flip-h', s(0, 'picture', turns=1, flip=[True, False]))]:
            steps += [(at, *action[1:]), s(at + .7, 'capture', name=name)]
            at += .8
        steps += [key(at, 'S', shift=True), rec(at + .7, 'snapshot')]
        at += .8
        for name, change in [('gray', [0, 0, -100, 0, 0]), ('dark', [-40, 0, 0, 0, 0]), ('hue', [0, 0, 0, 60, 0]), ('contrast', [0, -50, 0, 0, 0]), ('gamma', [0, 0, 0, 0, 50])]:
            steps += [s(at, 'picture', colors=change), s(at + .5, 'capture', name=name)]
            at += .6
        steps += [s(at, 'picture', colors=[1, 2, 3, 4, 5], sharpen=3, smooth=True), *values(at + .3, 'values'),
                  s(at + 1.2, 'command', id='colors'), s(at + 1.6, 'capture', name='colors-panel'), key(at + 1.7, 'Escape'),
                  s(at + 1.9, 'open', path=str(media / 'phone.mp4')), key(at + 3.4, 'Space'), s(at + 3.8, 'capture', name='phone'), *values(at + 3.9, 'next-file'),
                  s(at + 4.8, 'picture', flip=[True, False]), s(at + 5.6, 'capture', name='phone-flip'),
                  s(at + 5.7, 'picture', turns=1), s(at + 6.4, 'capture', name='phone-r90'), s(at + 6.5, 'close')]
        data = output / 'data-picture'
        r, images = run('picture', data, steps)
        seen = {k: layout(images[k]) for k in ['plain', 'r90', 'r180', 'flip-h', 'flip-v', 'r90-flip-h', 'phone', 'phone-flip', 'phone-r90']}
        summary['layouts'] = seen
        assert [seen[k][0] for k in ['plain', 'r90', 'r180', 'flip-h', 'flip-v', 'r90-flip-h']] == ['RGBY', 'BRYG', 'YBGR', 'GRYB', 'BYRG', 'RBGY'], seen
        assert seen['plain'][1][0] > seen['plain'][1][1] and seen['r90'][1][0] < seen['r90'][1][1], 'A quarter turn makes the picture tall'
        a, b, c, d = seen['phone'][0]
        assert seen['phone'][1][0] < seen['phone'][1][1] and (a, b, c, d) != tuple('RGBY'), seen['phone']
        assert seen['phone-flip'][0] == b + a + d + c and seen['phone-r90'][0] == c + a + d + b, seen
        assert abs(seen['phone-flip'][1][0] - seen['phone'][1][0]) < 20, 'A flip keeps the shape of a phone video'

        def patch(name, color='R'):
            """Mean colour of an area that shows `color` in the plain capture."""
            width, height, rgba = images['plain']
            spots = [i for i in range(0, width * height * 4, 4 * 37) if all(abs(x - y) < 45 for x, y in zip(rgba[i:i + 3], COLORS[color]))]
            return [sum(images[name][2][i + n] for i in spots) / len(spots) for n in range(3)]
        shades = summary['shades'] = {k: [round(v) for v in patch(k)] for k in ['plain', 'gray', 'dark', 'hue', 'contrast', 'gamma']}
        assert max(shades['gray']) - min(shades['gray']) < 12, shades
        assert sum(shades['dark']) < sum(shades['plain']) - 30 and shades['contrast'][0] < shades['plain'][0] - 30, shades
        assert max(abs(a - b) for a, b in zip(shades['hue'], shades['plain'])) > 40 and sum(shades['gamma']) > sum(shades['plain']) + 10, shades
        engine = r['values']['engine']
        assert [round(float(engine[k])) for k in ['brightness', 'contrast', 'saturation', 'hue', 'gamma']] == [1, 2, 3, 4, 5], engine
        assert float(engine['sharpen']) == 2 and engine['deband'] == 'yes', engine
        engine = r['next-file']['engine']
        assert (float(engine['brightness']), float(engine['sharpen']), engine['deband'], engine['video-rotate'], engine['vf']) == (0, 0, 'no', '0', ''), engine
        shots = list((data / 'Snapshots').iterdir())
        assert len(shots) == 1 and r['snapshot']['notice'].startswith('Snapshot saved'), r['snapshot']
        summary['snapshot_size'] = [int.from_bytes(shots[0].read_bytes()[i:i + 4], 'big') for i in (16, 20)]

    def check_video_filters():
        noisy, old = media / 'noisy.mkv', media / 'interlaced.mkv'
        r, images = run('filters', output / 'data-filters', [
            s(2.5, 'open', path=str(noisy)), s(4.5, 'capture', name='plain'), s(4.6, 'picture', sharpen=2), s(5.4, 'capture', name='sharpen'),
            s(5.5, 'picture', denoise=2), s(6.5, 'capture', name='denoise'), *values(6.6, 'progressive'),
            s(7.5, 'open', path=str(old)), *values(9.5, 'automatic'), key(10.4, 'D'), *values(12.5, 'on'), key(13.4, 'D'), *values(19.5, 'off'), s(20.4, 'close')])
        found = summary['detail'] = {k: detail(images[k]) for k in images}
        assert found['sharpen'] > found['plain'] * 1.1 and found['denoise'] < found['plain'] * .85, found
        rates = summary['frame_rates'] = {k: float(r[k]['engine']['estimated-vf-fps']) for k in ['progressive', 'automatic', 'on', 'off']}
        for name, expected in [('progressive', 25), ('automatic', 50), ('on', 50), ('off', 25)]:
            assert abs(rates[name] - expected) < 1, rates
        assert r['on']['notice'] == 'Deinterlacing: On', r['on']['notice']

    def check_sound():
        data, steps, at = output / 'data-sound', [s(2.5, 'open', path=str(media / 'tones.wav')), *values(3.8, 'normal')], 4.7
        for name, (settings, stereo, semitones) in MODES.items():
            steps += [s(at, 'sound', settings=settings if stereo == 'original' else ''), s(at, 'file_sound', stereo=stereo, semitones=semitones), *values(at + .2, name)]
            at += 1
        steps += [s(at, 'open', path=str(colors)), *values(at + 1.2, 'next-file'),
                  s(at + 2.1, 'sound', settings='equalizer = true\npreamp = -6\nbands = [6, 5, 2, 0, -1, -2, 0, 2, 3, 3]\neven_volume = true\nspatial = "wide"'),
                  s(at + 2.2, 'size', width=1100, height=700), key(at + 2.3, 'E', ctrl=True), s(at + 3.1, 'capture', name='sound-panel'), rec(at + 3.2, 'panel'),
                  s(at + 3.3, 'size', width=640, height=400), s(at + 4, 'capture', name='sound-panel-small'), key(at + 4.1, 'Escape'), rec(at + 4.3, 'closed'),
                  *values(at + 4.4, 'saved'), s(at + 5.4, 'close')]
        r, _ = run('sound', data, steps)
        assert r['normal']['engine']['af'] == '' and float(r['normal']['engine']['pitch']) == 1, r['normal']['engine']
        assert r['next-file']['stereo'] == 'original' and r['next-file']['pitch'] == 0, 'Stereo mode and pitch belong to one file'
        assert r['panel']['preset'] == 'Dance' and r['panel']['panel_open'] and not r['closed']['panel_open'], r['panel']

        def measured(name):
            engine, target = r[name]['engine'], output / f'sound-{name}.raw'
            play(media / 'tones.wav', target, {k: engine[k] for k in ['af', 'pitch'] if engine[k]} | {'audio-channels': 'stereo'})
            return name, measure(target)
        with ThreadPoolExecutor(4) as pool:
            m = summary['sound'] = dict(pool.map(measured, ['normal', *MODES]))
        full, none = .4, .02
        assert m['normal']['L'][200] > full and m['normal']['R'][1000] > full and m['normal']['L'][1000] < none, m['normal']
        assert m['swapped']['L'][1000] > full and m['swapped']['R'][200] > full and m['swapped']['L'][200] < none, m['swapped']
        assert m['left']['L'][200] > full and m['left']['R'][200] > full and m['left']['R'][1000] < none, m['left']
        assert m['right']['L'][1000] > full and m['right']['R'][1000] > full and m['right']['L'][200] < none, m['right']
        assert all(.2 < m['mono'][side][hz] < .3 for side in 'LR' for hz in (200, 1000)), m['mono']
        assert m['pitch']['L'][267] > .3 and m['pitch']['R'][1335] > .3 and m['pitch']['L'][200] < .05, m['pitch']
        assert abs(m['pitch']['seconds'] - m['normal']['seconds']) < .2, 'Pitch keeps the speed'
        assert m['equalizer']['L'][200] < .25 * m['normal']['L'][200] and m['equalizer']['R'][1000] > .9 * m['normal']['R'][1000], m['equalizer']
        assert m['headphones']['R'][200] > .05 and m['room'] != m['normal'], m['headphones']
        # Widening subtracts a little of the other side, in opposite phase.
        assert m['wide']['L'][1000] > .1, m['wide']
        assert m['even']['quiet'] > 3 * m['normal']['quiet'] and m['compressor']['quiet'] > 2 * m['normal']['quiet'], (m['even'], m['compressor'])
        assert all(v['peak'] < 1 for v in m.values()), {k: v['peak'] for k, v in m.items()}

        saved = (data / 'settings.toml').read_text(encoding='utf-8')
        assert all(line in saved for line in ['equalizer = true', 'even_volume = true', 'spatial = "wide"', 'bands = [6.0, 5.0,']), saved
        again, _ = run('sound-restored', data, [s(2.5, 'open', path=str(colors)), *values(4, 'restored'), s(5, 'close')])
        assert again['restored']['engine']['af'] == r['saved']['engine']['af'] != '', again['restored']['engine']

    def check_passthrough():
        """No receiver is attached: the device refuses, and the file must play decoded instead."""
        steps, at = [s(2.4, 'sound', settings='passthrough = "basic"\neven_volume = true')], 2.6
        for name in ['surround.ac3', 'surround.mkv']:
            steps += [s(at, 'open', path=str(media / name)), rec(at + 4.5, name), *values(at + 5, name + '-later'),
                      s(at + 6, 'sound', settings=''), s(at + 6.5, 'sound', settings='passthrough = "basic"\neven_volume = true')]
            at += 7
        r, _ = run('passthrough', output / 'data-passthrough', [*steps, s(at, 'close')])
        summary['passthrough'] = {k: [v['passthrough_refused'], v['position'], v['engine'].get('audio-params/format')] for k, v in r.items()}
        for name in ['surround.ac3', 'surround.mkv']:
            first, later = r[name], r[name + '-later']
            if later['passthrough_refused']:
                assert later['engine']['audio-spdif'] == '' and 'dynaudnorm' in later['engine']['af'], later['engine']
            else:
                assert later['engine']['audio-params/format'].startswith('spdif'), later['engine']
            assert not first['error'] and later['position'] > first['position'] + .5, (first['position'], later['position'])

    def check_visual_sound():
        """Visuals are drawn from decoded sound: passthrough must give way, also after they are switched off."""
        steps = [s(2.4, 'sound', settings='passthrough = "basic"\neven_volume = true'), s(2.6, 'command', id='visuals'),
                 s(3, 'open', path=str(media / 'surround.ac3')), *values(5.5, 'visual')]
        steps += [s(6.5 + .2 * i, 'command', id='visuals') for i in range(3)] + [*values(9.5, 'visual-off'), s(10.6, 'close')]
        r, _ = run('visual-sound', output / 'data-visual-sound', steps)
        assert r['visual-off']['position'] > r['visual']['position'] + 2, {k: v['position'] for k, v in r.items()}
        for v in r.values():
            engine = v['engine']
            assert not v['error'] and engine['audio-spdif'] == '' and 'dynaudnorm' in engine['af'], (v['error'], engine)
            assert engine.get('audio-params/format', 'spdif')[:5] != 'spdif', engine

    def check_bookmarks():
        data = output / 'data-bookmarks'
        r, _ = run('bookmarks', data, [
            s(2.5, 'open', path=str(colors)), key(4, 'Space'), s(4.2, 'jump', text='0:30'), key(4.9, 'B'), s(5.3, 'jump', text='0:10'), key(6, 'B'), rec(6.4, 'added'),
            key(6.5, 'B'), rec(6.8, 'twice'), s(6.9, 'bookmark', index=2, name='  Göl kenarı '), s(7.2, 'bookmark', index=1, name=' '), rec(7.5, 'renamed'),
            key(7.6, 'B', ctrl=True), s(8.2, 'capture', name='bookmarks'), key(8.3, 'Escape'),
            s(8.4, 'clear_history'), s(8.6, 'open', path=str(media / 'noisy.mkv')), rec(10, 'other-file'), s(10.2, 'close')])

        def marks(record):
            return [(round(ms / 1000, 1), name) for ms, name in record['bookmarks']]
        assert marks(r['added']) == [(10, 'Bookmark 2'), (30, 'Bookmark 1')] and r['added']['notice'].startswith('Bookmark at 0:10'), r['added']
        assert marks(r['twice']) == marks(r['added'])
        assert marks(r['renamed']) == [(10, 'Bookmark 2'), (30, 'Göl kenarı')] and '1 to 120' in (r['renamed']['warning'] or ''), r['renamed']
        assert marks(r['other-file']) == []
        r, _ = run('bookmarks-restored', data, [s(2.5, 'open', path=str(colors)), rec(4, 'restored'), s(4.1, 'bookmark', index=1), rec(4.5, 'deleted'), s(4.6, 'close')])
        assert marks(r['restored']) == [(10, 'Bookmark 2'), (30, 'Göl kenarı')], r['restored']
        assert marks(r['deleted']) == [(30, 'Göl kenarı')], r['deleted']

    try:
        # More than three windows at once delays loading enough to miss the scripted times.
        with ThreadPoolExecutor(3) as pool:
            results = {check.__name__: pool.submit(check) for check in [check_sound, check_picture, check_passthrough, check_visual_sound, check_video_filters, check_bookmarks]}
        failures = {name: f'{type(e).__name__}: {e}'[:1500] for name, result in results.items() if (e := result.exception())}
        for name, text in failures.items():
            print(name, 'failed:', text)
        assert not failures, ', '.join(failures)
        summary['status'] = 'passed'
    finally:
        (output / 'summary.json').write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding='utf-8')
        print(f"{summary['status']}. Evidence: {output / 'summary.json'}")


if __name__ == '__main__':
    main()
