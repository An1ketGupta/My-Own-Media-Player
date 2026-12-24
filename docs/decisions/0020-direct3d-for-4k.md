# ADR 0020: Draw 4K with Direct3D

Date: 2026-12-24. Status: Superseded by [ADR 0021](0021-one-direct3d-window.md) on 2026-12-25. Added a second way of drawing to
[ADR 0002](0002-opengl-rendering.md), which stays in use for every smaller video.

## Context

With OpenGL, each decoded frame is copied from the graphics chip to main memory and back. In 4K this cost memory and
power: about 480 MiB and 9.4 W for the processor chip on the reference machine, against 360 MiB and 7.7 W for VLC. The
window itself is drawn with OpenGL, and the engine cannot share decoded frames with OpenGL without also waking the second
graphics chip of a laptop (see [playback](../playback.md#errors-buffering-and-devices)).

## Decision

1. A file whose video has more than 2560×1600 pixels is drawn by the engine with Direct3D 11. Decoded frames stay on the
   graphics chip. The finished picture is a texture that the window's OpenGL uses through `WGL_NV_DX_interop`, which
   Intel, AMD and NVIDIA drivers offer.
2. The choice is made for each file. The engine reports an opened file before it chooses a track (`on_preloaded`) and
   waits. The worker asks the UI thread for the other method, and the UI thread replaces the render context when it next
   paints. No video is attached at that moment. A window that does not paint within 0.5 s keeps the method it has.
3. Setting up Direct3D includes one complete pass through the shared texture. If any step fails, OpenGL draws the file and
   Direct3D is not tried again in that session. If the driver takes the shared texture away during playback, a message
   asks to open the video again, which then uses OpenGL. `--opengl` turns Direct3D off.
4. With Direct3D, scaling uses the bilinear filter without the extra steps for shrinking, linear light and dithering. The
   owner accepted slightly rougher fine detail in 4K for lower power. All other videos keep full quality.
5. The engine does not measure the brightest point of each HDR frame (`hdr-compute-peak=no`). With Direct3D that made HDR
   much too dark. HDR uses the brightness stated in the file.
6. Compiled drawing programs are kept in `Shaders` beside the database, so only the first start compiles them.

## Alternatives

- **Direct3D for every video:** at 1080p with full-quality scaling it took more power than OpenGL (7.8 against 6.9 W). With
  simple scaling it took about as much as OpenGL, but fine detail was visibly rougher.
- **Draw the whole window with Direct3D:** needs another interface backend, against [ADR 0001](0001-native-rust-stack.md).
- **Simple scaling with OpenGL:** saves graphics time but keeps the copies through main memory.

## Consequences

- There are two drawing paths to keep working. Both are compared picture by picture.
- Switching between a 4K and a smaller file replaces the render context and shows black for a moment longer.
- Effects that need frames in main memory, such as crop and rotation, copy them there in 4K as well.

## Verification

[verify_drawing.py](../../scripts/verify_drawing.py) compares both methods for 8-bit, 10-bit, 4K and HDR files, plays eight
files of both kinds in one window, adjusts and resizes a 4K picture, starts 4K in a minimized window and closes 30 sessions
at different moments. All passed on 2026-12-24 ([data](../../verification/drawing-2026-12-24.json)). Below 4K the pictures
are identical. In 4K no area differs as a whole; only fine detail does. A temporary build in which the sharing always
failed played the same files with OpenGL, and one that lost the shared texture during playback recovered when the file
was opened again. 40 ordinary closes during 4K playback all ended, the slowest after 0.28 s.

Medians of five runs each, taking turns with VLC 3.0.24 on mains power, in a 1375×875 window:

| Steady playback | Velour | VLC |
| --- | --- | --- |
| Processor chip power, 4K | 7.0 W | 7.6 W |
| Processor chip power, 1080p | 6.8 W | 7.4 W |
| Working set, 4K | 318 MiB | 359 MiB |
| Processor use, 4K, whole machine | 1.2% | 0.9% |

First picture after 0.38 s (VLC 0.44 s) at 1080p, eight runs, and 0.42 s (0.47 s) at 4K, four runs. One laptop with Intel
graphics was tested; other graphics chips were not.
