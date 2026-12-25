# ADR 0022: Input before video frames

Date: 2026-12-25. Status: Accepted; local checks passed on one graphics chip and a 60 Hz display. Adds to
[ADR 0021](0021-one-direct3d-window.md).

## Context

The owner had to click the volume control three or four times before it reacted. It was reproduced with real mouse
clicks in the published 0.1.0-alpha.3. There were two causes:

- **The window's thread waited for the display.** Handing Windows a picture while the last one is still waiting blocks the
  caller until the display took it. In a video with as many frames per second as the display shows, that was about 16 ms
  for each frame, 91% of the thread's time. Windows also delivers messages between threads, such as "a new frame is
  ready", before mouse and keyboard input. So clicks waited until there was a gap, and the interface was drawn about six
  times per second.
- **Sliders ignored quick taps.** A slider only moves while the button is down. When press and release reached it in the
  same pass, it saw neither. The seek bar had a remedy of its own, the volume bar had none. Slow passes made this
  frequent.

The checks missed both. Every test video had 30 frames per second, which leaves the thread half of its time, and the
interface probe hands its events straight to the interface instead of sending them through Windows.

## Decision

1. The video and interface layers use swap chains that signal when they can take a picture
   (`DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT`, one waiting picture). The thread asks before it draws. If the answer
   is no, a thread of Windows' own waits and sends a message (`engine/ffi/turn.rs`). After 100 ms it draws anyway.
2. The engine keeps a frame that waits for the display. It would drop one only after 200 ms.
3. When input waits, it goes before a video frame, for at most 8 ms.
4. A window that is kept busy by messages draws its interface after 30 ms at the latest, not 100 ms.
5. A press and its release, and whatever follows a release, get separate passes of the interface. This holds for every
   control, so the seek bar's own remedy is gone.
6. `scripts/verify_input.py` clicks with the real mouse during a video with 60 frames per second and reads the answers from the
   screen.

## Alternatives

- **Drawing the video on a thread of its own:** the interface and the engine share one drawing context, which would need a
  lock. The interface would then wait for that instead.
- **More waiting pictures:** delays what every click shows and still blocks once they are used up.
- **Only input first, without asking the display:** each frame would still block for up to one refresh.

## Consequences

- The thread has no known wait for the display in ordinary use. A picture at a new window size is still drawn at once and
  may wait.
- Each of the two layers can have one wait registered with Windows.
- The new check needs the mouse for about 40 s, so it cannot run while someone uses the computer.

## Verification

Clicks during a 1080p video with 60 frames per second, from the release of the button to the change on the screen
([data](../../verification/input-2026-12-25.json)). Reading the screen takes 17 ms of each time.

| | 0.1.0-alpha.3 | This change |
| --- | --- | --- |
| Clicks without any answer within 1.5 s | 30 of 49 | 0 of 49 |
| Play button, slowest | 1164 ms, most got no answer | 38 ms |
| Volume button, until its bar has faded in, slowest | no answer | 135 ms |
| Volume bar, slowest | 24 ms, 5 of 16 got no answer | 25 ms |
| Frames dropped in 7 s | 1 | 0 |

The published version varied between runs: it lost from a third to almost two thirds of the clicks in three runs. An answer that came later
than 1.5 s can count for the next click there, so its numbers are only rough.

Not tested: displays above 60 Hz, other graphics chips, and a physical touchpad; quick taps were made by sending press and
release together.
