# Performance plan

Status: provisional engineering targets. M1's [initial baseline](../benchmarks/results/2026-12-02-m1/README.md) records short normal-session CPU/memory/close measurements and sampled load-readiness proxies. The [M5 local baseline](../benchmarks/results/2026-12-02-m5/README.md) and [M5 rerun](../benchmarks/results/2026-12-02-m5-rerun/README.md) measure every budget below on one machine, and all pass there. The 4K working-set budget's decode mode was made explicit on 2026-12-02 (see the 4K row). Nothing is certified for other machines.

## Measurement environment

Initial reference class: Windows 11 x64, at least 4 logical CPU cores, 16 GiB RAM, SSD, a working hardware decoder for the test codec, and a 1920x1080 60 Hz display. M1 measured an i7-13650HX/20-logical-processor machine with about 23.71 GiB RAM and Intel UHD/NVIDIA RTX 4060 Laptop graphics; its exact environment and gaps are in the baseline. Record power mode, thermal/storage conditions and the complete display/GPU path before using a result as a release gate.

Use release builds with equivalent settings. Disable verbose engine logs during timing; keep low-cost timing markers. Close unrelated heavy tasks and allow thermal conditions to stabilize. Include any child-process memory if a future implementation introduces children. Record GPU memory separately from process working set.

## Initial budgets

| Metric | Provisional release target | Method |
| --- | --- | --- |
| Launch to usable empty window, engine ready | p95 <= 1.5 s on repeated launches | Process start marker to ready marker; 20 runs |
| Open to first presented frame, 1080p H.264 local SSD | p95 <= 1.0 s | Accepted Open intent to actual presented frame; 20 runs |
| Exact seek to updated visible frame, baseline fixture | p95 <= 750 ms | Committed seek to presented target vicinity; 20 distributed positions |
| Idle working set, engine initialized | <= 150 MiB | Median after 60 s idle; 3 runs |
| 1080p playback working set | <= 350 MiB | Median after 30 s warm-up over 5 min; 3 runs |
| 4K playback working set | <= 900 MiB on the extended fixture in the default Auto mode | Same method; conditional on the declared supported machine. Revised 2026-12-02 to name the decode mode: Software 4K measured 881–918 MiB and is recorded, not budgeted ([M5 evidence](../verification/m5/README.md)) |
| Empty/paused CPU use | < 1% of total machine CPU | Median over 60 s without input or transitions |
| 1080p hardware-assisted CPU use | <= 10% of total machine CPU | Median during a stable 5 min section |
| 4K hardware-assisted CPU use | <= 20% of total machine CPU | Conditional fixture/hardware, same stable measurement |
| Dropped frames | <= 0.1% after warm-up on baseline fixtures | Engine counters and visible playback check |
| Input to visual control feedback | p95 <= 100 ms | Real mouse input in Windows to the change on the screen, during a 1080p video with 60 frames per second (`scripts/verify_input.py`). No click may go unanswered. The volume button may take 250 ms, since its bar fades in. Until 2026-12-25 only events handed straight to the interface were timed, at 30 frames per second, which hid [lost clicks](decisions/0022-input-before-frames.md) |
| Stable A/V offset | Within +/-80 ms on the sync fixture | A/V test pattern and observation/capture evidence |
| Orderly close | <= 2 s on healthy local playback | Close accepted to process exit; exclude and separately report simulated faults. Met. Until 2026-12-23 it was missed on this two-chip laptop once the app had run for about 15 s ([M6 evidence](../verification/m6/README.md#next-version-not-published-010-alpha2-2026-12-23)) |

MiB means 1,048,576 bytes. CPU percentages above use total machine capacity; tools that show 100% per core must be normalized by logical CPU count. These figures are budgets, not estimates of native decoder limits for arbitrary media.

Do not claim a present-to-screen measurement if only an engine FILE_LOADED event was measured. Until actual presentation timing is observable, label the result as an open/load or render-submission proxy and keep the first-frame target unverified. Confirm render-submission results against a screen capture or external observation.

## Scenarios

1. Empty launch, with and without recent history.
2. Baseline 1080p H.264/AAC video with no subtitles, SRT, then styled ASS. Also one with as many frames per second as the display shows.
3. HEVC, VP9 and AV1 in software and Auto modes; note the actual decoder.
4. Extended 4K sample on hardware capable of decoding its profile.
5. Audio-only playback with queue visible and hidden.
6. Pause, minimize, restore, fullscreen and move across DPI settings.
7. Queue with 10,000 entries and a rapid sequence of opens/seeks.
8. Sixty-minute loop to look for sustained growth, handles and graphics leaks.

Audio-only progress uses a maximum 4 Hz visible update by default. Playing video requests repaint on engine frame notifications. Idle windows must not run a continuous app repaint loop. A necessary OS event or timed message dismissal can still cause a paint.

## Timing protocol

For repeated-launch results, state that OS file caches are warm; do not call those runs cold. A first launch after a documented reboot can be reported separately. Do not flush system caches or change global power settings as an invisible part of a benchmark.

Record all samples and report median, p95, and range; define p95 by nearest-rank over sorted samples. Do not drop slow runs without a recorded reason. Exclude decoder warm-up only where the protocol says so; retain loading/seek delays in their metrics. Maintain consistent output size, refresh rate, subtitle workload and decode mode.

For leak investigation, record working set, private bytes, GPU memory and handle counts at 5-minute intervals. A growing working set alone is not proof of a leak; identify retained resources or non-plateauing private allocations. Repeated open/close must not leave contexts, callbacks or database connections alive.

## VLC comparison

Record the VLC version and settings and test the same fixtures, display, output size and requested decode mode. Verify actual hardware decode rather than comparing one software path with another hardware path. Report quality-affecting differences such as scaling, tone mapping and subtitle rendering.

Measure startup, first frame, seek latency, working/private memory, CPU/GPU use, dropped frames and, when appropriate tools are available, energy. GPU utilization is not a battery-life measurement. Claim a win only for the measured scenario; retain regressions in the report.

The [first comparison](../benchmarks/results/2026-12-24-vlc-comparison/README.md) on 2026-12-24 found VLC lighter on memory and 3D graphics use and quicker to a first picture. Processor-chip power was lower with Velour at 1080p and lower with VLC at 4K. Three changes followed it: [closing](decisions/0018-closing-without-teardown.md), [opening](decisions/0019-faster-opening.md) and [4K drawing](decisions/0020-direct3d-for-4k.md), each with its own measurements. The [second comparison](../benchmarks/results/2026-12-24-vlc-comparison-2/README.md) found Velour better in five of nine measures and VLC in four; the difference in closing is too small to notice. After [drawing with Direct3D](decisions/0021-one-direct3d-window.md), the [third comparison](../benchmarks/results/2026-12-25-vlc-comparison-3/README.md) found Velour lighter on memory while playing and on power, faster to close and usually to start. VLC jumps faster and needs less memory with nothing open; processor use and 4K graphics use show no clear difference. All of this is for H.264 on one Intel laptop.

## Reports and decisions

Report location: `benchmarks/results/<date>-<build>/`, containing raw samples, environment details, settings and a human-readable interpretation. [The M1 directory](../benchmarks/results/2026-12-02-m1/README.md) contains the first measurements. Avoid committing private media paths or copyrighted fixture content.

Budget changes require measurements, a written rationale, updated product acceptance criteria where necessary, and a decision record if architecture changes. Never quietly weaken a target after a failure. Optimize measured bottlenecks after correctness and lifecycle issues are resolved.
