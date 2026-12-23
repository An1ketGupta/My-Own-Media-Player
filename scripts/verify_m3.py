"""Native M3 track/subtitle checks with generated fixtures. Standard library plus ffmpeg.

Generates media under .build, drives the release app through --verify-interface and checks
confirmed engine track state plus app-owned framebuffer captures. Missing runtime, timeouts,
absent reports or failed assertions are failures. No shell interpretation of any path.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import struct

import pgs_fixture
import subprocess
import uuid
import zlib

ROOT = Path(__file__).resolve().parent.parent
BACKGROUND = '0x203040'


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def png(path, width, height, rgba):
    def chunk(tag, data):
        return struct.pack('!I', len(data)) + tag + data + struct.pack('!I', zlib.crc32(tag + data) & 0xffffffff)
    rows = b''.join(b'\0' + rgba[y * width * 4:(y + 1) * width * 4] for y in range(height))
    path.write_bytes(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('!2I5B', width, height, 8, 6, 0, 0, 0))
                     + chunk(b'IDAT', zlib.compress(rows)) + chunk(b'IEND', b''))


def bright_pixels(rgba, width, height, scale):
    """Bright pixels between the bar and messages at the top and the controls.

    Fixture subtitles are placed mid-frame, so a visible transport (live pointer activity on a
    shared desktop) cannot hide or imitate them. The generated video background is dark blue.
    """
    return count_bright(rgba, width, int(height * 0.3), height - int(150 * scale))


def count_bright(rgba, width, top, bottom):
    count = 0
    for y in range(top, max(top, bottom)):
        row = rgba[y * width * 4:(y + 1) * width * 4]
        for x in range(0, len(row), 4):
            if max(row[x:x + 3]) > 180:
                count += 1
    return count


def bottom_band(rgba, width, height, scale):
    """WebVTT escapes positioning tags, so its cue stays at the bottom. Count it only when the
    controls (#1B1E26 at the capsule's left end) are hidden; otherwise report inconclusive (-1)."""
    left = (width / scale - min(820, width / scale - 48)) / 2
    x, y = int((left + 10) * scale), height - int(72 * scale)
    pixel = rgba[(y * width + x) * 4:(y * width + x) * 4 + 3]
    if all(abs(a - b) <= 4 for a, b in zip(pixel, (27, 30, 38))):
        return -1
    return count_bright(rgba, width, height - int(150 * scale), height)


def spu_packet(width, height, x, y, frames_visible):
    """One DVD sub-picture: a solid rectangle in color 1, shown immediately, hidden later."""
    line = b'\x00\x01'  # RLE end-of-line code filling the row with pixel value 1.
    top = line * ((height + 1) // 2)
    bottom = line * (height // 2)
    pixels_at = 4
    control = pixels_at + len(top) + len(bottom)
    second = control + 4 + 3 + 3 + 7 + 5 + 1 + 1
    first_commands = (b'\x03\x00\x10'                # color 1 -> palette index 1, others 0
                      + b'\x04\x00\xf0'              # color 1 opaque, others transparent
                      + b'\x05' + bytes([x >> 4, ((x & 15) << 4) | ((x + width - 1) >> 8), (x + width - 1) & 255,
                                         y >> 4, ((y & 15) << 4) | ((y + height - 1) >> 8), (y + height - 1) & 255])
                      + b'\x06' + struct.pack('>HH', pixels_at, pixels_at + len(top))
                      + b'\x01' + b'\xff')
    delay = min(65535, frames_visible)
    sequences = struct.pack('>HH', 0, second) + first_commands + struct.pack('>HH', delay, second) + b'\x02\xff'
    body = top + bottom + sequences
    assert control + 4 + len(first_commands) == second
    return struct.pack('>HH', 4 + len(body), control) + body


def vobsub(directory, start_seconds, duration_seconds):
    """Write a minimal VobSub .idx/.sub pair (MPEG-PS private stream 1, substream 0x20)."""
    spu = spu_packet(240, 48, 240, 216, int(duration_seconds * 90000 / 1024))
    pts = int(start_seconds * 90000)
    pts_bytes = bytes([0x21 | ((pts >> 29) & 0x0e), (pts >> 22) & 0xff, ((pts >> 14) & 0xfe) | 1,
                       (pts >> 7) & 0xff, ((pts << 1) & 0xfe) | 1])
    pes_body = b'\x81\x80\x05' + pts_bytes + b'\x20' + spu
    pack = b'\x00\x00\x01\xba\x44\x00\x04\x00\x04\x01\x01\x89\xc3\xf8'
    packet = pack + b'\x00\x00\x01\xbd' + struct.pack('>H', len(pes_body)) + pes_body
    padding = 2048 - len(packet)
    assert padding >= 6
    packet += b'\x00\x00\x01\xbe' + struct.pack('>H', padding - 6) + b'\xff' * (padding - 6)
    (directory / 'bitmap.sub').write_bytes(packet)
    palette = ', '.join(['000000', 'ffffff'] + ['808080'] * 14)
    stamp = '00:00:%02d:%03d' % (int(start_seconds), int(start_seconds * 1000) % 1000)
    (directory / 'bitmap.idx').write_text(
        '# VobSub index file, v7 (do not modify this line!)\nsize: 720x480\n'
        f'palette: {palette}\n\nid: de, index: 0\ntimestamp: {stamp}, filepos: 000000000\n',
        encoding='ascii')


ASS_HEADER = """[Script Info]
ScriptType: v4.00+
PlayResX: 720
PlayResY: 480

[V4+ Styles]
Format: Name, Fontname, Fontsize, PrimaryColour, SecondaryColour, OutlineColour, BackColour, Bold, Italic, Underline, StrikeOut, ScaleX, ScaleY, Spacing, Angle, BorderStyle, Outline, Shadow, Alignment, MarginL, MarginR, MarginV, Encoding
Style: Default,Arial,40,&H0000FFFF,&H000000FF,&H00000000,&H00000000,-1,0,0,0,100,100,0,0,1,2,0,5,20,20,30,1

[Events]
Format: Layer, Start, End, Style, Name, MarginL, MarginR, MarginV, Effect, Text
"""


def fixtures(directory, ffmpeg):
    directory.mkdir(parents=True)
    (directory / 'eng.srt').write_text('1\n00:00:00,300 --> 00:00:59,000\n{\\an5}English embedded line\n', encoding='utf-8')
    (directory / 'fre.ass').write_text(ASS_HEADER + 'Dialogue: 0,0:00:00.30,0:00:59.00,Default,,0,0,0,,Ligne française stylée\n', encoding='utf-8')
    vobsub(directory, 0.3, 58.0)
    def run(*args):
        subprocess.run([ffmpeg, '-hide_banner', '-loglevel', 'error', '-y', *args], check=True, cwd=directory)
    run('-f', 'lavfi', '-i', f'color=c={BACKGROUND}:s=720x480:r=25:d=60',
        '-f', 'lavfi', '-i', 'sine=frequency=440:duration=60', '-f', 'lavfi', '-i', 'sine=frequency=660:duration=60',
        '-i', 'eng.srt', '-i', 'fre.ass', '-i', 'bitmap.idx',
        '-map', '0:v', '-map', '1:a', '-map', '2:a', '-map', '3:s', '-map', '4:s', '-map', '5:s',
        '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-c:s:0', 'srt', '-c:s:1', 'ass', '-c:s:2', 'copy',
        '-metadata:s:a:0', 'language=eng', '-metadata:s:a:0', 'title=Main',
        '-metadata:s:a:1', 'language=jpn', '-metadata:s:a:1', 'title=Commentary',
        '-metadata:s:s:0', 'language=eng', '-metadata:s:s:1', 'language=fre', '-metadata:s:s:1', 'title=Styled',
        '-metadata:s:s:2', 'language=ger',
        '-disposition:a:0', 'default', '-disposition:a:1', '0',
        '-disposition:s:0', '0', '-disposition:s:1', 'default', '-disposition:s:2', '0', 'tracks test.mkv')
    run('-f', 'lavfi', '-i', f'color=c={BACKGROUND}:s=720x480:r=25:d=60', '-f', 'lavfi', '-i', 'sine=frequency=330:duration=60',
        '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest', 'subtitle test.mp4')
    # Sidecars: cues start at 12 s so the delay check can prove direction (negative = earlier).
    (directory / 'subtitle test.srt').write_text('1\n00:00:12,000 --> 00:00:59,000\n{\\an5}Sidecar SRT line\n', encoding='utf-8')
    (directory / 'subtitle test.en.vtt').write_text('WEBVTT\n\n00:00:12.000 --> 00:00:59.000\nSidecar WebVTT line\n', encoding='utf-8')
    (directory / 'other.srt').write_text('1\n00:00:00,000 --> 00:00:59,000\nUnrelated\n', encoding='utf-8')
    (directory / 'styled.ass').write_text(ASS_HEADER + 'Dialogue: 0,0:00:00.00,0:00:59.00,Default,,0,0,0,,Styled external line\n', encoding='utf-8')
    (directory / 'unicode ü 字幕.vtt').write_text('WEBVTT\n\n00:00:00.000 --> 00:00:59.000\nمرحبا — こんにちは — नमस्ते\n', encoding='utf-8')
    (directory / 'garbage.ass').write_bytes(bytes(range(256)) * 8)
    names = ['tracks test.mkv', 'subtitle test.mp4', 'subtitle test.srt', 'subtitle test.en.vtt', 'other.srt',
             'styled.ass', 'unicode ü 字幕.vtt', 'garbage.ass', 'bitmap.idx', 'bitmap.sub', 'eng.srt', 'fre.ass']
    names += pgs_fixture.make(directory, ffmpeg, BACKGROUND)
    return {name: sha256(directory / name) for name in names}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/hushframe.exe')
    parser.add_argument('--output-dir', type=Path)
    parser.add_argument('--ffmpeg', default='ffmpeg')
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows native verification required'
    output = (args.output_dir or ROOT / '.build' / ('m3-' + uuid.uuid4().hex)).resolve()
    assert output.is_relative_to(ROOT / '.build'), 'Outputs must be inside .build'
    output.mkdir(parents=True, exist_ok=False)
    media = output / 'fixtures'
    binary = args.binary.resolve()
    assert binary.is_file(), 'Release build missing'
    summary = {'binary_sha256': sha256(binary), 'fixtures': fixtures(media, args.ffmpeg), 'sessions': {},
               'status': 'incomplete',
               'limits': 'Generated synthetic fixtures; app framebuffer captures and confirmed engine '
                         'properties. Audible track difference, attached fonts and complex-script '
                         'shaping quality are not judged automatically. PGS uses a generated single-caption stream, not a disc rip.'}
    mkv, mp4 = media / 'tracks test.mkv', media / 'subtitle test.mp4'

    def run(name, steps):
        session = output / name
        script = output / (name + '-script.json')
        script.write_text(json.dumps({'output': str(session), 'steps': [dict(at=t, action=a, **v) for t, a, v in steps]}, indent=2), encoding='utf-8')
        with (output / (name + '.stderr')).open('w', encoding='utf-8') as stderr:
            process = subprocess.Popen([str(binary), '--runtime-dir', str(ROOT / 'runtime/mpv'), '--verify-interface', str(script)],
                                       stdout=subprocess.DEVNULL, stderr=stderr, creationflags=subprocess.CREATE_NO_WINDOW)
            try:
                assert process.wait(timeout=steps[-1][0] + 20) == 0, 'App process failed'
            finally:
                if process.poll() is None:
                    process.terminate()
        report = json.loads((session / 'report.json').read_text(encoding='utf-8'))
        assert report['completed_steps'] == report['expected_steps'], 'Probe did not finish'
        records = {r['name']: r for r in report['records'] if not r['name'].startswith('capture:')}
        bright = {}
        scales = {r['name'][8:]: r['pixels_per_point'] for r in report['records'] if r['name'].startswith('capture:')}
        for capture in report['captures']:
            rgba = (session / (capture['name'] + '.rgba')).read_bytes()
            png(session / (capture['name'] + '.png'), capture['width'], capture['height'], rgba)
            measure = bottom_band if capture['name'].endswith('-vtt') else bright_pixels
            bright[capture['name']] = measure(rgba, capture['width'], capture['height'], scales[capture['name']])
        summary['sessions'][name] = {'records': report['records'], 'bright_pixels': bright}
        return records, bright

    def s(t, action, **values):
        return (t, action, values)

    def tracks(record, kind):
        return [t for t in record['tracks'] if t['kind'] == kind]

    def selected(record, kind):
        return [t for t in tracks(record, kind) if t['selected']]

    try:
        # Embedded tracks: labels, Auto default, audio switch, text/bitmap selection, Off, invalid ID.
        r, b = run('embedded', [
            s(3, 'open', path=str(mkv)), s(7, 'record', name='loaded'), s(7.2, 'track', kind='subtitle', index=0),
            s(11, 'capture', name='sub-off'), s(11.2, 'record', name='off'),
            s(11.5, 'track', kind='audio', index=2), s(12.5, 'record', name='audio-2'),
            s(12.7, 'track', kind='subtitle', index=1), s(16.5, 'capture', name='sub-text'), s(16.7, 'record', name='text'),
            s(17, 'track', kind='subtitle', index=3), s(21, 'capture', name='sub-bitmap'), s(21.2, 'record', name='bitmap'),
            s(21.5, 'track', kind='subtitle', index=2), s(25.5, 'capture', name='sub-styled'), s(25.7, 'record', name='styled'),
            s(26, 'track', kind='subtitle', index=9), s(27, 'record', name='invalid'), s(28, 'close')])
        loaded = r['loaded']
        assert loaded['phase'] == 'Ready' and loaded['error'] is None, loaded
        audio, subs = tracks(loaded, 'Audio'), tracks(loaded, 'Subtitle')
        assert [t['label'] for t in audio] == ['Main — English, AAC, Default', 'Commentary — Japanese, AAC'], audio
        assert len(subs) == 3 and subs[0]['label'].startswith('Subtitle 1 — English, SRT'), subs
        assert subs[1]['label'] == 'Styled — French, ASS, Default', subs
        assert subs[2]['codec'] == 'dvd_subtitle' and 'DVD image' in subs[2]['label'], subs
        assert [t['label'] for t in selected(loaded, 'Subtitle')] == [subs[1]['label']], 'Auto must honor the default flag'
        assert selected(loaded, 'Audio')[0]['id'] == audio[0]['id']
        assert not selected(r['off'], 'Subtitle'), 'Subtitles Off not confirmed'
        assert selected(r['audio-2'], 'Audio')[0]['id'] == audio[1]['id'], 'Audio switch not confirmed'
        assert selected(r['text'], 'Subtitle')[0]['id'] == subs[0]['id']
        assert selected(r['bitmap'], 'Subtitle')[0]['id'] == subs[2]['id']
        assert selected(r['styled'], 'Subtitle')[0]['id'] == subs[1]['id']
        assert r['invalid']['warning'] == 'That track is no longer available.' and r['invalid']['phase'] == 'Ready'
        assert selected(r['invalid'], 'Subtitle')[0]['id'] == subs[1]['id'], 'Invalid ID changed selection'
        assert b['sub-off'] < 50, b
        for name in ('sub-text', 'sub-bitmap', 'sub-styled'):
            assert b[name] > 400, (name, b)

        # External subtitles: sidecars, explicit load/selection, failures, delay direction, reset on replace.
        r, b = run('external', [
            s(3, 'open', path=str(mp4)), s(7, 'record', name='sidecars'), s(7.2, 'capture', name='before-cue'),
            s(7.4, 'delay', delta=-8.0), s(10.8, 'capture', name='delay-earlier'), s(11, 'record', name='delay'),
            s(11.2, 'key', key='CloseBracket'), s(12, 'record', name='delay-key'), s(12.2, 'delay', reset=True),
            s(13, 'record', name='delay-reset'),
            s(13.2, 'subtitle', path=str(media / 'styled.ass')), s(17.5, 'capture', name='explicit-ass'), s(17.7, 'record', name='explicit'),
            s(18, 'subtitle', path=str(media / 'unicode ü 字幕.vtt')), s(22, 'capture', name='unicode-vtt'), s(22.2, 'record', name='unicode'),
            s(22.4, 'subtitle', path=str(media / 'missing.srt')), s(23, 'record', name='missing'),
            s(23.2, 'subtitle', path=str(media / 'garbage.ass')), s(25, 'record', name='garbage'),
            s(25.2, 'delay', delta=1.0), s(26, 'record', name='delay-before-replace'),
            s(26.2, 'open', path=str(mkv)), s(30, 'record', name='replaced'),
            s(30.2, 'open_with', path=str(mp4), subtitles=[str(media / 'styled.ass')]), s(30.25, 'open', path=str(mkv)),
            s(35, 'record', name='superseded'), s(35.2, 'open_with', path=str(mp4), subtitles=[str(media / 'styled.ass')]),
            s(40, 'record', name='dropped-pair'), s(41, 'close')])
        side = r['sidecars']
        external = [t for t in tracks(side, 'Subtitle') if t['external']]
        assert len(external) == 2 and not any('Unrelated' in t['label'] for t in external), side
        assert [t['label'] for t in external] == ['subtitle test.srt — SRT, External',
                                                  'subtitle test.en.vtt — English, WebVTT, External'], external
        assert [t['label'] for t in selected(side, 'Subtitle')] == [external[0]['label']], 'Auto did not select the plain sidecar'
        assert b['before-cue'] < 50 and b['delay-earlier'] > 300, ('Negative delay must show the 12 s cue earlier', b)
        assert abs(r['delay']['subtitle_delay'] + 8.0) < 1e-6, r['delay']
        assert abs(r['delay-key']['subtitle_delay'] + 7.9) < 1e-6, r['delay-key']
        assert r['delay-reset']['subtitle_delay'] == 0
        ex = selected(r['explicit'], 'Subtitle')
        assert len(ex) == 1 and ex[0]['external'] and len(tracks(r['explicit'], 'Subtitle')) == 3, r['explicit']
        assert b['unicode-vtt'] != -1, 'Transport covered the WebVTT cue; rerun without pointer activity'
        assert b['explicit-ass'] > 400 and b['unicode-vtt'] > 400, b
        assert selected(r['unicode'], 'Subtitle')[0]['label'].startswith('unicode ü 字幕.vtt'), r['unicode']
        assert r['missing']['phase'] == 'Ready' and 'subtitle' in (r['missing']['warning'] or '').lower(), r['missing']
        assert r['garbage']['phase'] == 'Ready', r['garbage']
        assert abs(r['delay-before-replace']['subtitle_delay'] - 1.0) < 1e-6
        rep = r['replaced']
        assert rep['subtitle_delay'] == 0 and not any(t['external'] for t in rep['tracks']), 'State leaked across items'
        sup = r['superseded']
        assert sup['phase'] == 'Ready' and not any(t['external'] for t in sup['tracks']), 'Subtitle attached to superseded item'
        pair = r['dropped-pair']
        pair_selected = selected(pair, 'Subtitle')
        assert pair_selected and pair_selected[0]['label'].startswith('styled.ass'), pair

        # The Subtitles menu by keyboard, then the tracks button of the controls by pointer, at
        # 1100x700 logical: open, inspect, choose a track.
        r, _ = run('menus', [
            s(3, 'open', path=str(mkv)), s(7, 'key', key='Space'),
            s(8, 'key', key='S', alt=True), s(9, 'capture', name='subtitles-menu'), s(9.3, 'key', key='Escape'), s(9.6, 'key', key='Escape'),
            s(10, 'pointer', x=878, y=628), s(10.5, 'pointer', x=878, y=628, click=True), s(11.5, 'capture', name='tracks-menu'),
            s(12, 'pointer', x=766, y=205, click=True), s(13.5, 'record', name='clicked'), s(14, 'close')])
        clicked = selected(r['clicked'], 'Audio')
        assert clicked and clicked[0]['label'] == 'Commentary — Japanese, AAC', r['clicked']

        # Session preferences: Off and Always with a language, audio language preference.
        r, _ = run('preferences', [
            s(2.5, 'subtitle', path=str(media / 'styled.ass')), s(2.8, 'record', name='empty-subtitle'),
            s(3, 'preferences', mode='off'), s(3.2, 'open', path=str(mkv)), s(7, 'record', name='off'),
            s(7.2, 'preferences', mode='always', subtitle_languages='de', audio_languages='ja'), s(7.4, 'open', path=str(mkv)),
            s(11, 'record', name='always'), s(11.2, 'preferences', mode='auto', subtitle_languages='en, xx1'),
            s(11.4, 'record', name='invalid-language'), s(12, 'close')])
        assert r['empty-subtitle']['phase'] == 'Empty' and 'Open a video first' in r['empty-subtitle']['warning']
        assert not selected(r['off'], 'Subtitle'), r['off']
        always = r['always']
        assert 'German' in selected(always, 'Subtitle')[0]['label'], always
        assert 'Japanese' in selected(always, 'Audio')[0]['label'], always
        assert 'xx1' in (r['invalid-language']['preference_error'] or ''), r['invalid-language']
        # Blu-ray PGS: generated .sup stream muxed into MKV; default track shown, Off hides it.
        r, b = run('pgs', [
            s(3, 'open', path=str(media / 'pgs test.mkv')), s(7, 'record', name='loaded'), s(7.2, 'capture', name='pgs-on'),
            s(7.5, 'track', kind='subtitle', index=0), s(10, 'capture', name='pgs-off'), s(10.2, 'record', name='off'),
            s(10.5, 'track', kind='subtitle', index=1), s(13, 'capture', name='pgs-again'), s(13.5, 'close')])
        pgs = tracks(r['loaded'], 'Subtitle')
        assert len(pgs) == 1 and pgs[0]['codec'] == 'hdmv_pgs_subtitle' and 'PGS image' in pgs[0]['label'], pgs
        assert selected(r['loaded'], 'Subtitle'), 'Default PGS track not selected'
        assert not selected(r['off'], 'Subtitle'), r['off']
        assert b['pgs-on'] > 400 and b['pgs-again'] > 400 and b['pgs-off'] < 50, b
        summary['status'] = 'passed'
    finally:
        (output / 'summary.json').write_text(json.dumps(summary, indent=2, ensure_ascii=False), encoding='utf-8')
        print('Evidence: ' + str(output / 'summary.json'), flush=True)


if __name__ == '__main__':
    main()
