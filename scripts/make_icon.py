"""Generate the application-owned Velour icon (packaging/icon/velour.ico): a curtain drawn aside from a play mark.

Geometry only, on a 256 x 256 grid. Small sizes use fewer folds and a larger play mark, so that both stay readable.
Requires Pillow. Run: python scripts/make_icon.py
"""
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw

ROOT = Path(__file__).resolve().parent.parent
STAGE = (0x19, 0x0D, 0x12, 255)
FOLD_DARK = (0x70, 0x16, 0x30, 255)
FOLD = (0xB0, 0x2A, 0x50, 255)
FOLD_LIGHT = (0xE0, 0x56, 0x7A, 255)
PLAY = (0xFF, 0xEB, 0xC8, 255)
SIZES = [16, 20, 24, 32, 40, 48, 64, 128, 256]

# Outlines: a point starts or continues with a straight line; six or four numbers are the control
# points and end of a cubic or quadratic curve.
LARGE = [
    (FOLD_DARK, [(0, 0), (204, 0), (194, 90, 132, 160, 52, 184), (66, 208, 70, 232, 70, 256), (0, 256)]),
    (FOLD, [(64, 0), (134, 0), (130, 80, 100, 142, 52, 184), (54, 120, 66, 60, 64, 0)]),
    (FOLD_LIGHT, [(134, 0), (204, 0), (194, 90, 132, 160, 52, 184), (100, 142, 130, 80, 134, 0)]),
    (FOLD, [(52, 184), (66, 208, 70, 232, 70, 256), (42, 256), (42, 230, 44, 208, 52, 184)]),
    (PLAY, [(144, 140), (144, 130, 153, 135), (215, 171), (223, 176, 215, 181), (153, 217), (144, 222, 144, 212)]),
]
SMALL = [
    (FOLD, [(0, 0), (110, 0), (106, 70, 80, 130, 36, 160), (36, 256), (0, 256)]),
    (FOLD_LIGHT, [(110, 0), (210, 0), (190, 80, 120, 146, 36, 160), (80, 130, 106, 70, 110, 0)]),
    (PLAY, [(116, 112), (222, 172), (116, 232)]),
]


def outline(steps, unit, pieces=48):
    points = []
    for step in steps:
        if len(step) == 2:
            points.append(step)
            continue
        controls = [points[-1], *zip(step[::2], step[1::2])]
        for i in range(1, pieces + 1):
            t, curve = i / pieces, controls
            while len(curve) > 1:  # de Casteljau
                curve = [((1 - t) * a[0] + t * b[0], (1 - t) * a[1] + t * b[1]) for a, b in zip(curve, curve[1:])]
            points.append(curve[0])
    return [(x * unit, y * unit) for x, y in points]


def draw(size, scale=8):
    canvas = size * scale
    unit = canvas / 256
    image = Image.new('RGBA', (canvas, canvas), STAGE)
    pen = ImageDraw.Draw(image)
    for color, steps in SMALL if size < 32 else LARGE:
        pen.polygon(outline(steps, unit), fill=color)
    tile = Image.new('L', (canvas, canvas), 0)
    # Small tiles reach the edge: a margin of half a pixel would only blur it.
    edge = 0 if size < 32 else 8
    ImageDraw.Draw(tile).rounded_rectangle([edge * unit, edge * unit, (256 - edge) * unit - 1, (256 - edge) * unit - 1],
                                           radius=52 * unit, fill=255)
    image.putalpha(ImageChops.multiply(image.getchannel('A'), tile))
    return image.resize((size, size), Image.LANCZOS)


def main():
    output = ROOT / 'packaging' / 'icon'
    output.mkdir(parents=True, exist_ok=True)
    images = [draw(size) for size in SIZES]
    images[-1].save(output / 'velour.ico', sizes=[(s, s) for s in SIZES], append_images=images[:-1])
    images[-1].save(output / 'velour-256.png')
    # Raw 64x64 RGBA for the window icon (include_bytes! in src/main.rs).
    (output / 'velour-64.rgba').write_bytes(draw(64).tobytes())
    print(output / 'velour.ico')


if __name__ == '__main__':
    main()
