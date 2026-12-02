"""Generate the application-owned Hushframe icon (packaging/icon/hushframe.ico) from design tokens.

Geometry only: a rounded panel tile, a quiet frame outline and an accent play mark. Requires Pillow.
Run: python scripts/make_icon.py
"""
from pathlib import Path

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
PANEL = (0x1A, 0x1D, 0x24, 255)
DIVIDER = (0x3A, 0x42, 0x52, 255)
ACCENT = (0x80, 0xB7, 0xFF, 255)
SIZES = [16, 24, 32, 48, 64, 128, 256]


def draw(size, scale=8):
    canvas = size * scale
    image = Image.new('RGBA', (canvas, canvas), (0, 0, 0, 0))
    pen = ImageDraw.Draw(image)
    unit = canvas / 256
    pen.rounded_rectangle([8 * unit, 8 * unit, 248 * unit, 248 * unit], radius=52 * unit, fill=PANEL)
    # The "frame": a softly rounded screen outline, omitted at tiny sizes where it becomes noise.
    if size >= 32:
        pen.rounded_rectangle([44 * unit, 64 * unit, 212 * unit, 192 * unit], radius=18 * unit,
                              outline=DIVIDER, width=max(1, round(10 * unit)))
    # Play mark, optically centred (shifted right by a few units).
    left, top, bottom, tip = 104, 88, 168, 168
    if size < 32:
        left, top, bottom, tip = 92, 68, 188, 188
    pen.polygon([(left * unit, top * unit), (left * unit, bottom * unit), (tip * unit, (top + bottom) / 2 * unit)],
                fill=ACCENT)
    return image.resize((size, size), Image.LANCZOS)


def main():
    output = ROOT / 'packaging' / 'icon'
    output.mkdir(parents=True, exist_ok=True)
    images = [draw(size) for size in SIZES]
    images[-1].save(output / 'hushframe.ico', sizes=[(s, s) for s in SIZES], append_images=images[:-1])
    images[-1].save(output / 'hushframe-256.png')
    # Raw 64x64 RGBA for the window icon (include_bytes! in src/main.rs).
    (output / 'hushframe-64.rgba').write_bytes(draw(64).tobytes())
    print(output / 'hushframe.ico')


if __name__ == '__main__':
    main()
