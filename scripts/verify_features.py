"""Native checks of the everyday playback, picture, sound and shortcut features.

Drives the release app through --verify-interface with generated fixtures and isolated data
directories. Real second launches exercise the open-window handoff. Standard library plus ffmpeg.
"""
import argparse
import ctypes
from concurrent.futures import ThreadPoolExecutor
import json
import os
from pathlib import Path
import struct
import subprocess
import threading
import time
import uuid
from ctypes import wintypes

from verify_m4 import ROOT, png, sha256


def fixtures(directory, ffmpeg):
    directory.mkdir(parents=True)

    def run(*args):
        subprocess.run([ffmpeg, '-hide_banner', '-loglevel', 'error', '-y', *args], check=True, cwd=directory)

    (directory / 'chapters.txt').write_text(
        ';FFMETADATA1\ntitle=Chapter test\n' + ''.join(
            f'[CHAPTER]\nTIMEBASE=1/1\nSTART={a}\nEND={b}\n{t}' for a, b, t in
            [(0, 20, 'title=Opening\n'), (20, 40, 'title=Zweites Kapitel ü\n'), (40, 60, '')]), encoding='utf-8')
    # Green picture with 80-pixel magenta bars at the left and right: a 4:3 crop removes exactly those.
    run('-f', 'lavfi', '-i', 'color=c=0x00c000:s=640x360:r=25:d=60,drawbox=x=0:w=80:h=360:color=0xc000c0:t=fill,'
        'drawbox=x=560:w=80:h=360:color=0xc000c0:t=fill', '-f', 'lavfi', '-i', 'sine=frequency=440:duration=60',
        '-i', 'chapters.txt', '-map_metadata', '2', '-map', '0:v', '-map', '1:a', '-c:v', 'libx264', '-preset',
        'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', 'chapters.mkv')
    folder = directory / 'Season 1'
    folder.mkdir()
    for name in ['Ep 10', 'Ep 2', 'Ep 1']:
        run('-f', 'lavfi', '-i', 'color=c=blue:s=320x240:r=10:d=30', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', f'Season 1/{name}.mp4')
    (folder / 'notes.txt').write_text('not media')
    (directory / 'Empty').mkdir()
    (directory / 'cyrillic.srt').write_bytes(
        '1\n00:00:00,000 --> 00:01:00,000\nПривет ШШШШ мир\n'.encode('cp1251'))


def windows(pid):
    """Visible top-level windows of one test process as {handle: (class name, always on top)}."""
    user = ctypes.WinDLL('user32')
    found = {}

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visit(window, _):
        owner, name = wintypes.DWORD(), ctypes.create_unicode_buffer(128)
        user.GetWindowThreadProcessId(wintypes.HWND(window), ctypes.byref(owner))
        if owner.value == pid and user.IsWindowVisible(wintypes.HWND(window)):
            user.GetClassNameW(wintypes.HWND(window), name, 128)
            found[window] = (name.value, bool(user.GetWindowLongW(wintypes.HWND(window), -20) & 8))
        return True
    user.EnumWindows(visit, 0)
    return found


def answer_folder_dialog(pid, folder):
    """Choose `folder` in this test process's folder dialog, or cancel it when None. True when it closed."""
    user = ctypes.WinDLL('user32')
    user.GetDlgItem.restype = wintypes.HWND
    user.GetDlgItem.argtypes = [wintypes.HWND, ctypes.c_int]
    user.SendMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
    user.PostMessageW.argtypes = user.SendMessageW.argtypes
    deadline = time.monotonic() + 8
    while time.monotonic() < deadline:
        dialog = next((w for w, (name, _) in windows(pid).items() if name == '#32770'), None)
        # 1152 is the folder name box, 1 the Select button and 2 Cancel.
        edit = dialog and user.GetDlgItem(dialog, 1152)
        if edit:
            time.sleep(.7)
            if folder:
                text = ctypes.create_unicode_buffer(str(folder))
                user.SendMessageW(edit, 0x000C, 0, ctypes.addressof(text))
            user.PostMessageW(user.GetDlgItem(dialog, 1 if folder else 2), 0x00F5, 0, 0)
            while time.monotonic() < deadline:
                if dialog not in windows(pid):
                    return True
                time.sleep(.05)
        time.sleep(.05)
    return False


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/hushframe.exe')
    parser.add_argument('--output-dir', type=Path)
    parser.add_argument('--ffmpeg', default='ffmpeg')
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows native verification required'
    output = (args.output_dir or ROOT / '.build' / ('features-' + uuid.uuid4().hex)).resolve()
    assert output.is_relative_to(ROOT / '.build'), 'Outputs must be inside .build'
    output.mkdir(parents=True, exist_ok=False)
    binary = args.binary.resolve()
    media = output / 'fixtures'
    fixtures(media, args.ffmpeg)
    video, folder = media / 'chapters.mkv', media / 'Season 1'
    episodes = [folder / f'Ep {n}.mp4' for n in (1, 2, 10)]
    summary = {'binary_sha256': sha256(binary), 'sessions': {}, 'status': 'incomplete',
               'limits': 'Generated fixtures, confirmed engine values, app-owned captures and real second launches. '
                         'Audible effect, unplugging a sound device, pressing real media keys '
                         'are not exercised here.'}
    base = [str(binary), '--runtime-dir', str(ROOT / 'runtime/mpv')]

    def run(name, data, steps, launches=(), watch=None):
        """Run one probe session. `launches` are (seconds, [paths], count-at-once) second starts.
        `watch` runs beside the session with the app's process id."""
        # Loading takes 0.25 to 1.7 s here, and longer on a busy computer. Each 'slack' step moves
        # everything after it, launches included, by three seconds.
        slack = [t for t, action, _ in steps if action == 'slack']
        later = lambda t: t + 3 * sum(at < t for at in slack)
        steps = [(later(t), action, values) for t, action, values in steps if action != 'slack']
        launches = [(later(t), groups) for t, groups in launches]
        session, script = output / name, output / (name + '-script.json')
        script.write_text(json.dumps({'output': str(session), 'steps': [dict(at=t, action=x, **v) for t, x, v in steps]},
                                     ensure_ascii=False), encoding='utf-8')
        errors = []

        def launch(at, groups):
            time.sleep(at)
            started = time.monotonic()
            others = [subprocess.Popen([*base, '--data-dir', str(data), *paths], cwd=media,
                                       stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL) for paths in groups]
            for other in others:
                try:
                    if other.wait(timeout=5) != 0:
                        errors.append('second launch failed')
                except subprocess.TimeoutExpired:
                    errors.append('second launch opened its own window')
                    other.terminate()
            summary.setdefault('handoff_seconds', []).append(round(time.monotonic() - started, 3))
        threads = [threading.Thread(target=launch, args=item) for item in launches]
        with (output / (name + '.stderr')).open('w', encoding='utf-8') as stderr:
            process = subprocess.Popen([*base, '--data-dir', str(data), '--verify-interface', str(script)],
                                       stdout=subprocess.DEVNULL, stderr=stderr)
            if watch:
                threads.append(threading.Thread(target=watch, args=(process.pid,)))
            for thread in threads:
                thread.start()
            try:
                assert process.wait(timeout=steps[-1][0] + 20) == 0, f'App process failed in {name}'
            finally:
                if process.poll() is None:
                    process.terminate()
                for thread in threads:
                    thread.join()
        assert not errors, errors
        report = json.loads((session / 'report.json').read_text(encoding='utf-8'))
        assert report['completed_steps'] == report['expected_steps'], f'Probe did not finish {name}'
        images = {}
        for capture in report['captures']:
            rgba = (session / (capture['name'] + '.rgba')).read_bytes()
            png(session / (capture['name'] + '.png'), capture['width'], capture['height'], rgba)
            images[capture['name']] = (capture['width'], capture['height'], rgba)
        summary['sessions'][name] = report['records']
        return {r['name']: r | r['features'] for r in report['records'] if 'features' in r}, images

    def s(t, action, **values):
        return (t, action, values)

    def c(t, command):
        return s(t, 'command', id=command)

    def rec(t, name):
        return s(t, 'record', name=name)

    def names(record):
        return [e['name'] for e in record['queue']]

    def near(value, expected, tolerance):
        assert value is not None and abs(value - expected) <= tolerance, (value, expected)

    def widths(image):
        """Green and magenta pixel counts on the row a third of the way down."""
        width, height, rgba = image
        row = [rgba[i:i + 3] for i in range(height // 3 * width * 4, (height // 3 + 1) * width * 4, 4)]
        green = sum(p[1] > 150 and p[0] < 60 and p[2] < 60 for p in row)
        magenta = sum(p[0] > 150 and p[2] > 150 and p[1] < 60 for p in row)
        return green, magenta

    def bright(image, blue):
        """Bright subtitle pixels in the middle columns; `blue` False selects yellow ones."""
        width, height, rgba = image
        return sum(rgba[i] > 200 and rgba[i + 1] > 200 and (rgba[i + 2] > 200) == blue
                   for y in range(height // 2, height) for i in range((y * width + width // 4) * 4, (y * width + width * 3 // 4) * 4, 4))

    def yellow(image):
        """Where yellow subtitle pixels are, above the playback controls."""
        width, height, rgba = image
        return {i for i in range(height // 2 * width * 4, height * 4 // 5 * width * 4, 4)
                if rgba[i] > 200 and rgba[i + 1] > 200 and rgba[i + 2] < 100}

    def check_early_open():
        # A file opened while the playback engine is still starting plays once it is ready.
        r, _ = run('early-open', output / 'data-early', [
            s(0, 'open', path=str(video)), rec(0.01, 'asked'), s(0.1, 'slack'), rec(4, 'opened'),
            # Nothing else touches the window between Stop and the record.
            s(4.1, 'stop'), rec(5.6, 'stopped'), s(5.7, 'close')])
        assert r['asked']['phase'] == 'Empty' and not r['asked']['warning'], r['asked']
        assert r['opened']['phase'] == 'Ready' and r['opened']['media'] == 'chapters.mkv', r['opened']
        assert not r['opened']['warning'], r['opened']
        assert r['stopped']['home'], 'The home screen is drawn as soon as playback stops'

    def check_playback():
        # Position, loop, sound
        r, _ = run('playback', output / 'data-playback', [
            s(2.5, 'open', path=str(video)), s(2.6, 'slack'), rec(4, 'opened'), s(4.1, 'key', key='Space'), s(4.4, 'jump', text='0:10'), rec(5, 'jumped'),
            s(5.1, 'key', key='Period'), s(5.8, 'key', key='Period'), rec(6.6, 'stepped'),
            s(6.7, 'key', key='Comma'), rec(7.6, 'stepped-back'),
            s(7.7, 'key', key='PageDown', shift=True), rec(8.4, 'chapter-next'),
            s(8.5, 'key', key='PageDown', shift=True), s(9, 'key', key='PageDown', shift=True), rec(9.4, 'chapter-last'),
            s(9.5, 'key', key='PageUp', shift=True), rec(10, 'chapter-back'),
            s(10.1, 'jump', text='1:75'), rec(10.4, 'jump-typo'), s(10.5, 'jump', text='5:00'), rec(10.8, 'jump-late'),
            s(10.9, 'jump', text='30'), s(11.5, 'key', key='L'), rec(11.9, 'loop-start'), s(12, 'jump', text='31'),
            s(12.6, 'key', key='L'), rec(13, 'loop-set'), s(13.05, 'capture', name='loop-marks'), s(13.1, 'jump', text='30.2'), s(13.5, 'key', key='Space'), rec(17, 'looping'),
            s(17.2, 'key', key='L'), rec(17.6, 'loop-cleared'),
            *[s(17.7 + i / 10, 'key', key='K') for i in range(3)], *[s(18 + i / 20, 'key', key='Up') for i in range(20)],
            rec(19.6, 'sound'), s(19.7, 'information'), rec(20.6, 'information'), s(20.7, 'capture', name='information'),
            s(20.8, 'key', key='Space'), s(21, 'jump', text='59.88'), *[s(21.6 + i / 2, 'key', key='Period') for i in range(5)],
            rec(25, 'last-frame'),
            s(25.1, 'jump', text='58.5'), s(25.6, 'key', key='L'), s(25.8, 'key', key='Space'), rec(28.5, 'half-loop-ended'),
            s(28.6, 'open', path=str(video)), s(28.7, 'slack'), s(29, 'key', key='Period'), s(29.1, 'key', key='Space'), rec(29.7, 'played-after-step'),
            s(29.8, 'key', key='Space'), s(30.1, 'jump', text='58.5'),
            s(30.6, 'key', key='Period'), s(30.62, 'key', key='Space'), rec(34, 'stepped-then-ended'),
            s(34.1, 'open', path=str(episodes[0])), s(34.2, 'slack'), rec(35.7, 'next-file'), s(35.8, 'close')])
        assert [t for t, _ in r['opened']['chapters']] == ['Opening', 'Zweites Kapitel ü', None], r['opened']['chapters']
        assert [round(t) for _, t in r['opened']['chapters']] == [0, 20, 40]
        near(r['jumped']['position'], 10, .05)
        assert not r['jumped']['jump_open'], 'The panel closes after a jump'
        near(r['stepped']['position'] - r['jumped']['position'], .08, .011)
        near(r['stepped-back']['position'] - r['jumped']['position'], .04, .011)
        assert all(r[k]['paused'] and r[k]['phase'] == 'Ready' for k in ['stepped', 'stepped-back', 'last-frame'])
        near(r['chapter-next']['position'], 20, .1)
        near(r['chapter-last']['position'], 40, .1)
        assert r['chapter-last']['notice'] == 'No more chapters in that direction'
        near(r['chapter-back']['position'], 20, .1)
        assert r['jump-typo']['jump_open'] and 'Type a time' in r['jump-typo']['jump_error']
        assert 'past the end' in r['jump-late']['jump_error']
        near(r['loop-start']['loop'][0], 30, .05)
        assert r['loop-start']['loop'][1] is None and r['loop-start']['engine_loop'] == [None, None]
        near(r['loop-set']['engine_loop'][0], 30, .05)
        near(r['loop-set']['engine_loop'][1], 31, .05)
        assert not r['looping']['paused'] and 29.9 <= r['looping']['position'] <= 31.2, r['looping']['position']
        assert r['loop-cleared']['engine_loop'] == [None, None]
        near(r['sound']['audio_delay'], .15, .001)
        assert r['sound']['volume'] == 150, r['sound']['volume']
        info = r['information']['information']
        assert info['Video.Resolution'] == '640 × 360' and 'H.264' in info['Video.Codec'] and info['Video.Frame rate'] == '25 fps', info
        assert 'AAC' in info['Audio.Codec'] and info['File.Duration'] == '1:00', info
        near(r['last-frame']['position'], 59.96, .05)
        assert r['half-loop-ended']['phase'] == 'Ended', 'A loop start alone must not repeat the file'
        assert not r['played-after-step']['paused'], 'Play right after a step taken while playing must play'
        assert r['stepped-then-ended']['phase'] == 'Ended', 'Playing on after a frame step must still finish the file'
        fresh = r['next-file']
        assert fresh['media'] == 'Ep 1.mp4' and fresh['audio_delay'] == 0 and fresh['loop'] == [None, None] and not fresh['chapters'], fresh

    def check_picture():
        # Picture and subtitles. While paused, the engine needs 0.6 to 0.8 s to show a new aspect ratio.
        data = output / 'data-picture'
        r, images = run('picture', data, [
            s(2.5, 'open', path=str(video)), s(2.6, 'slack'), s(3.6, 'key', key='Space'), s(4, 'capture', name='plain'),
            c(4.2, 'aspect_ratio'), c(4.3, 'aspect_ratio'), s(5.2, 'capture', name='aspect-4-3'), rec(5.25, 'aspect'),
            c(5.3, 'crop'), c(5.4, 'crop'), s(6, 'capture', name='aspect-and-crop'),
            *[c(6.1 + i / 10, 'aspect_ratio') for i in range(8)], s(7.6, 'capture', name='crop-4-3'), rec(7.7, 'crop'),
            *[c(7.8 + i / 10, 'crop') for i in range(8)], c(8.8, 'zoom'), c(8.9, 'zoom'), c(9, 'zoom'), c(9.1, 'zoom'),
            s(9.7, 'capture', name='zoom-50'), rec(9.8, 'zoomed'), s(9.9, 'key', key='S', shift=True), rec(10.7, 'snapshot'),
            s(10.8, 'key', key='S', shift=True), rec(11.5, 'snapshot-again'),
            c(11.6, 'zoom'), c(11.7, 'zoom'), s(11.8, 'subtitle', path=str(media / 'cyrillic.srt')), s(12.6, 'capture', name='subtitle'),
            s(12.7, 'subtitle_style', scale=2, font='Georgia', color='yellow', encoding='auto'), s(13.4, 'capture', name='subtitle-large'),
            s(13.5, 'subtitle_style', scale=2, font='Georgia', color='yellow', encoding='cp1252'), s(14.6, 'capture', name='subtitle-wrong'),
            s(14.7, 'subtitle_style', scale=2, font='Georgia', color='yellow', encoding='cp1251'), rec(15.6, 'encoding'),
            s(15.7, 'capture', name='subtitle-cp1251'), s(16, 'key', key='D', alt=True), s(16.6, 'capture', name='video-menu'),
            s(16.8, 'open', path=str(video)), s(16.9, 'slack'), rec(18.5, 'reopened'), s(18.6, 'close')])
        plain, aspect, both, crop, zoom = (widths(images[k]) for k in ['plain', 'aspect-4-3', 'aspect-and-crop', 'crop-4-3', 'zoom-50'])
        summary['picture_widths'] = {'plain': plain, 'aspect': aspect, 'both': both, 'crop': crop, 'zoom': zoom}
        assert plain[1] > 100, plain
        # The picture area is the window without 10 points at each edge. 16:9 fills its width there,
        # and 4:3 its height.
        width, height = images['plain'][:2]
        edges = 20 * width / 1100
        near(sum(aspect) / sum(plain), (height - edges) * (4 / 3) / (width - edges), .01)
        assert aspect[1] > 50, 'Changing the aspect ratio keeps the whole picture'
        near(both[1], aspect[1], 6)
        assert crop[1] <= 4 and crop[0] > 600, ('A 4:3 crop removes exactly the bars', crop)
        near(sum(zoom) / sum(plain), .5, .02)
        assert r['zoomed']['engine_picture'][:2] == ['-2.000000', ''], r['zoomed']['engine_picture']
        shots = sorted((data / 'Snapshots').iterdir())
        assert len(shots) == 2 and shots[0].name.startswith('chapters 0-00-0'), shots
        for shot in shots:
            raw = shot.read_bytes()
            assert raw[:8] == b'\x89PNG\r\n\x1a\n' and struct.unpack('!2I', raw[16:24]) == (640, 360), shot
        assert r['snapshot']['notice'].startswith('Snapshot saved: chapters'), r['snapshot']
        small, large = bright(images['subtitle'], True), bright(images['subtitle-large'], False)
        summary['subtitle_pixels'] = {'white 100%': small, 'yellow 200%': large}
        assert small > 200 and large > 2 * small, (small, large)
        auto, wrong, right = (yellow(images[k]) for k in ['subtitle-large', 'subtitle-wrong', 'subtitle-cp1251'])
        summary['encoding_pixels'] = {'auto': len(auto), 'wrong differs': len(auto ^ wrong), 'right differs': len(auto ^ right)}
        assert auto and len(auto ^ wrong) > len(auto) / 2, 'A wrong encoding garbles the text'
        assert len(auto ^ right) < len(auto) / 50, 'The right encoding reads like the detected one'
        assert r['encoding']['subtitle_style'] == ['2', 'Georgia', 'yellow', 'cp1251'] and not r['encoding']['warning']
        assert r['reopened']['engine_picture'][:2] == ['-2.000000', ''] and float(r['reopened']['engine_picture'][2]) == 0

    def check_shell():
        # Folder, shuffle, one window, shortcuts
        data = output / 'data-shell'
        r, _ = run('shell', data, [
            s(2.5, 'drop', paths=[str(folder)]), s(2.6, 'slack'), rec(4, 'folder'), s(4.1, 'drop', paths=[str(media / 'Empty')]), rec(4.6, 'empty-folder'),
            s(5.6, 'slack'), rec(7.5, 'handed-over'), rec(10.5, 'together'), rec(13.5, 'folder-handed-over'),
            c(13.6, 'shuffle'), c(13.7, 'always_on_top'), rec(14, 'shuffle'),
            s(14.1, 'shortcuts_panel'), s(14.2, 'record_shortcut', id='mute'), s(14.3, 'key', key='V', ctrl=True), rec(14.6, 'reserved'),
            s(14.7, 'key', key='F', alt=True), rec(15, 'menu-key'), s(15.1, 'key', key='Space'), rec(15.4, 'moved'),
            s(15.5, 'record_shortcut', id='crop'), s(15.6, 'capture', name='shortcuts'), s(15.9, 'key', key='Escape'), rec(16.1, 'cancelled'),
            s(16.2, 'key', key='Escape'), s(16.4, 'key', key='Space'), rec(16.9, 'muted'),
            s(17.2, 'audio_device', name='wasapi/{missing}'),
            s(17.4, 'open', path=str(video)), s(17.5, 'slack'), rec(19, 'missing-device'), s(19.2, 'close')],
            launches=[(5.5, [['chapters.mkv']]), (8.5, [[str(p)] for p in episodes]), (11.5, [['Season 1']])])
        assert names(r['folder']) == ['Ep 1.mp4', 'Ep 2.mp4', 'Ep 10.mp4'] and r['folder']['media'] == 'Ep 1.mp4', r['folder']
        assert 'no audio or video files' in r['empty-folder']['warning'] and names(r['empty-folder']) == names(r['folder'])
        assert names(r['handed-over']) == ['chapters.mkv'] and r['handed-over']['phase'] == 'Ready', names(r['handed-over'])
        assert sorted(names(r['together'])) == sorted(p.name for p in episodes), ('Files opened together share the queue', names(r['together']))
        assert names(r['folder-handed-over']) == names(r['folder'])
        assert r['shuffle']['shuffle'] and r['shuffle']['on_top'] and names(r['shuffle']) == names(r['folder'])
        assert r['reserved']['recording'] == 'mute' and r['menu-key']['recording'] == 'mute' and 'menu' in r['menu-key']['shortcut_message']
        assert 'moved from' in r['moved']['shortcut_message'] and r['moved']['recording'] is None and not r['moved']['paused']
        assert r['muted']['muted'] and not r['muted']['paused'], 'Space now mutes instead of pausing'
        assert r['cancelled']['recording'] is None
        lost = r['missing-device']
        assert lost['phase'] == 'Ready' and lost['audio_output'] != 'no' and lost['audio_device'] == 'wasapi/{missing}', lost

        r, _ = run('restored', data, [rec(3, 'restored'), s(3.1, 'key', key='Space'), rec(3.6, 'muted'), s(3.7, 'close')])
        kept = r['restored']
        assert kept['shuffle'] and kept['transport_muted'] and not kept['on_top']
        assert not r['muted']['transport_muted'], 'The changed shortcut works after a restart'
        assert 'wasapi/{missing}' in (data / 'settings.toml').read_text(encoding='utf-8')

    def check_windows():
        # What Windows itself reports: the folder dialog and the always-on-top flag
        seen = {}

        def watch(pid):
            seen['selected'] = answer_folder_dialog(pid, folder)
            seen['cancelled'] = answer_folder_dialog(pid, None)

        def flags(pid):
            for name, wait in [('before', 2.5), ('on', 1.5), ('off', 1.5)]:
                time.sleep(wait)
                seen[name] = any(top for _, top in windows(pid).values())
        r, _ = run('folder-dialog', output / 'data-dialog', [
            c(2.5, 'open_folder'), rec(9, 'selected'), c(9.1, 'open_folder'), rec(15, 'cancelled'), s(15.1, 'close')], watch=watch)
        address = 'https://example.com/film.mp4'
        p, images = run('open-path', output / 'data-path', [
            s(2.3, 'size', width=800, height=600), s(2.5, 'path'), s(3, 'type', text=address), s(3.3, 'key', key='Enter'), rec(3.8, 'address'),
            s(3.9, 'type', text=f'"{video}"'), s(4.2, 'key', key='Enter'), s(4.3, 'slack'), rec(5.6, 'quoted'), rec(7.4, 'address-launched'),
            c(7.5, 'toggle_queue'), s(8.2, 'capture', name='one-item'), s(8.5, 'path'), s(9, 'type', text='x'), rec(9.4, 'reopened'), s(9.5, 'close')],
            launches=[(6, [[address]])])
        assert p['address']['path_open'] and p['address']['path_text'] == address, 'Open path accepts typing at once'
        assert 'Web addresses are not supported' in p['address']['path_error'] and not p['address']['queue']
        assert not p['quoted']['path_open'] and p['quoted']['media'] == 'chapters.mkv' and p['quoted']['phase'] == 'Ready', p['quoted']
        assert 'Web addresses are not supported' in p['address-launched']['warning'] and names(p['address-launched']) == ['chapters.mkv']
        assert p['reopened']['path_text'] == 'x', 'Typing replaces the path from last time'
        run('on-top', output / 'data-on-top', [c(3.2, 'always_on_top'), c(4.8, 'always_on_top'), s(6.5, 'close')], watch=flags)
        summary['windows'] = seen
        assert seen == {'selected': True, 'cancelled': True, 'before': False, 'on': True, 'off': False}, seen
        assert names(r['selected']) == [p.name for p in episodes] and r['selected']['phase'] == 'Ready', r['selected']
        assert names(r['cancelled']) == names(r['selected']) and not r['cancelled']['warning'], r['cancelled']

    try:
        # Input is injected into each window, so these sessions do not depend on keyboard focus.
        # More than three windows at once delays loading enough to miss the scripted times.
        with ThreadPoolExecutor(3) as pool:
            results = [pool.submit(check) for check in [check_early_open, check_playback, check_windows, check_shell, check_picture]]
        for result in results:
            result.result()
        summary['status'] = 'passed'
    finally:
        (output / 'summary.json').write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding='utf-8')
        print(f"{summary['status']}. Evidence: {output / 'summary.json'}")


if __name__ == '__main__':
    main()
