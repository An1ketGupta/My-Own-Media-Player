"""Native checks of the queue, window, visuals and online lookup features beyond milestone M6.

Drives the release app through --verify-interface with generated fixtures and isolated data
directories, at most three windows at a time. Online lookups only reach a server this script runs on
this computer. Standard library plus ffmpeg.
"""
import argparse
import ctypes
from concurrent.futures import ThreadPoolExecutor
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
import json
import os
from pathlib import Path
from ctypes import wintypes
import shutil
import struct
import subprocess
import re
import threading
import time
from urllib.parse import parse_qs, urlsplit
import uuid

from verify_features import windows
from verify_m4 import ROOT, png, sha256


def step(at, action, **values):
    return dict(at=at, action=action, **values)


def command(at, name):
    return step(at, 'command', id=name)


def record(at, name):
    return step(at, 'record', name=name)


def capture(at, name):
    return step(at, 'capture', name=name)


def post(window, message, wparam, lparam):
    user = ctypes.WinDLL('user32')
    user.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]
    assert user.PostMessageW(window, message, wparam, lparam)


def own_window(pid, wanted):
    """First window of a process with this class name, hidden ones included."""
    user, found = ctypes.WinDLL('user32'), []

    @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
    def visit(window, _):
        owner, name = wintypes.DWORD(), ctypes.create_unicode_buffer(128)
        user.GetWindowThreadProcessId(wintypes.HWND(window), ctypes.byref(owner))
        user.GetClassNameW(wintypes.HWND(window), name, 128)
        if owner.value == pid and name.value == wanted:
            found.append(window)
        return True
    user.EnumWindows(visit, 0)
    return found[0] if found else None


def names(result):
    return [entry['name'] for entry in result['queue']]


class Services:
    """Stands in for every online service: `/<service host>/<path>` maps to a function that gets the
    query, headers and body and returns (status, JSON value or bytes) or (status, body, headers)."""

    def __init__(self, routes):
        services, self.requests = self, []

        class Handler(BaseHTTPRequestHandler):
            def answer(self):
                body = self.rfile.read(int(self.headers.get('Content-Length', 0)))
                parts = urlsplit(self.path)
                services.requests.append((self.command, self.path, dict(self.headers), body))
                route = routes.get(parts.path)
                status, content, *more = route(parse_qs(parts.query), self.headers, body) if route else (404, {})
                content = content if isinstance(content, bytes) else json.dumps(content).encode()
                self.send_response(status)
                for name, value in (more[0] if more else {}).items():
                    self.send_header(name, value)
                self.send_header('Content-Length', str(len(content)))
                self.end_headers()
                self.wfile.write(content)
            do_GET = do_POST = answer

            def log_message(self, *args):
                pass
        self.server = ThreadingHTTPServer(('127.0.0.1', 0), Handler)
        self.port = self.server.server_address[1]
        self.arguments = ('--online-test-server', str(self.port))

    def __enter__(self):
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        return self

    def __exit__(self, *error):
        self.server.shutdown()
        self.server.server_close()


