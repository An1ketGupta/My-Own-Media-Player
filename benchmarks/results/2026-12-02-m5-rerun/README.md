# M5 rerun and media matrix

Date: 2026-12-02. These are local measurements on the same development machine as the
[first M5 baseline](../2026-12-02-m5/README.md). They are not release certification.
[M5 evidence](../../../verification/m5/README.md) explains what they establish.

## Environment and builds

- **Machine:** Windows 11 build 26300, Intel i7-13650HX with 20 logical processors, Intel UHD and
  NVIDIA RTX 4060 Laptop graphics, one 1920×1080 panel at 125%. Balanced power scheme on AC
  power, warm OS file cache.
- **Engine and decoding:** libmpv 0.42.0. Auto decoding used `d3d11va-copy` wherever a hardware
  path was chosen. The per-process GPU counters showed shared GPU memory only and 0 dedicated
  memory, which is consistent with rendering on the integrated adapter.
- **Builds:**
  - `71a8bd9f…`: the pause-confirmation fix only; used for
    [pause-fix-seek-input.json](pause-fix-seek-input.json).
  - `9ee9f005…`: the pause fix plus codec/avsync readings; used for
    [full-suite.json](full-suite.json) and [matrix.json](matrix.json).
  - `f96ad7bd…`: the same code renamed to `hushframe.exe` with an icon/version resource; used for
    [quiet-resources.json](quiet-resources.json).
- **Proxies:** as in the first baseline, open and seek end at the render submission of the first
  new frame, and input feedback ends at the painted UI pass.

## Budgets

| Metric | Budget | Measured (full suite, `9ee9f005…`) | Result |
| --- | --- | --- | --- |
| Launch to ready, 20 runs | p95 ≤ 1.5 s | median 0.305 s, p95 0.350 s, 0 failures | Pass |
| Open to first new frame, 20 runs | p95 ≤ 1.0 s | median 0.383 s, p95 0.499 s | Pass (proxy) |
| Paused seek to new frame, 20 positions | p95 ≤ 750 ms | median 0.117 s, p95 0.133 s | Pass (proxy) |
| Idle working set after 60 s, 3 runs | ≤ 150 MiB | 141 MiB; quiet rerun 102 MiB | Pass |
| Idle CPU | < 1% | 0.0% median interval | Pass |
| 1080p playback working set, 3 × 5 min | ≤ 350 MiB | 328, 324, 321 (median 324); quiet rerun 324, 318, 286 (median 318) | Pass |
| 1080p playback CPU | ≤ 10% | 0.47%; quiet rerun 0.55% | Pass |
| Dropped frames after warm-up | ≤ 0.1% | 909 drops (11.2%) in run 1, 0 in runs 2–3; quiet rerun 0, 0, 0 | Pass on the quiet rerun; see below |
| Pause toggle to engine-confirmed state | p95 ≤ 100 ms | median 39 ms, p95 72 ms (was p95 287 ms) | Pass |
| Volume key to painted feedback | p95 ≤ 100 ms | p95 13 ms | Pass |
| Volume key with a visible 10,000-entry queue | p95 ≤ 100 ms | 2–8 ms across 10 presses | Pass |
| Orderly close, 20 runs | ≤ 2 s | median 0.941 s, p95 0.976 s | Pass |
| 4K playback working set (Auto) | ≤ 900 MiB | HEVC 647 MiB, H.264 606 MiB (30 s window) | Pass; see scope note |
| 4K hardware-assisted CPU | ≤ 20% | 0.79–0.94% | Pass |
| Stable A/V offset | ±80 ms | engine `avsync` estimate ≤ 0.12 ms on every fixture | Engine estimate only |

**Dropped frames in full-suite run 1:** all 903 drops fell in one minute, between the 60 s and
120 s records. Only about 890 of 1,800 frames were submitted in that minute, so rendering stalled
for about 30 s. The cause is not identified. Short development commands and file edits were
running on the same machine at the time, but none can be matched to that minute. The two later runs
and all three quiet reruns had no drops. The first baseline also lost frames in its first run (66
drops). The dropped-frames budget therefore passes on the quiet rerun, but an intermittent render
stall stays an open watch item, to be checked on a second machine.

