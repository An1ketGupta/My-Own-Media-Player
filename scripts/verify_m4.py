"""Native M4 queue/persistence checks with generated fixtures. Standard library plus ffmpeg.

Drives the release app through --verify-interface with an isolated --data-dir per scenario, so
the person's own settings and history are never read or changed. Sessions sharing a data
directory prove restore across process restarts. Missing runtime, timeouts, absent reports or
failed assertions are failures. No shell interpretation of any path.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import struct
import subprocess
import uuid
import zlib

ROOT = Path(__file__).resolve().parent.parent


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def png(path, width, height, rgba):
    def chunk(tag, data):
        return struct.pack('!I', len(data)) + tag + data + struct.pack('!I', zlib.crc32(tag + data) & 0xffffffff)
    rows = b''.join(b'\0' + rgba[y * width * 4:(y + 1) * width * 4] for y in range(height))
    path.write_bytes(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('!2I5B', width, height, 8, 6, 0, 0, 0))
                     + chunk(b'IDAT', zlib.compress(rows)) + chunk(b'IEND', b''))


def fixtures(directory, ffmpeg):
    directory.mkdir(parents=True)

    def run(*args):
        subprocess.run([ffmpeg, '-hide_banner', '-loglevel', 'error', '-y', *args], check=True, cwd=directory)

    def video(name, seconds, color):
        run('-f', 'lavfi', '-i', f'color=c={color}:s=320x240:r=10:d={seconds}',
            '-f', 'lavfi', '-i', f'sine=frequency=440:duration={seconds}',
            '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest', name)

    def audio(name, seconds, frequency):
        run('-f', 'lavfi', '-i', f'sine=frequency={frequency}:duration={seconds}', name)

    video('a first.mp4', 8, '0x204060')
    video('long video.mkv', 150, '0x402020')
    audio('b second.mp3', 3, 550)
    audio('c third.flac', 3, 660)
    audio('# ünïcode 曲.mp3', 3, 770)
    (directory / 'broken.mp4').write_bytes(bytes(range(256)) * 16)
    # Valid headers around an unreadable stream: it opens, then decodes nothing.
    run('-f', 'lavfi', '-i', 'color=c=red:s=320x240:r=10:d=3', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', 'undecodable.mp4')
    data = bytearray((directory / 'undecodable.mp4').read_bytes())
    start = data.index(b'mdat') + 4
    size = struct.unpack('!I', data[start - 8:start - 4])[0]
    data[start:start - 8 + size] = bytes(size - 8)
    (directory / 'undecodable.mp4').write_bytes(data)
    sub = directory / 'lists'
    sub.mkdir()
    (sub / 'list.m3u8').write_text(
        '﻿#EXTM3U\r\n#EXTINF:3,Second\r\n../b second.mp3\r\n'
        'https://example.invalid/stream.mp3\r\nnested.m3u8\r\n\r\n#EXTINF:3,Third\r\n../c third.flac\r\n',
        encoding='utf-8')
    names = ['a first.mp4', 'long video.mkv', 'b second.mp3', 'c third.flac', '# ünïcode 曲.mp3', 'broken.mp4',
             'undecodable.mp4', 'lists/list.m3u8']
    return {name: sha256(directory / name) for name in names}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/hushframe.exe')
    parser.add_argument('--output-dir', type=Path)
    parser.add_argument('--ffmpeg', default='ffmpeg')
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows native verification required'
    output = (args.output_dir or ROOT / '.build' / ('m4-' + uuid.uuid4().hex)).resolve()
    assert output.is_relative_to(ROOT / '.build'), 'Outputs must be inside .build'
    output.mkdir(parents=True, exist_ok=False)
    media = output / 'fixtures'
    binary = args.binary.resolve()
    assert binary.is_file(), 'Release build missing'
    hashes = fixtures(media, args.ffmpeg)
    summary = {'binary_sha256': sha256(binary), 'fixtures': hashes, 'sessions': {}, 'status': 'incomplete',
               'limits': 'Generated synthetic fixtures and isolated data directories; confirmed engine state, '
                         'app records and app-owned captures. Drag reordering by pointer, two simultaneous '
                         'windows, audible output and the native file dialogs are not exercised here.'}
    a, b, c = media / 'a first.mp4', media / 'b second.mp3', media / 'c third.flac'
    uni, broken, long = media / '# ünïcode 曲.mp3', media / 'broken.mp4', media / 'long video.mkv'

    def run(name, data, steps, files=()):
        session = output / name
        script = output / (name + '-script.json')
        script.write_text(json.dumps({'output': str(session), 'steps': [dict(at=t, action=x, **v) for t, x, v in steps]},
                                     indent=2, ensure_ascii=False), encoding='utf-8')
        command = [str(binary), '--runtime-dir', str(ROOT / 'runtime/mpv'), '--data-dir', str(data),
                   '--verify-interface', str(script), *[str(f) for f in files]]
        with (output / (name + '.stderr')).open('w', encoding='utf-8') as stderr:
            process = subprocess.Popen(command, stdout=subprocess.DEVNULL, stderr=stderr,
                                       creationflags=subprocess.CREATE_NO_WINDOW)
            try:
                assert process.wait(timeout=steps[-1][0] + 20) == 0, f'App process failed in {name}'
            finally:
                if process.poll() is None:
                    process.terminate()
        report = json.loads((session / 'report.json').read_text(encoding='utf-8'))
        assert report['completed_steps'] == report['expected_steps'], f'Probe did not finish {name}'
        for capture in report['captures']:
            rgba = (session / (capture['name'] + '.rgba')).read_bytes()
            png(session / (capture['name'] + '.png'), capture['width'], capture['height'], rgba)
        summary['sessions'][name] = report['records']
        return {r['name']: r for r in report['records'] if not r['name'].startswith('capture')}

    def s(t, action, **values):
        return (t, action, values)

    def names(record):
        return [e['name'] for e in record['queue']]

    def active(record):
        return [e['name'] for e in record['queue'] if e['active']]

    try:
        library = output / 'data-library'
        r = run('queue', library, [
            s(3, 'play_files', paths=[str(a), str(broken), str(b)]), s(5, 'record', name='first'),
            s(17, 'record', name='ended'),
            s(17.2, 'select', index=1), s(19, 'record', name='selected'),
            s(19.2, 'key', key='PageDown'), s(21, 'record', name='next'),
            s(21.2, 'repeat', mode='one'), s(25, 'record', name='repeat-one'),
            s(25.2, 'remove', index=2), s(25.5, 'record', name='removed'),
            s(25.7, 'repeat', mode='all'), s(31, 'record', name='wrapped'),
            s(31.2, 'remove', index=1), s(32.5, 'record', name='removed-active'),
            s(32.7, 'add_files', paths=[str(c), str(uni)]), s(33, 'record', name='added'),
            s(33.2, 'export', path=str(media / 'exported.m3u8')),
            s(33.4, 'save_playlist', name='Road trip'), s(34.5, 'record', name='saved'),
            s(34.7, 'key', key='L', ctrl=True), s(35.2, 'record', name='queue-shown'), s(35.5, 'capture', name='queue-panel'),
            s(36, 'key', key='Down'), s(36.5, 'record', name='volume'), s(37, 'close')])
        first = r['first']
        assert first['phase'] == 'Ready' and first['media'] == 'a first.mp4', first
        assert names(first) == ['a first.mp4', 'broken.mp4', 'b second.mp3'] and active(first) == ['a first.mp4'], first
        ended = r['ended']
        assert ended['phase'] == 'Ended' and ended['media'] == 'b second.mp3', ('EOF advance and failure skip', ended)
        assert [e['failed'] for e in ended['queue']] == [False, True, False], ended
        assert r['selected']['media'] == 'a first.mp4' and r['selected']['phase'] == 'Ready', r['selected']
        nxt = r['next']
        assert nxt['media'] == 'b second.mp3' and nxt['phase'] == 'Ready', ('Next skips the failed entry', nxt)
        assert r['repeat-one']['phase'] == 'Ready' and r['repeat-one']['media'] == 'b second.mp3', r['repeat-one']
        removed = r['removed']
        assert names(removed) == ['a first.mp4', 'b second.mp3'] and removed['media'] == 'b second.mp3', removed
        wrapped = r['wrapped']
        assert wrapped['repeat'] == 'all' and wrapped['media'] == 'a first.mp4', ('Repeat All wraps at EOF', wrapped)
        ra = r['removed-active']
        assert names(ra) == ['b second.mp3'] and ra['media'] == 'b second.mp3' and ra['phase'] == 'Ready', ra
        assert not ra['paused'], 'Removing the playing entry keeps playing its replacement'
        added = r['added']
        assert names(added) == ['b second.mp3', 'c third.flac', '# ünïcode 曲.mp3'] and added['media'] == 'b second.mp3', added
        exported = (media / 'exported.m3u8').read_text(encoding='utf-8')
        assert exported.startswith('#EXTM3U\n') and './# ünïcode 曲.mp3' in exported.replace('\\', '/'), exported
        assert {'name': 'Road trip', 'entries': 3} in r['saved']['playlists'], r['saved']
        assert r['queue-shown']['queue_open'], r['queue-shown']
        assert abs(r['volume']['volume'] - 65.0) < 0.5, r['volume']
        assert all(hashes[n] == sha256(media / n) for n in hashes), 'Media files changed'

        r = run('restore', library, [
            s(3, 'record', name='restored'), s(3.5, 'capture', name='restored'),
            s(4, 'import', path=str(media / 'lists' / 'list.m3u8')), s(5.5, 'record', name='imported'),
            s(5.7, 'drop', paths=[str(media / 'lists' / 'list.m3u8'), str(a)]), s(6, 'record', name='mixed-drop'),
            s(6.2, 'load_playlist', name='Road trip'), s(9, 'record', name='loaded-playlist'),
            s(9.2, 'import', path=str(media / 'exported.m3u8')), s(10.5, 'record', name='reimported'), s(11, 'close')])
        restored = r['restored']
        assert restored['storage_started'] and restored['phase'] == 'Empty', ('Restore stopped, no autoplay', restored)
        assert names(restored) == ['b second.mp3', 'c third.flac', '# ünïcode 曲.mp3'], restored
        assert restored['repeat'] == 'all' and restored['queue_open'], restored
        assert abs(restored['transport_volume'] - 65.0) < 0.5, ('Saved volume restored', restored)
        assert {'name': 'Road trip', 'entries': 3} in restored['playlists'], restored
        assert {'a first.mp4', 'b second.mp3'} <= set(restored['recent']), restored['recent']
        imported = r['imported']
        assert names(imported)[3:] == ['b second.mp3', 'c third.flac'], imported
        assert imported['notice'] == 'Imported 2 items; 2 lines were skipped', imported
        assert 'one playlist at a time' in (r['mixed-drop']['warning'] or ''), r['mixed-drop']
        lp = r['loaded-playlist']
        assert names(lp) == ['b second.mp3', 'c third.flac', '# ünïcode 曲.mp3'], lp
        assert lp['media'] in ('b second.mp3', 'c third.flac') and lp['phase'] in ('Ready', 'Ended'), lp

        assert names(r['reimported']) == names(lp) * 2, r['reimported']

        r = run('ended-frame', output / 'data-ended', [
            s(3, 'play_files', paths=[str(a), str(c)]), s(5, 'key', key='Space'), s(5.5, 'seek', seconds=8),
            s(7.5, 'record', name='paused-at-end'), s(7.7, 'key', key='Space'), s(9.5, 'record', name='advanced'),
            s(10, 'play_files', paths=[str(a)]), s(12, 'seek', seconds=7), s(15, 'record', name='finished'),
            s(15.2, 'capture', name='finished'), s(16, 'key', key='Space'), s(18, 'record', name='replayed'),
            s(18.2, 'play_files', paths=[str(media / 'undecodable.mp4')]), s(21, 'record', name='undecodable'),
            s(21.5, 'close')])
        held = r['paused-at-end']
        assert held['phase'] == 'Ready' and held['paused'] and held['media'] == 'a first.mp4', ('Paused at the end stays', held)
        assert r['advanced']['media'] == 'c third.flac', ('Playing on from the end advances', r['advanced'])
        finished = r['finished']
        assert finished['phase'] == 'Ended' and finished['video'], ('Video is kept at the end', finished)
        shot = next((output / 'ended-frame').glob('finished.png'))
        report = json.loads((output / 'ended-frame/report.json').read_text(encoding='utf-8'))
        size = next(x for x in report['captures'] if x['name'] == 'finished')
        pixel = 4 * (size['height'] // 3 * size['width'] + size['width'] // 2)
        color = shot.with_suffix('.rgba').read_bytes()[pixel:pixel + 3]
        assert all(abs(x - y) < 12 for x, y in zip(color, (0x20, 0x40, 0x60))), ('Last frame is visible', tuple(color))
        again = r['replayed']
        assert again['phase'] == 'Ready' and not again['paused'] and again['position'] < 4, ('Replay', again)
        assert r['undecodable']['phase'] == 'Failed', ('Nothing decoded is a failure', r['undecodable'])
        assert r['undecodable']['queue'][0]['failed'], r['undecodable']

        watched = output / 'data-resume'
        r = run('resume-save', watched, [
            s(3, 'play_files', paths=[str(long)]), s(6, 'seek', seconds=60), s(8, 'key', key='Space'),
            s(9, 'record', name='paused'), s(9.5, 'close')])
        assert r['paused']['paused'] and 59 <= r['paused']['position'] <= 64, r['paused']
        r = run('resume-apply', watched, [
            s(3, 'play_files', paths=[str(long)]), s(6.5, 'record', name='resumed'), s(6.7, 'capture', name='resumed'),
            s(7, 'start_over'), s(8.5, 'record', name='start-over'), s(9, 'close')])
        resumed = r['resumed']
        assert resumed['resumed'] is not None and 59 <= resumed['resumed'] <= 64, ('Resume applied', resumed)
        assert resumed['position'] >= 59 and not resumed['paused'], resumed
        so = r['start-over']
        assert so['resumed'] is None and so['position'] < 4, ('Start over seeks to zero', so)
        r = run('resume-cleared', watched, [
            s(3, 'play_files', paths=[str(long)]), s(6, 'record', name='after-start-over'),
            s(6.2, 'seek', seconds=40), s(7.5, 'history', enabled=False), s(8, 'record', name='history-off'),
            s(8.5, 'close')])
        assert r['after-start-over']['resumed'] is None and r['after-start-over']['position'] < 6, r['after-start-over']
        off = r['history-off']
        assert not off['history'] and off['recent'] == [], off
        r = run('history-off', watched, [
            s(3, 'play_files', paths=[str(long)]), s(6, 'record', name='no-resume'), s(6.5, 'close')])
        nr = r['no-resume']
        assert not nr['history'] and nr['resumed'] is None and nr['position'] < 6 and nr['recent'] == [], nr

        broken_data = output / 'data-broken'
        broken_data.mkdir()
        (broken_data / 'player.sqlite3').write_bytes(bytes((n * 7) % 251 for n in range(8192)))
        (broken_data / 'settings.toml').write_text('schema_version = 99\n[future]\nkey = 1\n', encoding='utf-8')
        before = {p.name: sha256(p) for p in broken_data.iterdir()}
        r = run('broken-storage', broken_data, [
            s(3, 'record', name='opened'), s(3.2, 'play_files', paths=[str(a)]), s(6, 'record', name='plays'),
            s(6.2, 'key', key='Down'), s(7, 'close')])
        opened = r['opened']
        assert opened['storage_started'] and 'saved' in (opened['warning'] or '').lower(), opened
        assert r['plays']['phase'] == 'Ready', ('Playback continues without storage', r['plays'])
        after = {p.name: sha256(p) for p in broken_data.iterdir() if p.name in before}
        assert after == before, 'Broken or newer-version files must be preserved unchanged'

        r = run('cli', output / 'data-cli', [s(5, 'record', name='cli'), s(5.5, 'close')], files=[a, b])
        cli = r['cli']
        assert names(cli) == ['a first.mp4', 'b second.mp3'] and cli['media'] == 'a first.mp4', cli
        summary['status'] = 'passed'
    finally:
        (output / 'summary.json').write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding='utf-8')
        print('Evidence: ' + str(output / 'summary.json'), flush=True)


if __name__ == '__main__':
    main()
