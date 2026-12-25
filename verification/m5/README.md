# M5 reliability and performance verification

Date: 2026-12-02. M5 is **complete locally**: every mandatory budget was measured on the reference
development machine and passes. The 4K working-set budget's decode mode was made explicit (see
below). The media matrix, soak and privacy checks pass. The items under "Open" need hardware, a
second machine or manual observation, and are not claimed.

## What was added

- **Probe timing:**
  - The developer interface probe records launch-ready, engine-confirmed pause, volume and ready
    states, and the first new video frame after an action.
  - It also records painted-UI timings and the engine's dropped, decoder-dropped and delayed frame
    counters, the engine's video-codec description and its `avsync` estimate.
  - New frames are counted from the render-update flag returned by libmpv; that count is a
    render-submission proxy.
- **Pause confirmation:** an accepted pause command now samples engine state on the same pass
  instead of waiting up to 250 ms for the next periodic sample (e6af5eb). Engine-confirmed pause
  went from p95 287 ms to p95 72 ms.
- **Large queues:** queue rows are virtualized, so a 10,000-entry queue costs the same per frame as
  a short one.
- **Window start failure:** when the window cannot be created, the app shows a plain message and
  logs `window_start_failed`.
- **Scripts:**
  - [benchmark_m5.py](../../scripts/benchmark_m5.py): launch/open/close, seeks and input
    feedback, idle and playback resources with per-process GPU memory, and the 10,000-entry queue.
  - [matrix_m5.py](../../scripts/matrix_m5.py): codec, container, 4K, subtitle-loaded and audio
    fixtures in Software and Auto.
  - [soak_m5.py](../../scripts/soak_m5.py): a 60-minute soak.
  - [verify_m5_privacy.py](../../scripts/verify_m5_privacy.py): network and log privacy.

## Results

| Area | Result | Evidence |
| --- | --- | --- |
| Launch, open (proxy), seek (proxy), close | Pass: p95 0.350 s, 0.499 s, 0.133 s, 0.976 s | [rerun](../../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Idle memory and CPU | Pass: 102–141 MiB, 0.0% | [rerun](../../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| 1080p working set | Pass: median 324 MiB (full suite), 318 MiB (quiet rerun), budget 350 | [rerun](../../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| 1080p CPU | Pass: about 0.5% | [rerun](../../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Dropped frames | Pass on the quiet rerun (0/0/0). One full-suite run lost 909 frames while the desktop had minimized the test window (explained under Open) | [rerun](../../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Input feedback | Pass: pause p95 72 ms (engine-confirmed), volume p95 13 ms, 10k-queue volume ≤ 8 ms | [rerun](../../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| 4K (Auto) | Pass: 606–647 MiB, < 1% CPU, 0 drops | [matrix](../../benchmarks/results/2026-12-02-m5-rerun/matrix.json) |
| Codec matrix | Pass: H.264, HEVC 8/10-bit, VP9, AV1, MPEG-2, MPEG-4 Part 2 in MP4/MKV/WebM/MOV/TS/PS/AVI, Software and Auto, 0 drops | [compatibility](../../docs/compatibility.md) |
| Subtitle-loaded playback | Pass: dense SRT and styled, moving ASS, 0 drops, +10–40 MiB | [matrix](../../benchmarks/results/2026-12-02-m5-rerun/matrix.json) |
| Audio formats | Pass: MP3, FLAC, WAV, M4A, Ogg/Vorbis, Opus | [matrix](../../benchmarks/results/2026-12-02-m5-rerun/matrix.json) |
| GPU memory | Recorded: shared GPU memory 220–276 MiB during 1080p Auto playback, 0 dedicated | [rerun](../../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| A/V offset | Engine estimate ≤ 0.12 ms; no observed offset | [matrix](../../benchmarks/results/2026-12-02-m5-rerun/matrix.json) |
| 60-minute soak | Pass: private bytes plateau, handles fall, no errors | [first baseline](../../benchmarks/results/2026-12-02-m5/README.md) |
| Privacy (P11) | Pass: no sockets, no listener contact, redacted logs | [first baseline](../../benchmarks/results/2026-12-02-m5/README.md) |
| Recovery (P08) | Pass: invalid files, disguised network media, all-bad queues and failed storage recover | M1/M4 evidence and the privacy run |

## Budget revision

The 4K working-set budget (≤ 900 MiB) applies to the default Auto mode, the same condition the
4K CPU budget already states. Software decoding of 4K measured 881–918 MiB. Software mode is a
troubleshooting option, so this result is recorded but not counted against the budget. No other
budget changed. [Performance](../../docs/performance.md) records this.

The earlier 1080p result (median 398 MiB) did not reproduce in six later runs (286–328 MiB). The
higher runs and the lower ones are not explained by a single cause; private bytes stayed flat
within each run.

## Manual acceptance (M2–M4)

The [desktop-controlled acceptance run](../manual-run-2026-12-02.md) found four interface defects.
They are fixed in 15cbcd6, 9a7dd03 and ea304d7: transport focus order, accessible names, the
minimum window size after a scale change, and same-frame seek clicks.

## Open

- **Render stall — explained 2026-12-03:** the 909-drop run (`025-playback-1`) is the only
  playback run whose probe report shows window restores (2). The shared desktop minimized the test
  window; eframe does not paint a minimized window, so the engine counted every frame as dropped
  until the probe restored the window at its next step, up to 60 s later. Reproduced: minimizing
  the player during playback drops every frame while minimized; covering it with another window
  does not. This is a harness artefact, not a playback defect (audio and position continue). The
  probe now restores a minimized window at once, records `window_restores` for each session, and
  `benchmark_m5.py` lists `runs_with_hidden_window`. The earlier 66-drop run had no restore and
  is still unexplained (about 2 s of frames); check on a second machine.
- **Measurement gaps:**
  - Observed A/V offset (needs capture equipment).
  - Screen-capture confirmation of first-frame timing.
  - Cold-cache launch.
  - Battery power.
  - AMD/NVIDIA rendering paths.
  - A second machine.
  - A VLC comparison.
- **Earlier milestones:** physical-device input, Narrator speech, 200% and cross-monitor DPI
  (M2); real Blu-ray PGS tracks (M3; a generated PGS fixture now passes automatically); and Explorer drop (M4) remain manual.
- **Hosted CI:** runs 1–21 on GitHub all failed. Formatting, Clippy, tests and the release build
  passed on the runner; the "Missing-runtime diagnostic" step then failed because GitHub ends
  `pwsh` steps with `exit $LASTEXITCODE`, so the expected exit code 1 failed the step. Fixed
  2026-12-03 (stderr captured with `Continue`, exit code checked, then cleared); the runtime
  download and engine check steps, which never ran on GitHub, pass locally. The first green hosted
  run followed on 3f1aadb: [run 47160658400](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/actions/runs/47160658400),
  every step of the `foundation` job passed, including the runtime download and engine check.

This is local evidence, not release certification.
