# Desktop-controlled pre-launch run, 2026-12-22

End-to-end run of the release build on the development machine, driven with OS-level mouse and
keyboard input, using generated fixtures and isolated data directories. It follows the
[2026-12-02 run](manual-run-2026-12-02.md).

## Desktop results (commit 06820ff)

| Area | Result |
| --- | --- |
| Opening | Pass: file dialog with several files, launch arguments, Unicode names; missing, broken and URL paths give a recoverable error; missing playback components show Retry. |
| Playback | Pass: play, pause, seek keys and drag, volume, mute, 2× speed, fullscreen, controls auto-hide, replay, resume. |
| Tracks | Pass: audio and subtitle choices show as selected, sidecar SRT loads, subtitle delay. |
| Queue | Pass: reorder by drag, repeat modes, broken files skipped, playlist saved and loaded. |
| Closing | Pass: playing or empty, normal or minimized; exit code 0 within 0.85 s. |

## Defects found

| Defect | Status |
| --- | --- |
| Text copied in other apps could not be pasted: the interface library's clipboard feature was off | Fixed; pasting from another process passes in the [later desktop run](everyday-features.md#desktop-run) |
| A finished video showed the audio screen instead of its last frame | Fixed; checked by the M4 suite and an app capture |
| The queue's "couldn't play" text was cut off | Fixed with a leading warning mark; checked in app captures of the docked and floating panel |
| "1 items" wording; Open path does not focus its field; the floating Queue title appears twice; a URL gives a queue message that does not say URLs are unsupported | Fixed; the second and fourth are checked by `scripts/verify_features.py`, the first and third in an app capture |

While fixing the finished screen, the new M4 check caught a file that opens but decodes nothing being
reported as finished. That is also fixed and checked.

## Native suites

| Suite | Commit 06820ff | With the fixes |
| --- | --- | --- |
| M1 playback | Pass | Pass |
| M2 interface | Failed once at the file-picker step: the first file did not open and the second dialog was not seen; cause unknown | Pass |
| M3 tracks | Pass | Pass |
| M4 queue, with new end-of-video checks in the second column | Pass | Pass |
| M5 privacy | Pass | Pass |
| M6 package, including silent install, reinstall and uninstall | Pass | Not run; the package predates the fixes |

## Not covered

Explorer drag-and-drop, listening to the sound, Narrator speech, 200% and multi-monitor scaling, a
clean Windows machine, and the interactive installer pages. The build is unsigned.
