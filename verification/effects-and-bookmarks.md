# Effects and bookmarks evidence, 2026-12-22

Checks of [ADR 0014](../docs/decisions/0014-effects-and-bookmarks.md) on the development machine (Windows 11
x64) with generated fixtures and isolated data directories.

Reproduce with `python scripts/verify_effects.py`, about a minute. It drives the release app and reads values
back from the engine. Picture results are measured in app captures. For sound, the exact filter text the app
sent is played through the same engine library into a file and measured; the fixture has 200 Hz on the left
and 1000 Hz on the right, ten times quieter in its first part.

| Feature | What was checked | Result |
| --- | --- | --- |
| Equalizer | Two bands at -12 dB cut 200 Hz from 0.50 to 0.12 and 1000 Hz to 0.46; settings return after a restart | Pass |
| Even out volume | Quiet part rises from 0.10 to 0.42 of the loud part | Pass |
| Compressor (Strong) | Quiet part rises from 0.10 to 0.82 of the loud part | Pass |
| Stereo mode | Swap, left, right and mono put each tone on the expected side at the expected level | Pass |
| Space effects | Headphones mixes each side into the other; Wide adds the other side in reverse; Room changes and lengthens the sound | Pass |
| Pitch | +5 semitones moves 200 Hz to 267 Hz and 1000 Hz to 1335 Hz; length stays 20.0 s | Pass |
| No distortion | No effect in the test reaches full scale | Pass |
| Rotation and flips | Four-color picture lands in the expected corners for 90°, 180°, both flips and a flip with a turn; also for a video with its own phone rotation | Pass |
| Colors | Brightness, contrast, saturation, hue and gamma each change a known color as expected; the next file is normal | Pass |
| Sharpen, reduce noise | Pixel-to-pixel detail rises from 3.8 to 5.7, or falls to 2.0 | Pass |
| Smooth color bands | The engine reports it on; the visible effect was not measured | Partial |
| Deinterlacing | Interlaced file shows 50 pictures per second on Automatic and On, 25 on Off; a progressive file stays at 25 | Pass |
| Passthrough refused | This machine's device refuses encoded sound: an audio file and a video both continue decoded, with effects and a message | Pass |
| Passthrough with visuals | A surround file with passthrough set and a visual on plays decoded with effects, and keeps playing when the visual is switched off. Before the fix it was silent and then failed | Pass |
| Passthrough accepted | Needs a receiver | Not tested |
| Bookmarks | Add, same position twice, rename, refused empty name, delete, order, kept after clearing history and restarting | Pass |

Unit tests cover filter text limits, preset headroom, preferences, the version 1 database upgrade and the
200-bookmark limit.

## Renderer finding

Changing two color values together sometimes left a paused picture at the older second value: 4 of 72 changes
before the fix described in the ADR. After it, all 90 paused and all 42 playing changes captured were correct.

## Regression runs

The M1 to M4, everyday-control and extras scripts pass on the merged build. The M5 media matrix (34 runs,
including 4K) finished without errors or dropped frames with automatic deinterlacing on; it ran before the
online lookup and language changes were merged. The tray and idle-repaint checks each failed once while other
test windows were open and passed when run alone.

The effects script failed once because it read engine values one second old: the media information panel did
not retry when the player was busy. The panel now retries at once, and the script passed three times in a row.
The sound panel was also viewed in German and Hindi; no text is cut off.

## Not covered

Listening tests, a surround receiver, real broadcast or DVD recordings, spoken slider names in Narrator, and
decoders that keep frames on the graphics card.
