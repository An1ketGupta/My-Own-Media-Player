"""Generate a Blu-ray PGS (HDMV Presentation Graphic Stream) subtitle fixture. Standard library plus ffmpeg.

No common encoder writes PGS, so this script writes the segments itself: presentation
composition (PCS), window (WDS), palette (PDS), object (ODS) and END. One display set shows a
white "PGS OK" caption with a black border mid-frame from START to END seconds, and a second,
empty display set clears it. ffmpeg then muxes the raw .sup stream into an MKV without
re-encoding it.

Usage (writes `pgs test.sup` and `pgs test.mkv` into the directory):

    python scripts/pgs_fixture.py .build/manual/fixtures
"""
import argparse
from pathlib import Path
import struct
import subprocess

WIDTH, HEIGHT = 720, 480
# 5x7 glyphs; '#' is ink.
GLYPHS = {
    'P': ['####.', '#...#', '#...#', '####.', '#....', '#....', '#....'],
    'G': ['.###.', '#...#', '#....', '#.###', '#...#', '#...#', '.###.'],
    'S': ['.####', '#....', '#....', '.###.', '....#', '....#', '####.'],
    'O': ['.###.', '#...#', '#...#', '#...#', '#...#', '#...#', '.###.'],
    'K': ['#...#', '#..#.', '#.#..', '##...', '#.#..', '#..#.', '#...#'],
    ' ': ['.....'] * 7,
}
TRANSPARENT, INK, BORDER = 0, 1, 2


def caption(text, scale=6, border=2):
    """Palette-index bitmap rows for `text`, framed by a solid border box."""
    glyph_w, glyph_h, gap = 5 * scale, 7 * scale, scale
    inner_w = len(text) * (glyph_w + gap) - gap
    pad = 3 * scale
    width, height = inner_w + 2 * pad, glyph_h + 2 * pad
    rows = [[BORDER] * width for _ in range(height)]
    for y in range(border, height - border):
        for x in range(border, width - border):
            rows[y][x] = TRANSPARENT
    for index, char in enumerate(text):
        glyph = GLYPHS[char]
        left = pad + index * (glyph_w + gap)
        for gy, line in enumerate(glyph):
            for gx, cell in enumerate(line):
                if cell == '#':
                    for y in range(pad + gy * scale, pad + (gy + 1) * scale):
                        for x in range(left + gx * scale, left + (gx + 1) * scale):
                            rows[y][x] = INK
    return width, height, rows


def rle(rows):
    """PGS run-length encoding: per line, runs of one palette index, then 00 00."""
    out = bytearray()
    for row in rows:
        x = 0
        while x < len(row):
            color, run = row[x], 1
            while x + run < len(row) and row[x + run] == color and run < 16383:
                run += 1
            if color == 0:
                out += bytes([0, run]) if run < 64 else bytes([0, 0x40 | (run >> 8), run & 0xFF])
            elif run < 3:
                out += bytes([color]) * run
            else:
                out += bytes([0, 0x80 | run, color]) if run < 64 else bytes([0, 0xC0 | (run >> 8), run & 0xFF, color])
            x += run
        out += b'\x00\x00'
    return bytes(out)


def segment(kind, pts, body):
    return b'PG' + struct.pack('>IIBH', pts, 0, kind, len(body)) + body


def display_set(pts, number, state, objects, window, palette=None, obj=None):
    """One display set. `objects` lists (object_id, x, y) shown in window 0."""
    pcs = struct.pack('>HHBHBBBB', WIDTH, HEIGHT, 0x10, number, state, 0, 0, len(objects))
    for object_id, x, y in objects:
        pcs += struct.pack('>HBBHH', object_id, 0, 0, x, y)
    data = segment(0x16, pts, pcs)
    data += segment(0x17, pts, struct.pack('>BBHHHH', 1, 0, *window))
    if palette is not None:
        entries = b''.join(struct.pack('>BBBBB', index, y, cr, cb, alpha) for index, y, cr, cb, alpha in palette)
        data += segment(0x14, pts, b'\x00\x00' + entries)
    if obj is not None:
        width, height, pixels = obj
        length = len(pixels) + 4  # The 24-bit length includes the width and height fields.
        assert length < 1 << 24 and len(pixels) < 65000, 'Object must fit one ODS segment'
        body = struct.pack('>HBB', 0, 0, 0xC0) + length.to_bytes(3, 'big') + struct.pack('>HH', width, height) + pixels
        data += segment(0x15, pts, body)
    return data + segment(0x80, pts, b'')


def write_sup(path, start_seconds, end_seconds, text='PGS OK'):
    width, height, rows = caption(text)
    x, y = (WIDTH - width) // 2, (HEIGHT - height) // 2
    window = (x, y, width, height)
    palette = [(INK, 235, 128, 128, 255), (BORDER, 16, 128, 128, 255)]
    show = display_set(int(start_seconds * 90000), 0, 0x80, [(0, x, y)], window, palette, (width, height, rle(rows)))
    clear = display_set(int(end_seconds * 90000), 1, 0x00, [], window)
    path.write_bytes(show + clear)
    return (width, height)


def make(directory, ffmpeg='ffmpeg', background='0x203040', start=0.3, end=58.0, duration=60):
    """Write `pgs test.sup` and `pgs test.mkv` (video, tone, one German PGS track) into directory."""
    directory = Path(directory)
    directory.mkdir(parents=True, exist_ok=True)
    write_sup(directory / 'pgs test.sup', start, end)
    subprocess.run([ffmpeg, '-hide_banner', '-loglevel', 'error', '-y',
                    '-f', 'lavfi', '-i', f'color=c={background}:s={WIDTH}x{HEIGHT}:r=25:d={duration}',
                    '-f', 'lavfi', '-i', f'sine=frequency=440:duration={duration}',
                    '-f', 'sup', '-i', 'pgs test.sup',
                    '-map', '0:v', '-map', '1:a', '-map', '2:s',
                    '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac', '-c:s', 'copy',
                    '-metadata:s:s:0', 'language=ger', '-metadata:s:s:0', 'title=Blu-ray',
                    '-disposition:s:0', 'default', 'pgs test.mkv'],
                   check=True, cwd=directory)
    return ['pgs test.sup', 'pgs test.mkv']


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument('directory', type=Path)
    parser.add_argument('--ffmpeg', default='ffmpeg')
    args = parser.parse_args()
    for name in make(args.directory, args.ffmpeg):
        print(args.directory / name)


if __name__ == '__main__':
    main()
