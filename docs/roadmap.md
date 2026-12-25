# Implementation roadmap

Status as of 2026-12-02: M0, M1, M5 and M6 complete locally; M2, M3 and M4 implemented with local automated evidence ([M2](../verification/m2/README.md), [M3](../verification/m3/README.md), [M4](../verification/m4/README.md)). See [M0 evidence](../verification/m0/README.md), [M1 evidence](../verification/m1/README.md) and the [initial baseline](../benchmarks/results/2026-12-02-m1/README.md). Milestones are ordered by dependencies, not calendar promises.

## Milestones

| Milestone | Outcome | Completion gate | Status |
| --- | --- | --- | --- |
| M0: Reproducible foundation | Cargo project, pinned Rust/dependencies, libmpv acquisition and adapter decision, local diagnostics | Fresh Windows checkout builds a window, native runtime initialization succeeds/fails cleanly, exact versions and commands recorded | Complete locally: locked build/checks, native success/failure and desktop setup/error/retry/close verified |
| M1: Playback/render proof | One local video and audio file, shared render path, event model, safe shutdown | Software decode and Auto evaluated; first frame, resize, pause, seek, close/reopen and actual sound verified; initial performance baseline recorded | Complete locally: real synthetic video/audio, software/Auto, render capture, transport/replacement/recovery, close stress and initial resource/timing samples; picture/sound confirmed |
| M2: Core product interface | Design tokens, empty/player/audio/error screens, transport, shortcuts, fullscreen, focus | P01/P02/P07 journeys work; DPI and input checks pass; no polling loop while idle | Implemented; native transport/interface captures and idle checks pass locally; [desktop-controlled run](../verification/manual-run-2026-12-02.md) passes OS-input keyboard/pointer, UI Automation names and 100/150/175% scaling after four fixes; physical devices, Narrator speech, 200% and cross-monitor DPI pending |
| M3: Tracks and compatibility | Audio/subtitle menus, external subtitles, timing, fixture matrix | P03/P04 pass with text and bitmap fixtures, switching and failure recovery verified | Implemented; native switching, SRT/ASS/WebVTT/DVD-bitmap rendering, sidecars, delay and failure checks pass locally; attached-font rendering and audio-track output (440/660 Hz loopback) checked in the [desktop-controlled run](../verification/manual-run-2026-12-02.md); a generated Blu-ray PGS fixture passes automatically, real disc rips untested |
| M4: Queue and persistence | Queue, saved playlists, M3U8, history, resume, settings and migrations | P05/P06 pass including stale events, thresholds, conflicts, changed files and failed storage | Implemented; native queue, playlist, restore, resume, history and failed-storage checks pass locally; native dialogs, pointer drag and two-window conflicts pass in the [desktop-controlled run](../verification/manual-run-2026-12-02.md); Explorer drop pending |
| M5: Reliability and performance | Full baseline matrix, GPU checks, resource tuning and soak tests | P08-P11 evidence complete; budgets pass or are revised with evidence; no release-blocking core defects | Complete locally: all budgets pass on the reference machine ([rerun](../benchmarks/results/2026-12-02-m5-rerun/README.md)); codec/container/4K/subtitle/audio matrix, soak and privacy pass; 4K memory budget scoped to Auto with evidence ([M5 evidence](../verification/m5/README.md)); observed A/V offset and a second machine remain open; the 30 s render stall was traced to the desktop minimizing the benchmark window |
| M6: Windows release | Portable archive and installer, notices, source provenance and user docs | P12 clean-machine/upgrade/uninstall checks pass; license/identity decisions resolved; release evidence assembled | Complete locally: Velour identity and GPL-3.0-or-later license decided ([ADR 0009](decisions/0009-m6-release-identity.md)); ZIP and per-user NSIS installer built from one bundle with notices and provenance; install/reinstall/uninstall, awkward-path, broken-engine and future-schema checks pass on the development machine ([M6 evidence](../verification/m6/README.md)); a silent version-to-version upgrade passes locally; a separate clean machine and the interactive installer pages remain open; [0.1.0-alpha.1 preview](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.1) published unsigned on 2026-12-22, downloads withdrawn the same day; [0.1.0-alpha.3](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.3) and [0.1.0-alpha.4](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.4) published unsigned on 2026-12-25 |
| M7: Additional desktop platforms | Linux/macOS prototypes and platform packages | Separate platform-specific rendering, audio, filesystem and packaging evidence | Deferred |

M0 can create a storage test harness without implementing all M4 behavior. M1 should establish the rendering and shutdown architecture before broad UI work. M3 fixtures can be prepared while M2 is in progress, but no milestone is complete without its gate.