class Checks:
    def __init__(self, output, binary, ffmpeg):
        self.output, self.binary, self.ffmpeg = output, binary, ffmpeg
        self.media = output / 'fixtures'
        self.media.mkdir()
        self.summary = {'binary_sha256': sha256(binary), 'sessions': {}, 'status': 'incomplete'}

    def make(self, *args):
        subprocess.run([self.ffmpeg, '-hide_banner', '-loglevel', 'error', '-y', *args], check=True, cwd=self.media)

    def run(self, name, steps, watch=None, extra=(), closes_itself=False):
        """One app session. `watch` runs beside it with the process id."""
        # A second session with the same name keeps the first one's saved data.
        run, repeat = name, 2
        while (self.output / run).exists():
            run, repeat = f'{name}-{repeat}', repeat + 1
        session, script = self.output / run, self.output / f'{run}-script.json'
        script.write_text(json.dumps({'output': str(session), 'steps': steps}, ensure_ascii=False), encoding='utf-8')
        failures = []

        def watching(pid):
            try:
                watch(pid)
            except Exception as error:  # Reported by the main thread below.
                failures.append(repr(error))
        with (self.output / f'{run}.stderr').open('w', encoding='utf-8') as stderr:
            process = subprocess.Popen([str(self.binary), '--runtime-dir', str(ROOT / 'runtime/mpv'), '--data-dir',
                                        str(self.output / f'data-{name}'), '--verify-interface', str(script), *extra],
                                       stdout=subprocess.DEVNULL, stderr=stderr)
            thread = threading.Thread(target=watching, args=(process.pid,)) if watch else None
            if thread:
                thread.start()
            try:
                assert process.wait(timeout=steps[-1]['at'] + 20) == 0, f'App process failed in {name}'
            finally:
                if process.poll() is None:
                    process.terminate()
                if thread:
                    thread.join()
        assert not failures, (name, failures)
        report = json.loads((session / 'report.json').read_text(encoding='utf-8'))
        if not closes_itself:
            assert report['completed_steps'] == report['expected_steps'], f'Probe did not finish {name}'
        images = {}
        for item in report['captures']:
            rgba = (session / f"{item['name']}.rgba").read_bytes()
            png(session / f"{item['name']}.png", item['width'], item['height'], rgba)
            images[item['name']] = (item['width'], item['height'], rgba)
        self.summary['sessions'][run] = report
        return {r['name']: r | r['features'] for r in report['records'] if 'features' in r}, images, report

    def fixtures(self):
        for name, seconds in [('Ep 10.mkv', 20), ('Ep 2.mp4', 20), ('zebra.mkv', 20), ('short a.mkv', 2), ('short b.mkv', 2)]:
            self.make('-f', 'lavfi', '-i', f'color=c=teal:s=320x240:r=10:d={seconds}', '-c:v', 'libx264', '-preset',
                      'ultrafast', '-pix_fmt', 'yuv420p', name)
        self.make('-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=30:d=20', '-c:v', 'libx264', '-preset', 'ultrafast',
                  '-pix_fmt', 'yuv420p', 'wide.mp4')
        self.make('-f', 'lavfi', '-i', 'sine=frequency=440:duration=30', '-metadata', 'title=Test tone', '-metadata',
                  'artist=Nobody', 'tone.flac')
        self.make('-f', 'lavfi', '-i', 'color=red:s=300x300:d=0.1', '-frames:v', '1', 'red.png')
        self.make('-f', 'lavfi', '-i', 'anoisesrc=d=30:c=pink:a=0.5:s=1,aeval=val(0)|0.6*val(0)+0.4*sin(500*t):c=stereo', '-i', 'red.png', '-map', '0', '-map', '1', '-c:a', 'flac',
                  '-disposition:v', 'attached_pic', '-metadata', 'title=Covered', '-metadata', 'artist=Someone', 'covered.flac')
        self.make('-f', 'lavfi', '-i', 'sine=frequency=440:duration=5', '-f', 'lavfi', '-i', 'sine=frequency=880:duration=5',
                  '-map', '0', '-map', '1', '-c:a', 'flac', 'two tracks.mka')
        self.make('-f', 'lavfi', '-i', 'testsrc2=s=640x360:r=25:d=20', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p',
                  'Some.Film.2001.1080p.x264-GRP.mkv')
        self.make('-i', 'tone.flac', '-c', 'copy', '-metadata', 'album=Quiet "Days" é', 'album.flac')
        self.make('-i', 'red.png', 'red.jpg')
        (self.media / 'folder').mkdir()
        shutil.copy(self.media / 'tone.flac', self.media / 'folder/beside.flac')
        shutil.copy(self.media / 'red.png', self.media / 'folder/Cover.PNG')

    def check_queue(self):
        files = [str(self.media / n) for n in ('zebra.mkv', 'Ep 10.mkv', 'Ep 2.mp4')]
        r, _, _ = self.run('queue', [
            step(2.3, 'play_files', paths=files), command(3.5, 'find_in_queue'), step(4, 'type', text='EP mkv'),
            record(4.4, 'searched'), capture(4.5, 'search'), step(4.8, 'key', key='Enter'), record(6, 'played'),
            step(6.1, 'search', text='nothing here'), capture(6.5, 'no-match'), record(6.6, 'no-match'),
            step(6.7, 'search', text=''), step(6.8, 'sort', by='name'), record(7.1, 'by-name'), step(7.2, 'sort', by='reversed'),
            record(7.5, 'reversed'), step(7.6, 'sort', by='type'), record(7.9, 'by-type'), step(8, 'close')])
        assert r['searched']['queue_open'] and r['searched']['search'] == 'EP mkv' and r['searched']['matches'] == [1], r['searched']
        assert r['played']['media'] == 'Ep 10.mkv', 'Enter plays the first match'
        assert r['no-match']['matches'] == [] and len(names(r['no-match'])) == 3, 'Searching never changes the queue'
        assert names(r['by-name']) == ['Ep 2.mp4', 'Ep 10.mkv', 'zebra.mkv'], names(r['by-name'])
        assert names(r['reversed']) == ['zebra.mkv', 'Ep 10.mkv', 'Ep 2.mp4']
        assert names(r['by-type']) == ['Ep 10.mkv', 'zebra.mkv', 'Ep 2.mp4']
        assert all(x['media'] == 'Ep 10.mkv' and x['phase'] == 'Ready' for x in (r['by-name'], r['reversed'], r['by-type']))
        assert next(e for e in r['by-type']['queue'] if e['active'])['name'] == 'Ep 10.mkv'

    def check_quit(self):
        files = [str(self.media / n) for n in ('short a.mkv', 'short b.mkv')]
        started = time.monotonic()
        r, _, report = self.run('quit', [
            command(2.2, 'quit_at_end'), step(2.4, 'play_files', paths=files), record(5.9, 'second'), record(30, 'never')],
            closes_itself=True)
        assert 'never' not in r and time.monotonic() - started < 20, 'The app closes by itself'
        assert r['second']['media'] == 'short b.mkv' and r['second']['quit_at_end'], 'It waits for the whole queue'
        kept, _, _ = self.run('stay', [step(2.4, 'play_files', paths=files[:1]), record(6.5, 'ended'), step(6.6, 'close')])
        assert kept['ended']['phase'] == 'Ended' and not kept['ended']['quit_at_end']

    def check_mini(self):
        files = [str(self.media / n) for n in ('zebra.mkv', 'tone.flac')]
        topmost = {}

        def watch(pid):
            started = time.monotonic()
            for name, at in [('mini', 5.4), ('full', 8.4)]:
                time.sleep(max(0, started + at - time.monotonic()))
                topmost[name] = any(top for _, top in windows(pid).values())
        r, images, _ = self.run('mini', [
            step(2.3, 'play_files', paths=files), record(4, 'before'), step(4.1, 'key', key='M', ctrl=True), record(5, 'mini'),
            capture(5.1, 'mini'), step(6, 'key', key='PageDown'), record(7.2, 'next'), capture(7.3, 'mini-audio'),
            step(7.5, 'key', key='Escape'), record(8.2, 'left'), step(8.8, 'maximize', on=True), step(9.6, 'key', key='M', ctrl=True),
            record(10.6, 'from-maximized'), step(10.7, 'key', key='L', ctrl=True), record(11.8, 'queue'), step(12, 'maximize', on=False),
            record(12.8, 'restored'), step(12.9, 'key', key='F'), step(13.8, 'key', key='M', ctrl=True), record(15, 'from-fullscreen'),
            step(15.1, 'command', id='settings'), record(16, 'settings'), step(16.1, 'close')], watch)
        size = lambda name: [round(v) for v in r[name]['window']['inner']]
        near = lambda a, b: all(abs(x - y) <= 1.5 for x, y in zip(a['window']['outer'], b['window']['outer']))
        assert r['mini']['mini'] and size('mini') == [400, 225], r['mini']['window']
        assert topmost == {'mini': True, 'full': False}, topmost
        assert r['next']['media'] == 'tone.flac' and r['next']['mini'], 'Shortcuts work in the mini view'
        assert not r['left']['mini'] and near(r['left'], r['before']), (r['left']['window'], r['before']['window'])
        assert r['from-maximized']['mini'] and size('from-maximized') == [400, 225] and not r['from-maximized']['window']['maximized']
        assert r['queue']['queue_open'] and not r['queue']['mini'] and r['queue']['window']['maximized'], r['queue']['window']
        assert near(r['restored'], r['before']), (r['restored']['window'], r['before']['window'])
        assert r['from-fullscreen']['mini'] and not r['from-fullscreen']['fullscreen'] and size('from-fullscreen') == [400, 225]
        assert r['settings']['settings_open'] and not r['settings']['mini'], 'Panels need the full window'

    def check_tray(self):
        """Clicks are the messages Windows sends for them, posted to the app's own windows."""
        files = [str(self.media / n) for n in ('short a.mkv', 'tone.flac', 'zebra.mkv')]
        seen = {}

        def watch(pid):
            started = time.monotonic()
            until = lambda at: time.sleep(max(0, started + at - time.monotonic()))
            click = lambda event: post(own_window(pid, 'VelourTray'), 0x8001, 0, event | 1 << 16)
            # The windowing library also keeps an invisible helper window.
            shown = lambda: any(name == 'Window Class' for name, _ in windows(pid).values())
            until(4)
            seen['before'] = shown()
            click(0x400)
            until(4.8)
            seen['hidden'] = not shown()
            until(8)
            click(0x7B)  # Menu: the second entry is Pause.
            until(8.5)
            seen['menu'] = own_window(pid, '#32768') is not None
            for key in (0x28, 0x28, 0x0D):
                post(own_window(pid, 'VelourTray'), 0x100, key, 0)
            until(10)
            click(0x400)
            until(10.8)
            seen['back'] = shown()
            player = own_window(pid, 'Window Class')
            post(player, 0x111, 0x1800 << 16 | 3, 0)
            until(12.2)
            post(player, 0x111, 0x1800 << 16 | 2, 0)
        r, _, _ = self.run('tray', [
            step(2.2, 'tray_icon', enabled=True), step(2.4, 'play_files', paths=files), record(3.6, 'start'), record(7.6, 'hidden'),
            record(9.8, 'paused'), record(12, 'next'), record(13.2, 'taskbar-pause'), step(13.3, 'tray_icon', enabled=False),
            record(13.8, 'off'), step(13.9, 'close')], watch)
        assert seen == {'before': True, 'hidden': True, 'menu': True, 'back': True}, seen
        assert r['start']['tray_shown'] and r['start']['taskbar_shown'], 'Windows accepted the icon and the buttons'
        assert r['hidden']['hidden'] and r['hidden']['media'] == 'tone.flac' and r['hidden']['position'] > .5, 'The queue goes on while hidden'
        assert r['paused']['paused'] and r['paused']['hidden'], 'Pause from the menu'
        assert r['next']['media'] == 'zebra.mkv' and not r['next']['hidden'] and not r['next']['paused'], 'Next from the taskbar'
        assert r['taskbar-pause']['paused'] and not r['off']['tray_shown']

    def check_fullscreen(self):
        """Fullscreen must not freeze the picture, and the screen stays on only while video plays."""
        user, seen = ctypes.WinDLL('user32'), {}

        def watch(pid):
            started = time.monotonic()
            until = lambda at: time.sleep(max(0, started + at - time.monotonic()))
            before = user.SetThreadDpiAwarenessContext(ctypes.c_void_p(-4))
            try:
                until(6)
                rect = wintypes.RECT()
                window = wintypes.HWND(own_window(pid, 'Window Class'))

                def drawn():
                    corner = wintypes.POINT(0, 0)
                    user.GetClientRect(window, ctypes.byref(rect))
                    user.ClientToScreen(window, ctypes.byref(corner))
                    return (corner.x, corner.y, corner.x + rect.right, corner.y + rect.bottom)
                user.GetWindowRect(window, ctypes.byref(rect))
                seen['window'] = (rect.left, rect.top, rect.right, rect.bottom)
                seen['screen'] = (0, 0, user.GetSystemMetrics(0), user.GetSystemMetrics(1))
                seen['fullscreen'] = drawn()
                until(11)
                seen['maximized'] = drawn()
                until(12.6)
                seen['maximized-fullscreen'] = drawn()
            finally:
                user.SetThreadDpiAwarenessContext(ctypes.c_void_p(before))
        r, _, report = self.run('fullscreen', [
            step(2, 'open', path=str(self.media / 'wide.mp4')), record(3.4, 'windowed'), step(3.5, 'key', key='F'),
            record(6.5, 'fullscreen'), step(6.6, 'key', key='Space'), record(7.2, 'paused'), step(7.3, 'key', key='F'),
            record(8.2, 'left'), step(8.3, 'open', path=str(self.media / 'tone.flac')), record(9.8, 'sound'), step(9.9, 'maximize', on=True),
            step(11.4, 'key', key='F'), step(13, 'close')], watch)
        # A window exactly as large as the screen makes some drivers take over the display.
        width, height = seen['screen'][2:]
        assert seen['window'] == (0, 0, width, height + 1), seen
        # The app has no Windows frame: fullscreen must leave no gap, and maximized must not cover the
        # screen exactly, which would also keep a hidden taskbar from coming back.
        assert seen['fullscreen'] == seen['maximized-fullscreen'] == seen['window'], seen
        assert seen['maximized'] != seen['screen'], seen
        assert r['fullscreen']['fullscreen'] and not r['left']['fullscreen']
        assert r['left']['window']['inner'] == r['windowed']['window']['inner'], 'Leaving fullscreen restores the window'
        shown = r['fullscreen']['new_frames'] - r['windowed']['new_frames']
        assert shown > 70, f'{shown} of about 90 frames were drawn while entering fullscreen'
        awake = {name: r[name]['awake'] for name in ('windowed', 'fullscreen', 'paused', 'sound')}
        assert awake == {'windowed': 'Screen', 'fullscreen': 'Screen', 'paused': 'Nothing', 'sound': 'Computer'}, awake

    def check_visuals(self):
        files = [str(self.media / n) for n in ('covered.flac', 'two tracks.mka', 'zebra.mkv')]

        def share(image, wanted):
            """Part of the picture area, above the title and controls, whose pixels match."""
            width, height, rgba = image
            pixels = range(width * (height // 10) * 4, width * (height * 6 // 10) * 4, 16)
            return sum(wanted(*rgba[i:i + 3]) for i in pixels) / len(pixels)
        red = lambda r, g, b: r > 200 and g < 60 and b < 60
        rose = lambda r, g, b: r > 100 and r > g + 30 and g > 60 and b > g  # the accent, not the red cover
        r, images, _ = self.run('visuals', [
            step(2.3, 'play_files', paths=files), record(4, 'cover'), capture(4.1, 'cover'), step(4.4, 'key', key='V'),
            record(5.6, 'bars'), capture(5.7, 'bars'), step(6, 'key', key='V'), capture(7.2, 'waves'), step(7.4, 'key', key='V'),
            capture(8.6, 'scope'), record(8.7, 'scope'), step(8.8, 'key', key='V'), record(10, 'off'), capture(10.1, 'off'),
            step(10.3, 'key', key='V'), step(10.6, 'key', key='PageDown'), record(12, 'tracks'), step(12.1, 'track', kind='audio', index=2),
            record(13.2, 'second-track'), record(18.5, 'video'), capture(18.6, 'video'), step(18.8, 'close')])
        shares = {name: (round(share(images[name], red), 3), round(share(images[name], rose), 3)) for name in images if name != 'video'}
        self.summary['visual_pixels'] = shares
        assert not r['cover']['video'] and r['cover']['backdrop'] == 'Artwork' and shares['cover'][0] > .15, (r['cover'], shares)
        assert r['bars']['backdrop'] == 'Visual' and r['bars']['visual'] == 'bars'
        assert all(shares[n][0] == 0 and shares[n][1] > .002 for n in ('bars', 'waves', 'scope')), shares
        moved = r['off']['position'] - r['cover']['position']
        assert r['off']['backdrop'] == 'Artwork' and shares['off'][0] > .15 and 5 < moved < 7, ('Sound goes on', moved)
        assert r['tracks']['media'] == 'two tracks.mka' and r['tracks']['backdrop'] == 'Visual'
        selected = lambda name: [t['selected'] for t in r[name]['tracks'] if t['kind'] == 'Audio']
        assert selected('tracks') == [True, False] and selected('second-track') == [False, True], r['second-track']['tracks']
        assert r['second-track']['backdrop'] == 'Visual' and r['second-track']['position'] > r['tracks']['position'] + .5
        assert r['video']['media'] == 'zebra.mkv' and r['video']['video'] and r['video']['backdrop'] == 'None', 'Video files are not affected'
        kept, _, _ = self.run('visuals-kept', [
            step(2.3, 'play_files', paths=files[1:2]), record(4, 'plain'), step(4.1, 'command', id='visuals'), step(4.8, 'close')])
        again, _, _ = self.run('visuals-kept', [step(2.3, 'play_files', paths=files[1:2]), record(4, 'kept'), step(4.1, 'close')])
        assert kept['plain']['backdrop'] == 'None' and again['kept']['backdrop'] == 'Visual', 'The choice is saved'

    def check_updates(self):
        releases = [{'tag_name': 'v0.0.9'}, {'tag_name': 'v7.1.0', 'html_url': 'https://example.org/not-used'}]
        with Services({'/api.github.com/repos/An1ketGupta/Velour-Open_Source_Media_Player/releases': lambda query, headers, body: (200, releases)}) as web:
            r, _, _ = self.run('updates', [
                record(2.3, 'start'), step(2.4, 'settings'), step(2.5, 'check_updates'), record(3.5, 'checked'), capture(3.6, 'checked'),
                step(3.8, 'open_download_page'), step(3.9, 'automatic', updates=True), record(4.8, 'after'), step(5, 'close')],
                extra=web.arguments)
            assert not r['start']['online']['started'], 'Nothing runs before a lookup is asked for'
            assert r['checked']['online']['update'] == 'Velour 7.1.0 is available.' and r['checked']['online']['update_available']
            assert len(web.requests) == 1 and r['after']['warning'] is None, web.requests
            agent = web.requests[0][2]['User-Agent']
            assert agent.startswith('Velour v') and 'Cookie' not in web.requests[0][2]
            # Checked moments ago, so the next start does not ask again.
            again, _, _ = self.run('updates', [record(3.5, 'start'), step(3.6, 'close')], extra=web.arguments)
            assert again['start']['online']['check_updates'] and len(web.requests) == 1, web.requests
            settings = self.output / 'data-updates/settings.toml'
            text = re.sub(r'last_update_check = \d+', 'last_update_check = 1000', settings.read_text(encoding='utf-8'))
            settings.write_text(text, encoding='utf-8')
            due, _, _ = self.run('updates', [record(2, 'start'), step(3, 'close')], extra=web.arguments)
            assert len(web.requests) == 2, web.requests
            assert due['start']['notice'] == 'Velour 7.1.0 is available. Open Settings to download it.', due['start']
        # Nothing listens any more.
        off, _, _ = self.run('updates', [step(2.3, 'check_updates'), record(6, 'offline'), step(6.1, 'close')], extra=web.arguments)
        assert 'could not be reached' in off['offline']['online']['update'], off['offline']['online']

    def check_covers(self):
        group = '11111111-2222-3333-4444-555555555555'
        other = '99999999-2222-3333-4444-555555555555'
        searches = []

        def albums(query, headers, body):
            searches.append(query['query'][0])
            if len(searches) == 1:
                return 503, {'error': 'busy'}
            return 200, {'releases': [{'score': 100, 'release-group': {'id': other}}, {'score': 95, 'release-group': {'id': group}}]}
        with Services({
            '/musicbrainz.org/ws/2/release/': albums,
            '/musicbrainz.org/ws/2/recording/': lambda query, headers, body: (200, {'recordings': []}),
            f'/coverartarchive.org/release-group/{group}/front-500': lambda *_: (307, b'', {'Location': f'http://127.0.0.1:{web.port}/moved.jpg'}),
            '/moved.jpg': lambda *_: (200, (self.media / 'red.jpg').read_bytes()),
        }) as web:
            files = [str(self.media / n) for n in ('album.flac', 'folder/beside.flac', 'tone.flac')]
            r, images, _ = self.run('covers', [
                step(2.3, 'play_files', paths=files), record(4, 'without'), step(4.1, 'find_cover'), record(7.4, 'found'), capture(7.5, 'found'),
                step(7.8, 'key', key='PageDown'), record(9.3, 'beside'), step(9.4, 'key', key='PageDown'),
                step(10.8, 'find_cover'), record(12.3, 'none'), step(12.5, 'close')], extra=web.arguments)
            assert r['without']['backdrop'] == 'None' and r['without']['online']['can_find_cover'] and not r['without']['online']['started']
            assert r['found']['backdrop'] == 'Artwork' and r['found']['notice'] == 'Cover art found' and not r['found']['video'], r['found']
            assert r['found']['position'] > r['without']['position'] + 1, 'Sound goes on'
            width, height, rgba = images['found']
            middle = (height // 3 * width + width // 2) * 4
            assert rgba[middle] > 200 and rgba[middle + 1] < 60, tuple(rgba[middle:middle + 3])
            assert searches == ['release:"Quiet \\"Days\\" é" AND artist:"Nobody"'] * 2, 'A busy service is asked again'
            assert r['beside']['media'] == 'beside.flac' and r['beside']['backdrop'] == 'Artwork' and not r['beside']['online']['can_find_cover']
            assert r['none']['backdrop'] == 'None' and r['none']['notice'] == 'No cover art was found', r['none']['notice']
            kept = list((self.output / 'data-covers/Artwork').iterdir())
            assert len(kept) == 1 and kept[0].suffix == '.jpg', kept
            before = len(web.requests)
            again, _, _ = self.run('covers', [
                step(2.3, 'play_files', paths=files[:1]), record(4, 'kept'), step(4.1, 'clear_history'), step(5, 'close')], extra=web.arguments)
            assert again['kept']['backdrop'] == 'Artwork' and len(web.requests) == before, 'Found covers are reused'
            assert not list((self.output / 'data-covers/Artwork').iterdir()), 'Clearing history removes covers'
            alone, _, _ = self.run('covers', [
                step(2, 'automatic', covers=True), step(2.3, 'play_files', paths=files[:1]), record(5, 'automatic'), step(5.1, 'close')], extra=web.arguments)
            assert alone['automatic']['backdrop'] == 'Artwork' and alone['automatic']['notice'] is None, alone['automatic']

    def check_subtitles(self):
        video = self.media / 'Some.Film.2001.1080p.x264-GRP.mkv'
        data = video.read_bytes()
        words = struct.unpack('<16384Q', data[:65536] + data[-65536:])
        fingerprint = f'{(len(data) + sum(words)) & (2 ** 64 - 1):016x}'
        text = '1\n00:00:00,500 --> 00:00:19,000\nHELLO FROM ONLINE\n'
        logins, downloads = [], []

        def entry(number, name, **more):
            return {'attributes': {'language': 'en', 'release': name, 'download_count': 5, 'files': [{'file_id': number}]} | more}

        def search(query, headers, body):
            assert headers['Api-Key'] == 'test-key', headers
            if query['query'] == ['refused']:
                return 403, {'message': 'You cannot consume this service'}
            return 200, {'data': [entry(1, 'Popular', download_count=9000), entry(2, 'Exact cut', moviehash_match=True), entry(3, 'Spent')]}

        def login(query, headers, body):
            logins.append(json.loads(body))
            return (200, {'token': f'token-{len(logins)}'}) if logins[-1]['password'] == 'right' else (401, {'message': 'no'})

        def download(query, headers, body):
            number = json.loads(body)['file_id']
            downloads.append((number, headers['Authorization']))
            if headers['Authorization'] is None and len(downloads) > 1:
                return 406, {'message': 'quota'}
            if headers['Authorization'] == 'Bearer token-2':
                return 401, {'message': 'invalid token'}
            if number == 3:
                return 406, {'message': 'quota'}
            return 200, {'link': f'http://127.0.0.1:{web.port}/file', 'file_name': 'x.srt', 'remaining': 4}
        api = '/api.opensubtitles.com/api/v1'
        with Services({f'{api}/subtitles': search, f'{api}/login': login, f'{api}/download': download,
                       '/file': lambda *_: (200, text.encode())}) as web:
            use = lambda at, name, *values: step(at, 'find_subtitles', step=name, values=list(values))
            r, images, _ = self.run('subtitles', [
                step(2.3, 'play_files', paths=[str(video)]), step(4, 'command', id='find_subtitles'), record(4.8, 'account'), capture(4.9, 'account'),
                use(5.2, 'search', 'refused', 'en'), record(5.8, 'refused'),
                use(5.9, 'search', 'Some Film 2001', 'fr, en'), record(6.5, 'found'), capture(6.6, 'found'),
                use(6.8, 'download', 'Popular'), record(7.6, 'without-account'), use(7.7, 'download', 'Popular'), record(8.3, 'used-up'), capture(8.4, 'used-up'),
                use(8.6, 'account', 'someone', 'wrong'), use(9.0, 'download', 'Exact cut'), record(9.6, 'wrong-password'), use(9.7, 'account', 'someone', 'right'),
                use(10.1, 'download', 'Exact cut'), record(11.1, 'added'), use(11.2, 'download', 'Spent'),
                record(11.8, 'spent'), step(11.9, 'command', id='find_subtitles'), capture(12.5, 'shown'), step(12.9, 'close')], extra=web.arguments)
            panel = lambda name: r[name]['subtitle_search']
            assert panel('account')['open'] and panel('account')['account'] is None and panel('account')['text'] == 'Some Film 2001', panel('account')
            assert 'did not accept Velour' in panel('refused')['message'], panel('refused')
            assert panel('found')['results'] == ['Exact cut', 'Popular', 'Spent'] and panel('found')['account'] is None, panel('found')
            assert panel('without-account')['message'] == 'Subtitles added. Downloads left today: 4.', panel('without-account')
            assert 'without an account' in panel('used-up')['message'] and panel('used-up')['signing_in'], panel('used-up')
            assert 'password' in panel('wrong-password')['message'], panel('wrong-password')
            assert panel('added')['message'] == 'Subtitles added. Downloads left today: 4.', (panel('added'), downloads)
            chosen = [t for t in r['added']['tracks'] if t['kind'] == 'Subtitle' and t['selected']]
            assert panel('added')['account'] == 'someone' and not panel('added')['signing_in'], panel('added')
            assert len(chosen) == 1 and chosen[0]['external'], r['added']['tracks']
            assert 'limit' in panel('spent')['message'], panel('spent')
            assert len(logins) == 3 and downloads == [(1, None), (1, None), (2, 'Bearer token-2'), (2, 'Bearer token-3'), (3, 'Bearer token-3')], (len(logins), downloads)
            paths = [path for method, path, headers, body in web.requests if '/subtitles?' in path]
            assert paths[1].endswith(f'subtitles?languages=en,fr&moviehash={fingerprint}&query=some+film+2001'), paths
            link = next(headers for method, path, headers, body in web.requests if path == '/file')
            assert 'Authorization' not in link and 'Api-Key' not in link, 'The download link gets no sign-in'
            saved = list((self.output / 'data-subtitles/Subtitles').iterdir())
            assert f'{fingerprint}-2.en.srt' in [p.name for p in saved] and all(p.read_text() == text for p in saved), saved
            leaks = [p.name for p in self.output.rglob('data-subtitles/**/*') if p.is_file() and any(s in p.read_bytes() for s in (b'test-key', b'token-', b'someone'))]
            assert not leaks, leaks
            before = len(web.requests)
            # A renamed copy of the video still finds its subtitles, without asking again.
            renamed = self.media / 'renamed.mkv'
            shutil.copy(video, renamed)
            again, _, _ = self.run('subtitles', [
                step(2.3, 'play_files', paths=[str(renamed)]), record(4.5, 'kept'), step(4.6, 'clear_history'), step(5.5, 'close')], extra=web.arguments)
            kept = [t for t in again['kept']['tracks'] if t['kind'] == 'Subtitle']
            assert len(kept) == 2 and sum(t['selected'] for t in kept) == 1 and len(web.requests) == before, (kept, web.requests[before:])
            assert not list((self.output / 'data-subtitles/Subtitles').iterdir()), 'Clearing history removes downloads'


    def check_languages(self):
        files = [str(self.media / n) for n in ('covered.flac', 'zebra.mkv')]
        shown = {}
        for code, title in (('de', 'Einstellungen'), ('es', 'Ajustes'), ('fr', 'Paramètres'), ('hi', 'सेटिंग्स')):
            r, _, _ = self.run('language-' + code, [
                record(2.2, 'english'), step(2.3, 'language', code=code), capture(3, 'welcome'), step(3.1, 'play_files', paths=files),
                step(3.5, 'command', id='visuals'), record(4, 'notice'), capture(4.1, 'playing'), step(4.4, 'settings'),
                capture(5.2, 'settings'), step(5.4, 'shortcuts_panel'), capture(6.2, 'shortcuts'),
                step(6.4, 'shortcuts_panel'), step(6.5, 'size', width=640, height=400), capture(7.5, 'smallest'), record(7.6, 'smallest'), step(7.7, 'close')])
            catalog = json.loads((ROOT / f'locales/{code}.json').read_text(encoding='utf-8'))
            assert catalog['Settings'] == title
            assert r['english']['language'] is None and r['notice']['language'] == code
            assert r['smallest']['controls_fit'], f'The control row is cut off in {code}'
            wanted = catalog['Visuals: {}'].replace('{}', catalog['Bars'])
            assert r['notice']['notice'] == wanted, (r['notice']['notice'], wanted)
            again, _, _ = self.run('language-' + code, [record(2.2, 'kept'), step(2.4, 'close')])
            assert again['kept']['language'] == code, 'The choice is saved'
            shown[code] = r['notice']['notice']
        self.summary['languages'] = shown


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/velour.exe')
    parser.add_argument('--ffmpeg', default='ffmpeg')
    parser.add_argument('--only', help='comma-separated check names, for development')
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows native verification required'
    output = ROOT / '.build' / f'extras-{uuid.uuid4().hex}'
    output.mkdir(parents=True)
    checks = Checks(output, args.binary.resolve(), args.ffmpeg)
    wanted = args.only.split(',') if args.only else [n[6:] for n in dir(checks) if n.startswith('check_')]
    failed = []
    try:
        checks.fixtures()
        with ThreadPoolExecutor(3) as pool:
            results = {name: pool.submit(getattr(checks, f'check_{name}')) for name in wanted}
        for name, result in results.items():
            if error := result.exception():
                failed.append(name)
                print(f'{name}: FAILED {type(error).__name__}: {str(error)[:1500]}')
            else:
                print(f'{name}: passed')
        checks.summary['status'] = 'failed' if failed else ('partial' if args.only else 'passed')
    finally:
        (output / 'summary.json').write_text(json.dumps(checks.summary, indent=2, ensure_ascii=False), encoding='utf-8')
        print(f"{checks.summary['status']}. Evidence: {output / 'summary.json'}")
    raise SystemExit(bool(failed))


if __name__ == '__main__':
    main()
