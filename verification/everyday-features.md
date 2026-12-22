# Everyday features evidence, 2026-12-22

Checks of the 17 everyday controls added in [ADR 0010](../docs/decisions/0010-everyday-controls.md), on
the development machine (Windows 11 x64) with generated fixtures and isolated data directories.

Reproduce with `python scripts/verify_features.py`, about a minute. It injects input into the release
app, reads confirmed engine values, inspects app-owned captures, and starts real second launches.

| Feature | What was checked | Result |
| --- | --- | --- |
| Jump to time | `0:10` lands on 10.0 s; a typo and a time past the end are explained | Pass |
| Frame step | Two steps move 0.08 s at 25 fps, one back moves 0.04 s; the last frame stays; play pressed 0.02 s after a step while paused, or 0.1 s after one while playing, resumes and still finishes the file | Pass |
| A–B loop | Playback stays between the two points; a start alone does not repeat the file | Pass |
| Chapters | Titles and times read from the file; next, previous and the last-chapter message. Disc titles are not supported | Pass |
| Aspect ratio, crop, zoom | Measured in captures: 4:3 aspect keeps the whole picture, a 4:3 crop removes exactly the fixture's side bars, 50% zoom halves the width | Pass |
| Snapshot | Two PNGs of 640 × 360 with different names | Pass |
| Audio delay | Engine reports +0.15 s after three steps; the next file starts at 0 | Pass |
| Output device | A saved device that is missing falls back to the default and is not forgotten | Pass |
| Volume above 100% | Engine reports 150 | Pass |
| Subtitle appearance | 200% yellow Georgia against 100% white; a Windows-1251 file reads as Cyrillic when detected or chosen, and is garbled by a wrong choice | Pass |
| Shuffle | List order unchanged and setting restored after restart; every entry once, wrap and edits in unit tests | Pass |
| Open folder | Natural order with non-media skipped; an empty folder is explained; choosing and cancelling in the Windows folder dialog | Pass |
| One window | A second launch exits and its file opens in the first window; three files at once share the queue; a folder works | Pass |
| Media information | Codec, resolution, frame rate, duration | Pass |
| Always on top | App state changes; Windows reports the window as topmost only while it is on | Pass |
| Editable shortcuts | Reserved keys refused, a used key moves, Esc cancels, change works after restart | Pass |
| Global shortcuts | Unit test: delivery, conflict report and release of a real Windows registration | Pass |

## Small fixes checked by the same script

| Fix | What was checked | Result |
| --- | --- | --- |
| Open path | Typing works without a click, replaces the old path, and a quoted path opens | Pass |
| Web addresses | Open path and a real second launch explain that they are not supported; the queue is unchanged | Pass |
| Queue panel | One title and "1 item" in an app capture at 800 × 600 | Pass |

While adding these, three runs missed their scripted times, probably because files loaded slowly. Loading took
0.25 to 1.7 seconds in both the previous and the new build. The script now opens at most three windows
at a time and allows three more seconds after opening a file.

## Desktop run

The release build driven with real mouse and keyboard input. No defects were found.

| Area | Result |
| --- | --- |
| Paste | A path put on the clipboard by another process pastes into Open path with Ctrl+V and opens |
| Picture and position | Aspect ratio, crop, zoom, jump, frame step and snapshot by key; settings return to normal for the next file |
| Folder dialog | Opens at the last folder; Select Folder queues the episodes in natural order |
| Always on top | Stays above Notepad while Notepad has focus |
| Global shortcut | Ctrl+Alt+P recorded in the panel plays and pauses with Notepad in front; Windows accepted the media keys without a conflict |
| Second launch | Exits in 0.19 s and its file plays in the open window. Launched from a background shell, so it did not take focus; not tried from Explorer |
| Output device | The speakers can be chosen by name, sound continues and the choice is saved |

Sound was recorded with WASAPI loopback, using a file that beeps once a second. This shows what was
sent to the speakers; nobody listened.

| Change | Measured |
| --- | --- |
| Volume 100% to 150% | Beep level (RMS) 0.139 to 0.431, 3.1 times stronger, peak 0.70 |
| Audio delay +0.5 s | The sound is not interrupted; the picture moves 0.50 s ahead of it |
| Mute | No further beeps |

## Other suites on this build

M1 playback, M2 interface, M3 tracks, M4 queue and M5 privacy pass. Two click positions in the M3 script
moved because the Video menu and the subtitle Appearance entry changed the layout. The M5 performance
budgets were not measured again. The ZIP and installer built from commit 1ea491c pass the M6 package
checks, including silent install, reinstall and uninstall.

## Not covered

Listening by ear, unplugging a sound device during playback, pressing physical media keys, switching
between two output devices (this machine has one), dropping a folder from Explorer, and opening a file
from Explorer into the open window.

## Playlist paths, last-frame stepping and layout fixes (2026-12-22)

Run on the release build of this change, on the development machine:

| Check | Result |
| --- | --- |
| Playlist naming `\\localhost\C$\…` files, dropped and imported | Skipped with a message; the local entry plays. The same playlist opened from that share plays |
| Playlists disguised as media (M3U, HLS, ffconcat, EDL, CUE) pointing at the same share | Refused by the engine |
| Stepping past the last frame, four sessions at 0.3 to 0.61 s between steps | Before: one session of four ended the video (73 of its 83 records). After: 242 steps, all paused on the last frame |
| Failed-file buttons and the Spanish queue, 640×420 and larger | Centered; "Ordenar" stays on one line |
| M2, M3, M4, M5 privacy, everyday controls, extras, effects | Pass. The first privacy run was cut short when its window was closed early; the repeat passed |
