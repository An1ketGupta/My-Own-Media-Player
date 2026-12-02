# M5 local baseline

Date: 2026-12-02. These are local measurements on one development machine. They are not release
certification. Status and gaps are in [M5 evidence](../../../verification/m5/README.md).

## Environment and method

- **Machine:** Windows 11 (build 26300), Intel i7-13650HX with 20 logical processors, one
  1920×1080 laptop panel at 125%. Release builds, warm OS file cache, Balanced power scheme.
- **Fixture:** a generated 1080p30 H.264/AAC file, 360 s at 8 Mbps (`baseline 1080p.mp4`, SHA-256
  in each summary).
- **Decoding:** Auto, which used `d3d11va-copy`.
- **Scripts:**
  - [benchmark_m5.py](../../../scripts/benchmark_m5.py) drives the developer interface probe,
    samples Win32 process counters and reports median and nearest-rank p95.
  - [soak_m5.py](../../../scripts/soak_m5.py) runs the 60-minute soak.
  - [verify_m5_privacy.py](../../../scripts/verify_m5_privacy.py) runs the network and log privacy
    check.
- **CPU:** normalized to total machine capacity.
- **Builds:** two release builds, identified by SHA-256 in each file.
  - Launch, seek and input ran on `a750af7f…`, the build before the
    [acceptance-run fixes](../../../verification/manual-run-2026-12-02.md).
  - The resource and queue sections ran on `0120ac7b…`, which includes those fixes. The fixes
    change UI layout and input handling only.
- **Proxies:**
  - "Open" and "seek" end at the render submission of the first new video frame, not at on-screen
    presentation.
  - Input feedback ends at the UI pass that painted the observed state, excluding compositor and
    display latency.

## Results against the provisional budgets

| Metric | Budget ([performance](../../../docs/performance.md)) | Measured | Result |
| --- | --- | --- | --- |
| Launch to ready, 20 runs | p95 ≤ 1.5 s | median 0.249 s, p95 0.286 s, 0 failed launches | Pass |
| Open to first new frame, 20 runs | p95 ≤ 1.0 s | median 0.429 s, p95 0.522 s | Within budget; render-submission proxy, target stays unverified |
| Paused seek to new frame, 20 runs | p95 ≤ 750 ms | median 0.107 s, p95 0.110 s | Within budget; proxy |
| Idle working set after 60 s, 3 runs | ≤ 150 MiB | 94.8 MiB (in-window median 142 MiB) | Pass |
| Idle CPU, 60 s | < 1% | 0.0% median interval; 10–13 UI frames per minute | Pass |
| 1080p playback working set, 5 min after 30 s warm-up, 3 runs | ≤ 350 MiB | 317, 398, 398 MiB (median 398) | **Exceeds** |
| 1080p playback CPU | ≤ 10% | 0.31% median | Pass |
| Dropped frames after warm-up | ≤ 0.1% | 0.74%, 0%, 0% (66 drops in run 1) | **One of three runs exceeds** |
| Volume key to painted feedback, 20 runs | p95 ≤ 100 ms | p95 19 ms | Pass |
| Pause toggle to engine-confirmed state, 20 runs | p95 ≤ 100 ms | median 138 ms, p95 287 ms | **Exceeds** for engine confirmation |
| Volume key with a visible 10,000-entry queue | p95 ≤ 100 ms | 32–34 ms across 10 presses | Pass |
| Orderly close, 20 runs | ≤ 2 s | median 0.917 s, p95 0.961 s, max 0.987 s | Pass |

The pause measurement waits for the engine to report the new state, not for the painted pause or
play icon. Optimistic painted feedback was not timed separately.

## Soak (60 minutes)

The soak ran 226 actions (next/previous, seeks, pause, queue toggle) over the 1080p fixture and an
audio file. It recorded 74,550 UI frames and no errors or warnings.

- **Private bytes:** 270 MiB in the first 5-minute window, then flat at 271–279 MiB; growth after
  the first window was +6.3 MiB.
- **Working set:** 287–322 MiB.
- **Handles:** 827 → 744. GDI stayed at 24–25 and USER at 32–35.
- **Close:** the recorded close of 3.82 s includes the script's deliberate 2 s pause before
  closing, so the close itself was about 1.8 s.

## Large queue

- Adding 10,000 entries painted in 3 ms, and opening the queue panel in 4 ms (rows are
  virtualized).
- Opening the last entry was ready in 65 ms.
- After a restart the 10,000-entry queue was restored, with a peak working set of 145 MiB.

## Privacy

[privacy.json](privacy.json) passed on build `a750af7f…`.

- Normal media with a subtitle played.
- HLS content disguised as `.mp4` and a playlist disguised as `.mkv` ended with "This file could
  not be played", without contacting the loopback listener that their URLs pointed to.
- Importing a remote M3U8 kept the local entry and skipped the URL line.
- Over 25 one-second samples the app held no sockets, and the listener received no connections.
- The six-line session log recorded only stable events, with no paths, names, URLs or port.
- Limits: the check does not inspect DNS caches, other processes or OS telemetry.

## Files

- [launch-seek-input.json](launch-seek-input.json): launch, open, close, seek and input.
- [resources-queue.json](resources-queue.json): idle, playback and the 10,000-entry queue.
- [soak.json](soak.json): 5-minute window medians.
- [privacy.json](privacy.json).

## Not measured

- A/V offset.
- 4K playback.
- HEVC, VP9 and AV1, in software or Auto.
- Subtitle-loaded playback.
- GPU memory.
- Cold-cache launch.
- Battery power.
- Screen-capture confirmation of first-frame timing.
