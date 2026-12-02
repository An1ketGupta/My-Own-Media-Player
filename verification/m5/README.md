# M5 reliability and performance verification

Date: 2026-12-02. M5 is **in progress**. Timing markers, engine frame counters, benchmark, soak and
privacy scripts are in place, and a first local baseline has run. Three provisional budgets are
exceeded on this machine, and several baseline-matrix scenarios are not measured yet, so the M5
gate is open.

## What was added

- **Probe timing:**
  - The developer interface probe records launch-ready, engine-confirmed pause, volume and ready
    states, and the first new video frame after an action.
  - It also records painted-UI timings and the engine's dropped, decoder-dropped and delayed frame
    counters.
  - New frames are counted from the render-update flag returned by libmpv; that count is a
    render-submission proxy.
- **Large queues:** queue rows are virtualized, so a 10,000-entry queue costs the same per frame as
  a short one. Before this change the panel took about 1 s per frame with 10,000 entries.
- **Window start failure:** when the window cannot be created, the app now shows a plain message and
  logs `window_start_failed`. One launch in 28 failed this way during early benchmark attempts; the
  recorded 20-run launch set had none.
- **Scripts:**
  - [benchmark_m5.py](../../scripts/benchmark_m5.py): launch/open/close, seeks and input feedback,
    idle and playback resources, and the 10,000-entry queue.
  - [soak_m5.py](../../scripts/soak_m5.py): a 60-minute soak.
  - [verify_m5_privacy.py](../../scripts/verify_m5_privacy.py): network and log privacy.

## Results

Measurements, method and files are in the
[2026-12-02 M5 baseline](../../benchmarks/results/2026-12-02-m5/README.md).

**Within budget:**

- Launch, open-to-frame (proxy), seek (proxy) and close.
- Idle memory and CPU, and playback CPU.
- Volume feedback, including with a 10,000-entry queue.
- The 60-minute soak: private bytes plateau with +6 MiB after the first window, handles fall, and
  there are no errors.
- The privacy check.

**Exceeded:**

- **1080p playback working set:** median 398 MiB against 350 MiB. One run measured 317 MiB. A
  trial with smaller demuxer limits and fewer hardware-decoder frames saved no memory, added 314
  dropped frames, and was reverted. The budget needs either a lower-memory decoding path or a
  revision backed by evidence, for example counting the `d3d11va-copy` surfaces separately.
- **Dropped frames:** 0.74% in one of three runs (66 drops after warm-up). The other two runs had 0.
- **Pause to engine-confirmed state:** p95 287 ms against 100 ms. Painted optimistic feedback was
  not timed separately, so the user-visible delay is not established.

## Manual acceptance (M2–M4)

The [desktop-controlled acceptance run](../manual-run-2026-12-02.md) found four interface defects.
They are fixed in 15cbcd6, 9a7dd03 and ea304d7: transport focus order, accessible names, the
minimum window size after a scale change, and same-frame seek clicks. The run also records the
findings left open.

## Not covered yet

- A/V offset.
- 4K playback.
- The HEVC, VP9 and AV1 matrix, in software and Auto.
- Subtitle-loaded playback.
- GPU memory.
- Cold-cache launch.
- Battery power.
- Screen-capture confirmation of first-frame timing.
- A second machine.
- Hosted CI.

This is local evidence, not release certification.