*Update 2026-12-03:* that run's probe report records two window restores, and it is the only
playback run with any. The desktop had minimized the test window, which is not painted while
minimized, so its frames were dropped until the probe restored it at the next step. See
[M5 evidence](../../../verification/m5/README.md#open). The probe now restores at once and the
benchmark flags such runs.

**Pause latency** improved because an accepted pause command now triggers an immediate engine
sample instead of waiting up to 250 ms for the next periodic one (commit e6af5eb).

**Scope note on 4K memory:** the 4K working-set budget is measured in the default Auto mode.
Software decoding of 4K used 881–918 MiB. That mode is a troubleshooting option, so this is
recorded but not counted against the budget. The 4K runs used a 30 s window rather than the
protocol's 5 minutes.

## Media matrix ([matrix.json](matrix.json))

Fixtures were generated with FFmpeg 9.0 at 40 s each. Each played for a 30 s window after 8 s of
warm-up, in both Software and Auto mode, with an isolated data directory.

| Fixture | Auto decoder | Dropped (S/A) | Working set MiB (S/A) | GPU shared MiB (S/A) | CPU % (S/A) |
| --- | --- | --- | --- | --- | --- |
| H.264 1080p30 / AAC, MP4 | d3d11va-copy | 0 / 0 | 356 / 317 | 150 / 273 | 0.97 / 0.64 |
| H.264 1080p60 / AAC, MP4 | d3d11va-copy | 0 / 0 | 356 / 320 | 150 / 273 | 1.42 / 0.92 |
| HEVC Main 1080p30 / AAC, MKV | d3d11va-copy | 0 / 0 | 348 / 357 | 150 / 319 | 1.10 / 0.53 |
| HEVC Main 10 1080p30 / Opus, MKV | d3d11va-copy | 0 / 0 | 434 / 556 | 159 / 412 | 1.12 / 0.82 |
| VP9 1080p30 / Opus, WebM | d3d11va-copy | 0 / 0 | 307 / 293 | 150 / 241 | 0.98 / 0.53 |
| AV1 1080p30 / Opus, MKV | d3d11va-copy | 0 / 0 | 315 / 299 | 150 / 232 | 1.37 / 0.58 |
| H.264 720p25 / PCM, MOV | d3d11va-copy | 0 / 0 | 260 / 251 | 117 / 184 | 0.80 / 0.45 |
| H.264 720p24 / AC-3, MPEG-TS | d3d11va-copy | 0 / 0 | 260 / 252 | 117 / 184 | 1.12 / 0.41 |
| MPEG-2 576p25 / MP2, MPEG-PS | no (software) | 0 / 0 | 187 / 187 | 101 / 101 | 0.54 / 0.56 |
| MPEG-4 Part 2 480p30 / MP3, AVI | no (software) | 0 / 0 | 199 / 199 | 97 / 97 | 0.63 / 0.51 |
| HEVC Main 2160p30 / AAC, MKV | d3d11va-copy | 0 / 0 | 918 / 647 | 358 / 751 | 2.45 / 0.79 |
| H.264 2160p30 / AAC, MP4 | d3d11va-copy | 0 / 0 | 881 / 606 | 358 / 713 | 1.31 / 0.94 |
| H.264 1080p + dense SRT | d3d11va-copy | 0 / 0 | 363 / 328 | 150 / 276 | 0.99 / 0.67 |
| H.264 1080p + styled, moving ASS | d3d11va-copy | 0 / 0 | 377 / 338 | 152 / 275 | 1.06 / 0.65 |

S = Software, A = Auto.

The MP3, FLAC, WAV, M4A/AAC, Ogg/Vorbis and Opus audio files each opened and played in Auto mode
with a working set of about 156 MiB.

Shared GPU memory on an integrated adapter is system memory. Part of it may also appear in the
process working set, so the two columns overlap and must not be added together.

The extended 10-bit HEVC fixture in Auto mode exceeds the 1080p budget (556 MiB). That budget is
defined for the baseline 8-bit H.264 fixture, so this is recorded as an extended-format result.

## Not measured

- Cold-cache launch.
- Battery power.
- Screen-capture confirmation of first-frame timing.
- An observed (rather than engine-estimated) A/V offset.
- AMD or NVIDIA rendering paths.
- A second machine.
- A VLC comparison.
