# Initial M1 baseline

Date: 2026-12-02. These are initial local measurements, not release-budget certification.
Environment, executable/runtime identity and generated fixture provenance are recorded in
[M1 evidence](../../../verification/m1/README.md) and its [summary](../../../verification/m1/summary.json).

## Method

[Measure-M1.ps1](../../../scripts/Measure-M1.ps1) launches normal release sessions for empty,
software H.264/AAC and Auto H.264/AAC. Each lasts about 12 seconds; process CPU time, working set,
private bytes and handles are sampled every 250 ms. Statistics use samples after four seconds.
CPU is normalized to all 20 logical processors. This uses ordinary playback without the verification
repaint timer or CPU frame capture. The runner closes its own window normally and waits for exit.
It does not alter system power settings or flush caches. Balanced power scheme was observed.

[summary.json](summary.json) contains the actual measurements. Raw samples are retained in
[empty](empty-samples.json), [software](software-samples.json) and [Auto](auto-samples.json).
The generator, source video and audio device match M1 verification; no subtitles were loaded.
The hardware path was identified by the separate verification run, not polled by this resource sampler.

The [measurement context](context.json) records the exact executable hash and environment.

| Normal session | Total-machine CPU | Mean working set | Mean private bytes | Close to exit |
| --- | --- | --- | --- | --- |
| Empty | 0.000% sampled | 137.2 MiB | 96.5 MiB | 0.589 s |
| Software video | 0.457% | 368.1 MiB | 326.9 MiB | 2.020 s |
| Auto video | 0.376% | 316.5 MiB | 272.0 MiB | 2.001 s |

The separate GUI exercise sampled Open-to-Ready at 0.238 s for Software and 0.231 s for Auto.
App-construction-to-Ready samples were 2.020 s and 0.825 s respectively. These are single-run
readiness proxies; they neither include a precise process-start marker nor establish first presentation.

The empty interval recorded no additional process CPU tick; sampling/timer resolution does not
establish literally zero CPU use. Earlier samples are retained in [prior-builds](prior-builds/README.md),
including slower close results. They used preceding builds and are not pooled into a release percentile.

Readiness and internal teardown samples are retained in the [native exercise summary](../../../verification/m1/summary.json).
Readiness uses approximately 200 ms snapshots and means FILE_LOADED/Ready, not screen presentation.
The invalid-file recovery run includes a deliberate wait before opening valid media and must not
be interpreted as successful-file startup latency. Internal teardown excludes the remainder of
eframe/log shutdown; normal close-to-process-exit measurements include it.

## Interpretation and limits

These runs establish an initial resource profile and successful normal process exit. They do not
provide a p95, a stable five-minute playback median, a 60-second idle result or a leak plateau.
Working/private memory differs between decode modes and should be investigated under the full
protocol before making comparisons. Software's 368.1 MiB short-run working set is above the
provisional 350 MiB playback budget; the required warm-up/five-minute protocol has not run.
Close samples above the provisional two-second budget are
retained; no target is silently weakened. Exact presentation/seek latency, GPU memory/utilization,
dropped frames, A/V sync, storage/thermal conditions, AC/battery state, a VLC comparison and full
display/decoder-adapter identification were not collected.

Use the unchanged [performance protocol](../../../docs/performance.md) for M5 release gates.
