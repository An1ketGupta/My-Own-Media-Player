# Velour and VLC on one laptop, after three changes

Date: 2026-12-24. Repeats the [first comparison](../2026-12-24-vlc-comparison/README.md) after faster
[closing](../../../docs/decisions/0018-closing-without-teardown.md), faster
[opening](../../../docs/decisions/0019-faster-opening.md) and [4K drawing](../../../docs/decisions/0020-direct3d-for-4k.md).
Same machine, VLC 3.0.24, files, window size and mains power. It covers these files on this machine only.

**Velour had the better median in five of nine measures, VLC in four. The difference in closing is too small to notice.**

Velour was the packaged 0.1.0-alpha.2 build of commit `f6db2ee`. Both players took turns.

| Measure | Runs each | Velour | VLC | Better |
| --- | --- | --- | --- | --- |
| Start to first picture, 1080p | 10 | 0.37 s (0.35–0.91) | 0.46 s (0.45–0.86) | Velour |
| Close after 1080p playback | 10 | 0.137 s (0.122–0.146) | 0.145 s (0.138–0.159) | Velour, barely |
| Processor chip power, 1080p | 5 | 7.05 W (6.8–7.2) | 7.25 W (7.2–7.5) | Velour, slightly |
| Processor chip power, 4K | 5 | 7.02 W (6.7–7.7) | 7.53 W (7.3–7.9) | Velour |
| Working set, 4K | 7 | 324 MiB (323–350) | 366 MiB (345–366) | Velour |
| Working set, nothing open | 3 | 124 MiB | 37 MiB | VLC |
| Working set, 1080p | 10 | 289 MiB | 195 MiB | VLC |
| Processor use, 4K, whole machine | 5 | 1.09% | 0.90% | VLC |
| Graphics 3D engine, 1080p / 4K | 3 | 36% / 16% | 5% / 5% | VLC |

- The main run read 4K memory three times each: 338–348 MiB for Velour, 338–359 MiB for VLC. The ranges overlap there.
- Opening used a data folder that was kept between runs, as in everyday use. With a new folder each time, five starts took
  0.36–0.43 s. The very first start of a freshly built or copied program took 0.8–1.5 s in several cases.
- Processor use at 1080p was similar: 0.5–0.8% for Velour, 0.5–1.1% for VLC.
- Power is the processor chip only, not the whole laptop, and says nothing exact about battery life.

## Runs left out

Runs were repeated when the rest of the computer was busy (20% or more) or in use. In one of them, with nothing open, the
script could not close Velour and ended it after 10 s. The laptop was in use then. The script cannot find a minimized window,
so it never asks it to close; that is the likely cause, not a proven one. Afterwards 46 closes in different window states,
12 of them with the window minimized or restored, all worked within 0.16 s.

## Files

`compare-as-run.py`, `power-as-run.py` and `closing-memory-as-run.py` are the scripts, kept as a record; they expect local
paths and test files that are not included. `samples.json` holds the readings.
