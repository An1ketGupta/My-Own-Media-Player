# Capsule interface evidence, 2026-12-23

Checks of the interface in [ADR 0016](../docs/decisions/0016-capsule-interface.md) on the development machine
(Windows 11 x64, 125% display scale), with generated media and isolated data directories. Input is injected into
the app by its developer script unless stated otherwise.

## Check suites

Release build of commit d04c911, SHA-256 `f2aa11744b1f21680b8e35816007e089a55c96a76da925340acff6f61a49756c`.

| Check | Result |
| --- | --- |
| Formatting, Clippy with warnings denied, 142 unit tests | Pass |
| `verify_m1.py` playback | Pass |
| `verify_m2.py` interface, with at most 3 repaints in 3 idle seconds | Pass |
| `verify_m3.py` tracks and subtitles | Pass |
| `verify_m4.py` queue and saved data | Pass |
| `verify_features.py` everyday controls | Pass |
| `verify_effects.py` sound, color and bookmarks | Pass |
| `verify_extras.py` mini view, tray, visuals, online lookups, languages | Pass, run on its own |
| `verify_m5_privacy.py` | Pass |

Two scripts were adapted to the new layout: `verify_m3.py` opens the Subtitles menu by keyboard and clicks the new
tracks button, and `verify_features.py` works out the width of a 4:3 picture from the new picture area.

On an earlier build, an extras run failed three checks (screen-on, saved language, subtitle search) while a compiler
and other suites used the computer. All ten passed when run alone, on that build's successor and on this one.

## Defect found

After Stop, nothing asked for another frame, so the window kept the last picture until the next input. The playback
code involved is older than this interface. Fixed in d04c911; `verify_features.py` now checks that the home screen
is drawn, and the same check failed on a build without the fix.

## Performance

`benchmark_m5.py` on the same build, with fewer and shorter runs than the [budgets](../docs/performance.md) ask for:
10 launches and seeks instead of 20, and one resource run of 20 s idle and 60 s playback instead of three of 60 s and
5 min. It is a check for regressions, not a new release measurement.

| Measure | Result | Budget |
| --- | --- | --- |
| Launch, p95 | 0.35 s | 1.5 s |
| Open to first frame, p95 | 0.58 s | 1.0 s |
| Seek, p95 | 0.115 s | 0.75 s |
| Close, slowest | 0.48 s | 2 s |
| Pause and volume feedback, p95 | 68 ms and 10 ms | 100 ms |
| Idle memory and CPU | 126 MiB, 0.0% | 150 MiB, 1% |
| 1080p memory and CPU | 284 MiB, 0.4% | 350 MiB, 10% |
| 1080p dropped frames | 0 of 1800 | 0.1% |

The idle run has no recent files, so pictures on the home screen are not part of that number. 4K was not measured again.

## Layout, looked at in app captures

Home was captured again on the build above. The other captures are from builds made while this interface was finished.

| Screen | Sizes and states |
| --- | --- |
| Home | Empty, with recent files, 1100 x 700 and 640 x 400; English, German, Spanish, French and Hindi |
| Video | 1100 x 700, 640 x 400, fullscreen, with the queue beside and over it, menus and volume open |
| Music | With cover, with the queue, 640 x 400, maximized, mini view |
| Settings and a file that cannot be opened | 1100 x 700 |
| Interface scale | 150% and 200% through the app's own zoom |

The controls fit at 640 x 400 in all five languages.

Pressing Tab goes through the controls in reading order, then the bars at the top; the picture and the bars'
backgrounds do not take the focus.

## Window without a Windows frame

Resize and double-click were checked with mouse messages posted to the test window, on a quicker build of the same
interface.

| Check | Result |
| --- | --- |
| Resize from the right edge, the top edge and the bottom right corner | Pass: Windows enters its own resize loop |
| Double-click on the top strip | Pass: maximizes |
| Drag on the top strip and on the picture | The app asks Windows to move the window, and does not for a drag on the controls. The move itself was **not** seen. A move request posted straight to the window did not start one either, so this kind of check cannot show it; it needs a real mouse |
| Maximize, restore | Pass: the earlier size comes back |
| Window styles that snapping depends on | Present; snapping itself was not tried |

## Thumbnails

Five copies of a ten-minute film that Windows had not seen before got their pictures one after another, about one
second each; a card shows a symbol until then. Covers of MP3 files are shown too. Unit tests cover a missing file
and that files on other computers are not asked for.

## Not covered

- Moving, snapping and resizing with a real mouse or touch, and more than one monitor.
- Narrator with the new controls. Names are set for all of them, but were not listened to.
- Windows at 200% display scale.
