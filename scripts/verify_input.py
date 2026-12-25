"""Click the player's real buttons with the real mouse while a video plays, and time what the screen shows.

The interface probe hands its input straight to the interface, so it cannot notice clicks that Windows holds back.
These checks go the whole way: a mouse event in Windows, and the answer read from the screen. The video has as many
frames as most displays show pictures (60 per second), which leaves the window the least room.

Moves the pointer for about 40 s. Do not use the computer meanwhile; the checks stop when the pointer moves on
its own or another window is in the way.
"""
import argparse
import ctypes
import json
import math
import statistics
import subprocess
import threading
import time
import uuid
from ctypes import wintypes
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
user32, gdi32 = ctypes.WinDLL('user32'), ctypes.WinDLL('gdi32')
user32.WindowFromPoint.restype = wintypes.HWND
user32.WindowFromPoint.argtypes = [wintypes.POINT]
user32.GetDC.restype = ctypes.c_void_p
gdi32.CreateCompatibleDC.restype = gdi32.CreateCompatibleBitmap.restype = ctypes.c_void_p
gdi32.CreateCompatibleDC.argtypes = gdi32.DeleteObject.argtypes = gdi32.DeleteDC.argtypes = [ctypes.c_void_p]
user32.ReleaseDC.argtypes = gdi32.SelectObject.argtypes = [ctypes.c_void_p, ctypes.c_void_p]
gdi32.CreateCompatibleBitmap.argtypes = [ctypes.c_void_p, ctypes.c_int, ctypes.c_int]
gdi32.BitBlt.argtypes = [ctypes.c_void_p] + [ctypes.c_int] * 4 + [ctypes.c_void_p] + [ctypes.c_int] * 2 + [wintypes.DWORD]
gdi32.GetDIBits.argtypes = [ctypes.c_void_p, ctypes.c_void_p, wintypes.UINT, wintypes.UINT, ctypes.c_void_p, ctypes.c_void_p,
                            wintypes.UINT]
MOVE, DOWN, UP = 0x8001, 0x0002, 0x0004
# Places in the window at its usual size of 1100x700, in points.
PLAY, VOLUME, REST = (224, 629), (834, 629), (560, 300)
SYMBOL = (214, 619, 234, 639)
POPUP = (824, 560, 846, 572)
RAIL, RAIL_Y = (886, 1016), 580
ANSWER_S = 1.5


class Mouse(ctypes.Structure):
    _fields_ = [('dx', wintypes.LONG), ('dy', wintypes.LONG), ('data', wintypes.DWORD), ('flags', wintypes.DWORD),
                ('time', wintypes.DWORD), ('extra', ctypes.c_void_p)]


class Input(ctypes.Structure):
    _fields_ = [('kind', wintypes.DWORD), ('mouse', Mouse)]


class Header(ctypes.Structure):
    _fields_ = [('size', wintypes.DWORD), ('width', wintypes.LONG), ('height', wintypes.LONG), ('planes', wintypes.WORD),
                ('bits', wintypes.WORD), ('compression', wintypes.DWORD), ('bytes', wintypes.DWORD), ('across', wintypes.LONG),
                ('down', wintypes.LONG), ('used', wintypes.DWORD), ('important', wintypes.DWORD)]


def read_screen(left, top, right, bottom):
    """The screen's pixels as RGB. Takes one refresh of the display; Pillow's `ImageGrab` was seen to take two or three."""
    width, height = right - left, bottom - top
    screen = user32.GetDC(None)
    memory = gdi32.CreateCompatibleDC(screen)
    bitmap = gdi32.CreateCompatibleBitmap(screen, width, height)
    try:
        earlier = gdi32.SelectObject(memory, bitmap)
        copied = gdi32.BitBlt(memory, 0, 0, width, height, screen, left, top, 0x00CC0020)
        gdi32.SelectObject(memory, earlier)
        header = Header(ctypes.sizeof(Header), width, -height, 1, 32, 0, 0, 0, 0, 0, 0)
        data = ctypes.create_string_buffer(width * height * 4)
        lines = gdi32.GetDIBits(memory, bitmap, 0, height, data, ctypes.byref(header), 0)
        assert copied and lines == height, 'The screen could not be read'
    finally:
        gdi32.DeleteObject(bitmap)
        gdi32.DeleteDC(memory)
        user32.ReleaseDC(None, screen)
    rgb = bytearray(width * height * 3)
    for channel in range(3):
        rgb[channel::3] = data.raw[2 - channel::4]
    return bytes(rgb)


