# Everyday features evidence, 2026-12-22

Checks of the 17 everyday controls added in [ADR 0010](../docs/decisions/0010-everyday-controls.md), on
the development machine (Windows 11 x64) with generated fixtures and isolated data directories.

Reproduce with `python scripts/verify_features.py`, about 40 seconds. It injects input into the release
app, reads confirmed engine values, inspects app-owned captures, and starts real second launches.

| Feature | What was checked | Result |
| --- | --- | --- |
| Jump to time | `0:10` lands on 10.0 s; a typo and a time past the end are explained | Pass |
| Frame step | Two steps move 0.08 s at 25 fps, one back moves 0.04 s; the last frame stays; playing on after a step still finishes the file | Pass |
| A–B loop | Playback stays between the two points; a start alone does not repeat the file | Pass |
| Chapters | Titles and times read from the file; next, previous and the last-chapter message. Disc titles are not supported | Pass |
| Aspect ratio, crop, zoom | Measured in captures: 4:3 aspect keeps the whole picture, a 4:3 crop removes exactly the fixture's side bars, 50% zoom halves the width | Pass |
| Snapshot | Two PNGs of 640 × 360 with different names | Pass |
| Audio delay | Engine reports +0.15 s after three steps; the next file starts at 0 | Pass |
| Output device | A saved device that is missing falls back to the default and is not forgotten | Pass |
| Volume above 100% | Engine reports 150 | Pass |
| Subtitle appearance | 200% yellow Georgia against 100% white; a Windows-1251 file becomes readable Cyrillic | Pass |
| Shuffle | List order unchanged and setting restored after restart; every entry once, wrap and edits in unit tests | Pass |
| Open folder | Natural order with non-media skipped; an empty folder is explained; choosing and cancelling in the Windows folder dialog | Pass |
| One window | A second launch exits and its file opens in the first window; three files at once share the queue; a folder works | Pass |
| Media information | Codec, resolution, frame rate, duration | Pass |
| Always on top | App state changes; Windows reports the window as topmost only while it is on | Pass |
| Editable shortcuts | Reserved keys refused, a used key moves, Esc cancels, change works after restart | Pass |
| Global shortcuts | Unit test: delivery, conflict report and release of a real Windows registration | Pass |

## Other suites on this build

M1 playback, M2 interface, M3 tracks, M4 queue and M5 privacy pass. Two click positions in the M3 script
moved because the Video menu and the subtitle Appearance entry changed the layout. The M5 performance
budgets were not measured again. The ZIP and installer built from commit 06b0e30 pass the M6 package
checks, including silent install, reinstall and uninstall.

## Not covered

Hearing the difference in sound, unplugging a sound device during playback, pressing physical media
keys, switching between real output devices, and dropping a folder from Explorer. The controls were
driven by the test harness, not by hand.
