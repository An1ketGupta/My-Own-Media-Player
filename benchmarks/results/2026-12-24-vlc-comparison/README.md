# Velour and VLC on one laptop

Date: 2026-12-24. A local comparison following [the protocol](../../../docs/performance.md#vlc-comparison). It covers these
files on this machine only. **VLC used less memory and much less 3D graphics time, and showed the first picture sooner.**

## Setup

- **Machine:** Windows 11 build 26300, Intel i7-13650HX (20 logical processors), Intel UHD and NVIDIA RTX 4060 Laptop
  graphics, one 1920×1080 60 Hz panel, on AC power.
- **Velour:** 0.1.0-alpha.2 candidate, commit `880d26c`, 64-bit, from the ZIP, new data folder, default settings, volume 0.
- **VLC:** 3.0.24, from the 32-bit program folder, default settings (`--ignore-config`), first-run, update and recent-file
  prompts off, volume 0.
- **Files:** H.264 at 30 frames a second, 1920×1080 and 3840×2160. Neither is included here.
- **Window:** 1375×875 pixels for both, kept on top. The visible picture can differ slightly, because the interfaces differ.
- **Decoding:** left at each player's default. The video-decode part of the graphics chip was active in both.

## Results

Medians of valid runs. Memory, processor and graphics use were sampled during steady playback.

| Measure | Runs each | Velour | VLC |
| --- | --- | --- | --- |
| Start to window | 10 | 0.18 s | 0.21 s |
| Start to picture, 1080p | 10 | 0.86 s (0.67–1.24) | 0.51 s (0.49–0.76) |
| Close after steady 1080p playback | 3 | 0.43 s | 0.16 s |
| Working set, nothing open | 3 | 123 MiB | 37 MiB |
| Working set, 1080p | 3 | 281 MiB | 195 MiB |
| Working set, 4K | 2 | 485 MiB | 356 MiB |
| Private memory, 1080p | 3 | 240 MiB | 189 MiB |
| Processor, 1080p, whole machine | 3 | 0.8% | 0.8% |
| Processor, 4K, whole machine | 2 | 1.1% | 0.6% |
| Graphics 3D engine, 1080p | 3 | 36% (26–36) | 5% |
| Graphics 3D engine, 4K | 2 | 56% | 5% |
| Graphics video-decode engine, 1080p | 3 | 6.5% | 6.3% |
| Graphics video-decode engine, 4K | 2 | 11% | 15% |
| Shared graphics memory, 1080p | 3 | 269 MiB | 232 MiB |
| Shared graphics memory, 4K | 2 | 665 MiB | 702 MiB |

## Reading it

- Velour copies decoded frames through main memory and draws them with OpenGL inside its own interface. That is a possible
  reason for the 3D use, not a measured one. Scaling quality also differs between the players and was not compared.
- The 3D figure is a share of time at whatever clock speed the chip chose. It is not a measure of power or battery life.
- Not measured: seeking, dropped frames, energy, other formats, subtitles, or a second machine.

## Method

[The script as run](compare-as-run.py) measured both from outside in the same way, alternating the order. It used local
file locations and is kept as a record, not as a maintained tool. A run counts only if nobody touched the laptop, no
meeting was open, and total processor load stayed under 20%. 8 of 46 runs failed that and were repeated; they remain
in [the samples](samples.json) with `valid: false`. The first start of each player was a warm-up and is left out of the medians.