M6 now verifies that Setup refuses an occupied first-install destination and that a silent
reinstall retains populated state. See the [destination regression](../verification/m6/README.md#install-destination-regression-2026-12-07).

M0 now has exact direct dependency requirements, a requested Rust pin, dynamic-loading decision,
runtime acquisition/integrity checks, a setup window, bounded diagnostics, authored tests and a
Windows CI definition. The executable, native initialization and desktop setup/error flows passed on the development machine.
[The M0 evidence record](../verification/m0/README.md) retains foundation results. [M1 evidence](../verification/m1/README.md) now establishes local playback/rendering. M2 physical input/screen-reader/cross-monitor DPI acceptance, real Blu-ray PGS tracks, a second-machine performance run and an M6 run on a separate clean machine remain pending.

## First implementation tasks

1. Inventory Rust/MSVC/Windows SDK and available GPU hardware; document gaps without claiming installation succeeded.
2. Select and pin mutually compatible eframe/egui/glow versions and a native libmpv build with source, license and checksum records.
3. Evaluate Rust wrappers for required client/render API coverage, callback lifetimes and loader control. Record the outcome.
4. Scaffold a single application package, CI baseline and an isolated engine adapter.
5. Bring up the GL surface, create/free a render context, and prove local playback without transport embellishments.
6. Exercise rapid replace and shutdown paths, then collect first measurements.

## Cross-cutting completion rules

- Each milestone updates documentation from planned to implemented only when evidence exists.
- Every native dependency update includes ABI/runtime and package smoke checks.
- New persistent data requires migrations and failure tests.
- UI changes include keyboard/focus and scaling verification appropriate to the change.
- Product scope expansion updates acceptance criteria before it enters implementation.

## Added before the first release

The owner asked for the everyday controls that VLC has and Velour lacked. All 17 are implemented: see [P13](product.md#first-release-requirements), [ADR 0010](decisions/0010-everyday-controls.md) and the [evidence](../verification/everyday-features.md).

They then asked for queue search and sorting, a mini view with an icon next to the clock and taskbar buttons, closing when the queue ends, visuals, online subtitles, cover art, update checks and translations. All are implemented: see [P14](product.md#first-release-requirements), ADRs [0011](decisions/0011-window-controls.md), [0012](decisions/0012-online-lookups.md) and [0013](decisions/0013-interface-languages.md), and the [evidence](../verification/extras.md).

Eight more areas followed: equalizer, volume evening, stereo and space effects with pitch, surround passthrough, picture colors, picture filters, deinterlacing and bookmarks. They are implemented as [P15](product.md#first-release-requirements) with [ADR 0014](decisions/0014-effects-and-bookmarks.md) and local [evidence](../verification/effects-and-bookmarks.md). Passthrough to a real receiver is untested.

On 2026-12-23 the owner chose a new look, the "Capsule" design: floating rounded controls over the picture, a home screen with recent files, and no Windows title bar. It is implemented as described in [design](design.md) and [ADR 0016](decisions/0016-capsule-interface.md), with local [evidence](../verification/capsule-interface.md). Moving and snapping the window with a real mouse, Narrator and several monitors are still to be checked by hand.

## Deferred backlog

Network streams, media-library indexing/search, custom window chrome, thumbnail scrubbing, HDR-native output, casting, disc menus, plugin systems, automatic installation of updates, and mobile support are candidates after the local player is dependable. Their ordering is not committed.

## Known technical risks and planned resolution

| Risk | Resolution milestone |
| --- | --- |
| Native decoder interop is inefficient or unavailable on a GPU | M1 measure software, hardware and copy paths; document fallback |
| Wrapper API does not safely support rendering or shutdown | M0 adapter evaluation; M1 lifecycle proof |
| Late native events affect the wrong media item | M1 generation/lifecycle tests, retained through M4 resume integration |
| Engine distribution has undocumented dependencies or build flags | M0 provenance; M6 clean-machine packaging |
| UI integration repaints continuously when idle | M1 instrumentation, M2 idle behavior, M5 measurement |
| SQLite locks/conflicts cause silent playlist loss | M4 revision checks and failure-mode tests |
| Future macOS/Linux graphics requirements differ | M7 dedicated prototypes; avoid early support claims |

M2's core interface is implemented. See [M2 evidence](../verification/m2/README.md) for actual checks and the remaining manual acceptance gate. M3 track/subtitle support is implemented; [M3 evidence](../verification/m3/README.md) lists what passed and what remains. M4 queue, saved playlists, history, resume and persistent settings are implemented; [M4 evidence](../verification/m4/README.md) lists what passed and what remains. No calendar estimate is committed.