def send(flags, x=0, y=0):
    width, height = user32.GetSystemMetrics(0), user32.GetSystemMetrics(1)
    event = Input(0, Mouse(round(x * 65535 / (width - 1)), round(y * 65535 / (height - 1)), 0, flags, 0, None))
    assert user32.SendInput(1, ctypes.byref(event), ctypes.sizeof(Input)) == 1, 'Windows refused the input'


class Player:
    def __init__(self, binary, video, data):
        data.mkdir()
        (data / 'settings.toml').write_text('schema_version = 1\n\n[playback]\nvolume = 0.0\n')
        self.process = subprocess.Popen([str(binary), '--runtime-dir', str(ROOT / 'runtime/mpv'), '--data-dir', str(data),
                                         str(video)])
        deadline = time.time() + 15
        while not (window := self.find()) and time.time() < deadline:
            time.sleep(0.02)
        assert window, 'No window appeared'
        time.sleep(1.5)
        self.window = self.find()
        self.scale = user32.GetDpiForWindow(wintypes.HWND(self.window)) / 96
        self.left = self.top = 40
        # Above other windows, at its usual size.
        user32.SetWindowPos(wintypes.HWND(self.window), wintypes.HWND(-1), self.left, self.top, round(1100 * self.scale),
                            round(700 * self.scale), 0x0010)
        time.sleep(0.7)
        self.pointer = None

    def find(self):
        found = []

        @ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
        def visit(hwnd, _):
            area = wintypes.RECT()
            user32.GetWindowRect(wintypes.HWND(hwnd), ctypes.byref(area))
            if self.owner(hwnd) == self.process.pid and user32.IsWindowVisible(wintypes.HWND(hwnd)) and area.right - area.left > 250:
                found.append(hwnd)
            return True
        user32.EnumWindows(visit, 0)
        return found[0] if found else None

    @staticmethod
    def owner(hwnd):
        process = wintypes.DWORD()
        user32.GetWindowThreadProcessId(wintypes.HWND(hwnd), ctypes.byref(process))
        return process.value

    def pixel(self, point):
        return round(self.left + point[0] * self.scale), round(self.top + point[1] * self.scale)

    def grab(self, area):
        return read_screen(*self.pixel(area[:2]), *self.pixel(area[2:]))

    def move(self, point, steps=6):
        now = wintypes.POINT()
        user32.GetCursorPos(ctypes.byref(now))
        assert self.pointer is None or max(abs(now.x - self.pointer[0]), abs(now.y - self.pointer[1])) < 5, 'Someone moved the mouse'
        end = self.pixel(point)
        for step in range(1, steps + 1):
            send(MOVE, now.x + (end[0] - now.x) * step / steps, now.y + (end[1] - now.y) * step / steps)
            time.sleep(0.006)
        self.pointer = end

    def press(self):
        """Only ever clicks on the player."""
        hit = user32.WindowFromPoint(wintypes.POINT(*self.pointer))
        assert self.owner(hit) == self.process.pid, 'Another window is in the way'
        send(DOWN)

    def click(self, hold):
        self.press()
        time.sleep(hold)
        send(UP)
        return time.perf_counter()

    def popup(self):
        data = self.grab(POPUP)
        dark = sum(max(data[i:i + 3]) < 75 for i in range(0, len(data), 3))
        return dark > 0.9 * len(data) / 3

    def handle(self):
        """Place of the volume bar's white handle, in points."""
        left, y = self.pixel((RAIL[0] - 12, RAIL_Y))
        right, _ = self.pixel((RAIL[1] + 12, RAIL_Y))
        data = read_screen(left, y, right, y + 1)
        white = [i // 3 for i in range(0, len(data), 3) if min(data[i:i + 3]) > 235]
        return RAIL[0] - 12 + (sum(white) / len(white)) / self.scale if white else None

    def close(self):
        if window := self.find():
            user32.PostMessageW(wintypes.HWND(window), 0x0010, 0, 0)
        try:
            self.process.wait(8)
        except subprocess.TimeoutExpired:
            self.process.kill()


def answer(since, seen):
    """Milliseconds until the screen shows it, or `None`."""
    while time.perf_counter() - since < ANSWER_S:
        if seen():
            return round((time.perf_counter() - since) * 1000)
    return None


def summary(times):
    came = sorted(time for time in times if time is not None)
    return {'clicks': len(times), 'without_answer': len(times) - len(came),
            'median_ms': statistics.median(came) if came else None,
            'p95_ms': came[math.ceil(0.95 * len(came)) - 1] if came else None, 'samples_ms': times}


def clicks(player, count):
    result = {}
    # Every time below contains one or two of these.
    begin = time.perf_counter()
    for _ in range(20):
        player.grab(SYMBOL)
    result['reading_the_screen_ms'] = round((time.perf_counter() - begin) * 50, 1)

    def pause(hold, moving):
        times = []
        for _ in range(count):
            player.move(PLAY)
            stop = threading.Event()

            def tremble():
                # A gaming mouse reports a thousand times a second, also while a hand only trembles.
                step, (x, y) = 0, player.pointer
                while not stop.is_set():
                    step += 1
                    send(MOVE, x + step // 4 % 3 - 1, y + step // 7 % 3 - 1)
                    time.sleep(0.001)
            hand = threading.Thread(target=tremble)
            if moving:
                hand.start()
            time.sleep(0.15)
            before = player.grab(SYMBOL)
            since = player.click(hold)
            times.append(answer(since, lambda: sum(abs(a - b) > 90 for a, b in zip(player.grab(SYMBOL), before)) > 100))
            stop.set()
            if moving:
                hand.join()
            time.sleep(0.15)
        return summary(times)
    result['play_button_pointer_still'] = pause(0.07, False)
    result['play_button_pointer_moving'] = pause(0.07, True)
    result['play_button_quick_tap'] = pause(0, False)
    if count % 2:
        player.click(0.07)

    player.move(VOLUME)
    times = []
    for turn in range(count | 1):
        before = player.popup()
        times.append(answer(player.click(0.07), lambda: player.popup() != before))
        time.sleep(0.2)
    # Includes the time it takes to fade in completely.
    result['volume_button'] = summary(times)
    for _ in range(5):
        # Only a build that loses clicks needs more than none.
        if player.popup():
            break
        player.click(0.07)
        time.sleep(0.8)
    assert player.popup(), 'The volume bar did not open'

    for name, hold in (('volume_bar_click', 0.07), ('volume_bar_quick_tap', 0)):
        times = []
        for turn in range(count):
            place = RAIL[0] + 15 + (turn * 37) % 100
            player.move((place, RAIL_Y))
            time.sleep(0.05)
            times.append(answer(player.click(hold), lambda: abs((player.handle() or 0) - place) < 4))
        result[name] = summary(times)

    player.move((RAIL[0] + 10, RAIL_Y))
    player.press()
    places, begin = [], time.perf_counter()
    end = RAIL[1] - 10
    while (gone := time.perf_counter() - begin) < 1.5:
        x = RAIL[0] + 10 + (end - RAIL[0] - 10) * gone / 1.5
        player.pointer = player.pixel((x, RAIL_Y))
        send(MOVE, *player.pointer)
        places.append((x, player.handle()))
    player.move((end, RAIL_Y), 1)
    settled = answer(time.perf_counter(), lambda: abs((player.handle() or 0) - end) < 3)
    send(UP)
    seen = [abs(x - at) for x, at in places if at]
    result['volume_bar_drag'] = {'median_distance_points': round(statistics.median(seen), 1) if seen else None,
                                 'places_seen': len({round(at) for _, at in places if at}), 'settled_ms': settled}
    return result


def frames(binary, video, directory, seconds=7):
    """The engine's own count of frames that came too late, with the controls on screen."""
    script = directory / 'frames.json'
    script.write_text(json.dumps({'output': str(directory / 'frames'), 'steps': [
        {'at': 0.2, 'action': 'open', 'path': str(video)}, {'at': 3, 'action': 'record', 'name': 'begin'},
        {'at': 3 + seconds, 'action': 'record', 'name': 'end'}, {'at': 3.2 + seconds, 'action': 'close'}]}))
    subprocess.run([str(binary), '--runtime-dir', str(ROOT / 'runtime/mpv'), '--data-dir', str(directory / 'frames-data'),
                    '--verify-interface', str(script)], check=True, timeout=60)
    report = json.loads(next((directory / 'frames').glob('*.json')).read_text())
    begin, end = ({record['name']: record for record in report['records']}[name] for name in ('begin', 'end'))
    return {'shown': end['new_frames'] - begin['new_frames'], 'seconds': seconds,
            'dropped': end['frame_counters']['dropped'] - begin['frame_counters']['dropped']}


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--binary', type=Path, default=ROOT / 'target/release/velour.exe')
    parser.add_argument('--video', type=Path, help='another video, at least 60 s long, instead of the generated one')
    parser.add_argument('--clicks', type=int, default=8)
    parser.add_argument('--evidence', type=Path)
    parser.add_argument('--measure-only', action='store_true', help='report without checking, for older builds')
    args = parser.parse_args()
    user32.SetProcessDpiAwarenessContext(ctypes.c_void_p(-4))
    ctypes.WinDLL('winmm').timeBeginPeriod(1)
    output = ROOT / '.build' / ('input-' + uuid.uuid4().hex[:8])
    output.mkdir(parents=True)
    video = args.video
    if not video:
        video = output / 'sixty.mp4'
        subprocess.run(['ffmpeg', '-hide_banner', '-loglevel', 'error', '-f', 'lavfi', '-i', 'testsrc2=s=1920x1080:r=60:d=70',
                        '-f', 'lavfi', '-i', 'anullsrc', '-shortest', '-c:v', 'libx264', '-preset', 'ultrafast', '-pix_fmt', 'yuv420p',
                        str(video)], check=True)
    binary = args.binary.resolve()
    result = {'frames': frames(binary, video, output)}
    player = Player(binary, video, output / 'data')
    try:
        result.update(clicks(player, args.clicks))
        player.move(REST)
    finally:
        player.close()
    text = json.dumps(result, indent=1)
    print(text)
    (output / 'result.json').write_text(text)
    if not args.measure_only:
        assert result['frames']['dropped'] <= 0.001 * result['frames']['shown'] + 1, 'Frames were dropped'
        for name, values in result.items():
            if isinstance(values, dict) and 'clicks' in values:
                assert not values['without_answer'], f'{name}: a click had no effect'
                # The budget of docs/performance.md. The volume button's bar takes longer to fade in.
                assert values['p95_ms'] <= (250 if name == 'volume_button' else 100), f"{name}: {values['p95_ms']} ms"
        assert (result['volume_bar_drag']['settled_ms'] or 9999) <= 100, 'The volume bar lagged behind the pointer'
        print('Input checks passed.')
    if args.evidence:
        args.evidence.write_text(text + '\n', encoding='utf-8')


if __name__ == '__main__':
    main()
