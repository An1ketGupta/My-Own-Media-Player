# Velour and VLC on one laptop, after drawing with Direct3D

Date: 2026-12-25. Repeats the [second comparison](../2026-12-24-vlc-comparison-2/README.md) after the
[new drawing](../../../docs/decisions/0021-one-direct3d-window.md). Same machine (i7-13650HX, Intel UHD graphics), VLC 3.0.24 (32-bit),
files, window size and mains power. It covers two H.264 files, 1080p and 4K, on this machine only.

Velour was the packaged 0.1.0-alpha.3 build of commit `9a7a880`. Both players took turns. Values are medians, with the
range in brackets.

| Measure | Runs each | Velour | VLC | Better |
| --- | --- | --- | --- | --- |
| Working set, 1080p | 10 | 131 MiB (130–148) | 194 MiB (189–196) | Velour |
| Working set, 4K | 7 | 150 MiB (142–162) | 359 MiB (344–366) | Velour |
| Working set, 1080p, after ten paused jumps | 5 | 174 MiB (155–192) | 201 MiB (200–204) | Velour |
| Working set, 4K, after ten paused jumps | 5 | 211 MiB (203–261) | 348 MiB (348–349) | Velour, usually (see below) |
| Processor chip power, 1080p | 5 | 5.6 W (5.5–5.8) | 7.3 W (7.1–7.5) | Velour |
| Processor chip power, 4K | 5 | 6.0 W (5.9–7.6) | 7.6 W (7.3–8.4) | Velour |
| Close after 1080p playback | 10 | 0.07 s (0.06–0.08) | 0.16 s (0.14–0.17) | Velour |
| Close after 4K playback | 7 | 0.09 s (0.08–0.09) | 0.19 s (0.18–0.20) | Velour |
| Start to first picture, 1080p | 10 | 0.41 s (0.30–0.74) | 0.46 s (0.44–0.82) | Velour, usually |
| Graphics 3D engine, 1080p | 4 | 4.5% (4.5–4.7) | 5.0% (4.7–5.2) | Velour, slightly |
| Graphics 3D engine, 4K | 4 | 4.8% (4.6–5.3) | 5.0% (4.9–5.0) | Neither |
| Processor use, 1080p and 4K, whole machine | 3 | 0.6–0.7% | 0.4–0.9% | Neither |
| Jump until the picture changes, 1080p | 5 | 0.09 s | 0.07 s | VLC |
| Jump until the picture changes, 4K | 5 | 0.18 s | 0.13 s | VLC |
| Working set, nothing open | 3 | 75 MiB | 36 MiB | VLC |

- **Memory after jumps** is lower because Velour now holds the decoder back
  ([decision 8](../../../docs/decisions/0021-one-direct3d-window.md#decision)). This is not guaranteed: in nine earlier sessions
  with the same program code, one reached 361 MiB at 4K, more than VLC. The highest of 14 such 1080p sessions was 192 MiB.
  Three jumps during playback gave 152–165 against 212–216 MiB at 1080p and 176–191 against 396–419 MiB at 4K.
- **Graphics use** at 4K changed sides between runs: 5.2% against 4.8% for VLC the night before. At 1080p Velour's median was
  the lower one each time, but the ranges touched in two of the runs. The percentage also depends on how fast the chip runs.
- **Starting:** four of ten Velour starts and two of ten VLC starts took 0.48 s or longer. The first start of a new build took 1.2 s.
- **One power reading of Velour at 4K**, 7.6 W, was taken while the rest of the computer was busier (11% against 2–3%).
- Power is the processor chip only, not the whole laptop, and says nothing exact about battery life.
- HEVC, VP9 and AV1 were not compared. Velour copies each of their frames once, so its lead there will be smaller, if any.
- The jump times come from reading the screen repeatedly, which itself takes time; compare the two players, not the values
  with other tests.

## Runs left out

The start runs were repeated when the rest of the computer was busy (20% or more) or in use; `samples.json` keeps them, marked
as not valid. The first start of each player in the kept data folder is a warm-up and is not counted.

## Files

The `-as-run.py` files are the scripts, kept as a record; they expect local paths and test files that are not included.
In the jump script the label `off` means Velour as built. `samples.json` holds the readings.
