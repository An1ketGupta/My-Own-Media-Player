# ADR 0021: Draw the whole window with Direct3D

Date: 2026-12-25. Status: Accepted; local checks passed on one graphics chip. Supersedes
[ADR 0020](0020-direct3d-for-4k.md) and the OpenGL parts of [ADR 0002](0002-opengl-rendering.md). Replaces eframe in
[ADR 0001](0001-native-rust-stack.md); egui stays.

## Context

The [second comparison](../../benchmarks/results/2026-12-24-vlc-comparison-2/README.md) left VLC ahead on memory at 1080p
(195 against 289 MB) and on graphics use (5% against 36% at 1080p and 16% at 4K). Trials found the causes:

- Drawing the window with OpenGL holds memory of its own: 124 MB without any file, against 74 MB after this change.
- The controls and the video shared one picture, so each video frame redrew everything.
- Every decoded frame was copied before it was drawn: about 4 points of graphics use at 1080p and 14 at 4K.
- The decoder reserved 30 frames, 3 MB each at 1080p.

## Decision

1. The window, the controls and the engine use one Direct3D 11 device. There is no OpenGL and no `--opengl`.
   `host.rs` runs the window with winit and egui-winit in place of eframe; `engine/ffi/layers.rs` draws.
2. Windows puts three layers together (DirectComposition): a plain color, the video, and the interface, which has a hole
   where the video shows. A video frame draws only the video layer. The interface is drawn only when it differs from what
   is on the screen, and its layer is given back while nothing but the video shows.
3. H.264 frames are drawn where the decoder put them, without a copy. Decoders work in blocks and add rows that must not
   be seen, 8 at 1080p, so the engine is told to cut them off while drawing (`vd-lavc-o=apply_cropping=0`). A forced aspect
   ratio and crop count these rows. Other codecs, for which this was not exact, are copied once on the graphics chip.
4. The engine waits after opening each file (`on_preloaded`) until the worker has chosen the scaling and the way of
   drawing. If the way differs from the last file, the window's thread starts the engine's drawing again first. After 2 s
   without an answer the file plays with what there is.
5. Videos of more than 1280×720 pixels are scaled with the bilinear filter without the extra steps for shrinking, linear
   light and dithering, as 4K was before and as VLC does by default. Smaller ones keep full quality. The owner accepted
   this for 1080p with the plan for this change.
6. The decoder uses one thread, since the chip does the work, and keeps five spare frames. With two, jumping in videos that
   refer to 16 frames always left the direct way, and with three it sometimes did. Four were enough in every trial.
7. The engine hands over each frame when it is due (`video-timing-offset=0`). Before, it blocked the window's thread for up to
   50 ms, so controls reacted only once per video frame.
8. While the engine catches up after a jump or an opening, a thread of our own waits for the video part of the chip
   (`Flush1`) after every few frames, holding the lock that the decoder needs (`engine/ffi/pace.rs`). The driver sets aside a
   buffer for each frame that waits for the chip, 3 MB at 1080p and 12 MB at 4K, and never gives it back. A jump used to
   add 70 MB at 1080p and 190 MB at 4K for the rest of the session. The thread sleeps during ordinary playback. It has a
   raised priority and does not give up the processor between rounds: the first version did, and when the screen was read
   at the same time the decoder got ahead and memory rose as before in some sessions. This limits the growth but is no
   guarantee, since the decoder can still win the lock.
9. HDR brightness (`hdr-compute-peak=no`) and stored drawing programs (`Shaders`) stay as in ADR 0020.

## Alternatives

- **wgpu, eframe's other backend:** not measured. It offers no layers, so controls and video would still share one picture.
- **The engine's newer renderer (`gpu-next`):** 57 MB more memory and more processor use.
- **The engine's own window inside ours:** no controls over the picture without a second window.
- **Direct drawing for every codec:** squeezed 1080p HEVC by up to 6%.
- **Waiting for the chip after every single call to it:** jumps took 0.35 to 0.55 s in place of 0.09 s.
- **Filters on the graphics chip (`d3d11vpp`) to cut the rows:** more memory and video-unit use.

## Consequences

- One way of drawing instead of two. The project keeps its own event loop and has to follow winit and egui.
- 1080p is a little coarser when the window is smaller than the video.
- Jumps take longer than without the wait: about 0.10 against 0.09 s at 1080p and 0.20 against 0.16 s at 4K, on the screen.
- One processor core is busy during a jump and for 0.3 s after it.
- HEVC, VP9 and AV1 still copy each frame and gain less.
- Windows only, as before in practice. Another system needs its own `layers.rs`; `host.rs` is mostly portable.
- 0.1.0-alpha.2, built but not published, draws 4K without cutting the added rows. That squeezes 4K HEVC and 3840×1608
  H.264 by 0.5 to 0.7%; plain 3840×2160 H.264 is not affected. Its check compared areas and missed this. The check now
  measures where lines appear.

## Verification

The [third comparison](../../benchmarks/results/2026-12-25-vlc-comparison-3/README.md) with VLC measured 131 against 194 MB at 1080p,
150 against 359 MB at 4K, and 4.5% against 5.0% graphics use at 1080p. At 4K graphics use showed no clear difference.

[verify_drawing.py](../../scripts/verify_drawing.py) compares pictures with the same moment decoded by the processor, checks lines
at known heights in five sizes and two codecs, plays eight files of all kinds in one window, adjusts and resizes a 4K
picture, starts a file in a minimized window and closes 30 sessions at different moments
([data](../../verification/drawing-2026-12-25.json)). The feature, effect, subtitle, queue, opening and closing checks passed too.
18 plays with random jumps in videos with 16 reference frames (H.264) and in 10-bit HEVC kept decoding on the chip. After 90 jumps in one
1080p session memory was 165 MB, against 239 MB before the wait. After ten paused jumps it was 153 to 182 MB in nine 1080p
sessions, and 210 to 361 MB in nine 4K sessions, one of them above 304 MB.
A temporary build that twice pretended to lose the graphics device came back both times and played again after the file was
opened again. A screen reader interface lists the same home screen controls as before.
Only Intel graphics were tested.
