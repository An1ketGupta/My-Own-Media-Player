"""M5 privacy check (P11/T19): ordinary local playback makes no network access.

A loopback TCP listener stands in for the network. Local files that try to reference it (an
HLS-style playlist disguised as media, a plain M3U disguised as media, a playlist import with a
URL, an external subtitle reference) are opened through the release app with an isolated data
directory. The listener must receive no connection, and the app process must own no TCP/UDP
sockets while playing a normal file. Standard library plus ffmpeg; no shell interpretation.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import socket
import subprocess
import threading
import time
import uuid

ROOT = Path(__file__).resolve().parent.parent


def sha256(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


class Listener:
    """Accept and record every loopback connection attempt (HTTP-looking or not)."""

    def __init__(self):
        self.socket = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
        self.socket.bind(('127.0.0.1', 0))
        self.socket.listen(16)
        self.socket.settimeout(0.2)
        self.port = self.socket.getsockname()[1]
        self.hits = []
        self.running = True
        self.thread = threading.Thread(target=self.serve, daemon=True)
        self.thread.start()

    def serve(self):
        while self.running:
            try:
                connection, _ = self.socket.accept()
            except OSError:
                continue
            with connection:
                connection.settimeout(1)
                try:
                    first = connection.recv(256)
                except OSError:
                    first = b''
                self.hits.append({'time': time.time(), 'request': first.decode('latin-1', 'replace').split('\r\n')[0]})

    def close(self):
        self.running = False
        self.thread.join(timeout=2)
        self.socket.close()


def sockets_of(pid):
    """TCP/UDP endpoints owned by pid, from netstat (fixed arguments, no shell)."""
    result = subprocess.run(['netstat', '-ano'], capture_output=True, text=True, check=True)
    owned = []
    for line in result.stdout.splitlines():
        parts = line.split()
        if parts and parts[0] in ('TCP', 'UDP') and parts[-1] == str(pid):
            owned.append(' '.join(parts))
    return owned


def session_log_lines(since):
    """Diagnostics lines written at or after `since` (UTC ISO prefix compare), all rotated files."""
    local = Path(os.environ['LOCALAPPDATA'])
    # Developer runs log to the folder of the earlier name until an ordinary start has renamed it.
    folder = local / 'Velour'
    directory = (folder if folder.exists() or not (local / 'Hushframe').exists() else local / 'Hushframe') / 'logs'
    lines = []
    for path in sorted(directory.glob('player*.log')):
        for line in path.read_text(encoding='utf-8', errors='replace').splitlines():
            if line[:26] >= since:
                lines.append(line)
    return lines


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/velour.exe')
    parser.add_argument('--output-dir', type=Path)
    parser.add_argument('--ffmpeg', default='ffmpeg')
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows native verification required'
    output = (args.output_dir or ROOT / '.build' / ('m5-privacy-' + uuid.uuid4().hex)).resolve()
    assert output.is_relative_to(ROOT / '.build'), 'Outputs must be inside .build'
    output.mkdir(parents=True, exist_ok=False)
    binary = args.binary.resolve()
    assert binary.is_file(), 'Release build missing'
    media = output / 'fixtures'
    media.mkdir()
    listener = Listener()
    url = f'http://127.0.0.1:{listener.port}'
    subprocess.run([args.ffmpeg, '-hide_banner', '-loglevel', 'error', '-y', '-f', 'lavfi', '-i',
                    'color=c=0x203040:s=320x240:r=10:d=20', '-f', 'lavfi', '-i', 'sine=frequency=440:duration=20',
                    '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-shortest',
                    'normal.mp4'], check=True, cwd=media)
    (media / 'hls disguised.mp4').write_text(
        '#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:10\n#EXTINF:10.0,\n'
        f'{url}/segment0.ts\n#EXT-X-ENDLIST\n', encoding='ascii')
    (media / 'playlist disguised.mkv').write_text(f'#EXTM3U\n#EXTINF:5,Remote\n{url}/remote.mp4\n', encoding='ascii')
    (media / 'remote.m3u8').write_text(f'#EXTM3U\n{url}/import.mp4\n\\\\localhost\\velour-none\\share.mp4\nnormal.mp4\n', encoding='utf-8')
    (media / 'normal.srt').write_text('1\n00:00:00,000 --> 00:00:19,000\nLocal subtitle\n', encoding='utf-8')
    hashes = {p.name: sha256(p) for p in media.iterdir()}
    summary = {'binary_sha256': sha256(binary), 'listener_port': listener.port, 'fixtures': hashes,
               'status': 'incomplete', 'limits': 'Loopback listener and per-process socket table; does not '
               'inspect DNS caches, other processes, or OS-level telemetry outside the app.'}
    steps = [
        dict(at=3, action='open', path=str(media / 'normal.mp4')),
        dict(at=3.5, action='record', name='normal-opened'),
        dict(at=5, action='subtitle', path=str(media / 'normal.srt')),
        dict(at=6.5, action='record', name='normal-playing'),
        dict(at=7, action='open', path=str(media / 'hls disguised.mp4')),
        dict(at=12, action='record', name='hls'),
        dict(at=12.2, action='open', path=str(media / 'playlist disguised.mkv')),
        dict(at=17, action='record', name='playlist'),
        dict(at=17.2, action='import', path=str(media / 'remote.m3u8')),
        dict(at=19, action='record', name='import'),
        dict(at=22, action='record', name='after-import'),
        dict(at=23, action='close'),
    ]
    script = output / 'script.json'
    session = output / 'session'
    script.write_text(json.dumps({'output': str(session), 'steps': steps}, indent=2), encoding='utf-8')
    socket_samples = []
    log_since = time.strftime('%Y-%m-%dT%H:%M:%S', time.gmtime(time.time() - 1))
    try:
        process = subprocess.Popen([str(binary), '--runtime-dir', str(ROOT / 'runtime/mpv'), '--data-dir',
                                    str(output / 'data'), '--verify-interface', str(script)],
                                   stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                                   creationflags=subprocess.CREATE_NO_WINDOW)
        try:
            started = time.time()
            while process.poll() is None and time.time() - started < 45:
                socket_samples.append({'seconds': round(time.time() - started, 2), 'sockets': sockets_of(process.pid)})
                time.sleep(1)
            assert process.wait(timeout=45) == 0, 'App process failed'
        finally:
            if process.poll() is None:
                process.terminate()
        time.sleep(1)
        report = json.loads((session / 'report.json').read_text(encoding='utf-8'))
        assert report['completed_steps'] == report['expected_steps'], 'Probe did not finish'
        records = {r['name']: r for r in report['records']}
        summary['records'] = report['records']
        summary['socket_samples'] = socket_samples
        summary['listener_hits'] = listener.hits
        assert records['normal-playing']['phase'] == 'Ready', records['normal-playing']
        assert any(t['external'] for t in records['normal-playing']['tracks']), 'Local subtitle not loaded'
        for name in ('hls', 'playlist'):
            assert records[name]['phase'] != 'Ready' or not records[name]['video'], (name, records[name])
        imported = records['after-import']
        assert [e['name'] for e in imported['queue']][-1:] == ['normal.mp4'], imported
        assert not any(e['name'] == 'share.mp4' for e in imported['queue']), ('Network path queued', imported)
        assert '1 item' in (records['import']['warning'] or ''), ('Network path skipped with a message', records['import'])
        assert not listener.hits, ('Network access attempted', listener.hits)
        owned = [s for sample in socket_samples for s in sample['sockets']]
        assert not owned, ('App owned network sockets', owned)
        assert all(sha256(media / n) == h for n, h in hashes.items()), 'Fixtures changed'
        # Diagnostics must not contain media/subtitle paths, file names, URLs or the listener.
        log = session_log_lines(log_since)
        needles = [str(output), output.name, 'normal', 'disguised', 'remote', '.mp4', '.mkv', '.srt', '.m3u8',
                   'http', str(listener.port), 'Local subtitle']
        leaks = [line for line in log if any(n.lower() in line.lower() for n in needles)]
        summary['log'] = {'lines': len(log), 'events': sorted({line.split()[2] for line in log if len(line.split()) > 2}),
                          'leaks': leaks}
        assert log, 'No diagnostics lines from this session'
        assert not leaks, ('Diagnostics contain private values', leaks)
        summary['status'] = 'passed'
    finally:
        listener.close()
        (output / 'summary.json').write_text(json.dumps(summary, indent=2), encoding='utf-8')
        print('Evidence: ' + str(output / 'summary.json'), flush=True)


if __name__ == '__main__':
    main()
