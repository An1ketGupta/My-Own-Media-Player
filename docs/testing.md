# Test and verification strategy

Status: 71 Rust tests pass locally after M4 (70 library tests and one UI contrast test). [M4 evidence](../verification/m4/README.md) adds native queue advance/failure/repeat/removal, saved playlists, M3U8 import/export, restore across restarts, resume with Start over, history off and broken-storage checks with isolated data directories; pointer drag, two-window conflicts and native dialogs were exercised in the [desktop-controlled run](../verification/manual-run-2026-12-02.md). [M3 evidence](../verification/m3/README.md) adds native track switching, text/DVD-bitmap subtitle rendering, external/sidecar subtitles, delay direction and failure checks; attached fonts and audio-track output are checked in that run; PGS remains pending. M0 native/setup checks and M1 real playback/render exercises passed, including software/Auto, pause/seek, replacement, invalid-file recovery and five timed close cases. The user confirmed picture and sound. See [M1 evidence](../verification/m1/README.md); M2 adds native interface captures, egui input-path checks, native picker selection/cancel/close and empty-window idle sampling; see [M2 evidence](../verification/m2/README.md). Full codec, device-loss, physical input/screen-reader/cross-monitor DPI, storage and release coverage remains pending. Documentation checks are separate from application validation.

## Layers

| Layer | What it establishes | What it cannot establish alone |
| --- | --- | --- |
| Pure Rust tests | State transitions, queue policy, path representation, resume rules and parsing | Native decode, audio output, driver behavior |
| SQLite integration tests | Constraints, migration behavior, conflicts, retention and failure handling | Media playback quality |
| Engine integration tests | Pinned libmpv initialization, event translation, commands, errors and lifecycle | Correct pixels on every GPU or audible device output |
| Desktop/manual verification | Rendering, input/focus, actual sound, tracks, DPI and accessibility | Complete format coverage or reliable timing from casual observation |
| Performance runs | Named benchmark scenarios on measured hardware | Universal performance or battery life |
| Package smoke checks | Fresh-machine runtime resolution, notices, install/upgrade behavior | Source-build correctness on other architectures |

Prefer deterministic tests of consequential contracts. Do not mirror widget implementation or snapshot incidental UI geometry.

## Coverage catalog

| ID | Scenario | Required layer | Product link |
| --- | --- | --- | --- |
| T01 | Single/multiple file open, file drop and CLI paths | Unit + desktop | P01 |
| T02 | Spaces, Unicode, native path round-trip and moved/missing paths | Unit + storage + desktop | P01/P08 |
| T03 | Play/pause/stop, mute/volume, speed and fullscreen | Engine + desktop | P02 |
| T04 | Exact/relative seek, drag coalescing, unknown duration and nonseekable files | Unit + engine | P02 |
| T05 | A->B->C replacement with delayed events, seek->open, close->load races | Unit + engine stress | P01/P08 |
| T06 | Audio/subtitle selection and missing/invalid track IDs | Engine + desktop | P03 |
| T07 | SRT, ASS, WebVTT, embedded text/bitmap subtitles and delay direction | Engine + visual | P04 |
| T08 | Queue duplicates, ordering, active-entry removal and repeat modes | Unit + engine | P05 |
| T09 | Named playlist save/load, M3U8 round-trip, relative paths and invalid lines | Unit + storage | P05 |
| T10 | Failed-item advance, final EOF, all-bad queue and no infinite retry | Unit + engine | P05/P08 |
| T11 | Resume thresholds, completion, start-over, changed identity and stale generations | Unit + storage + engine | P06 |
| T12 | Audio-only playback, metadata absence and device disconnect/retry | Engine + desktop | P07/P08 |
| T13 | Missing DLL/symbol, initialization error and software fallback | Engine + clean-machine | P08/P12 |
| T14 | Shutdown during load/seek/play, late callbacks and GL teardown order | Engine stress + desktop | P08 |
| T15 | Read-only/unavailable/corrupt storage, failed migration, future schema and conflict | Storage | P05/P06/P08 |
| T16 | Keyboard-only core journeys, text-focus exclusions and screen-reader labels | Desktop | P09 |
| T17 | 100/150/200% DPI, minimum window, fullscreen and monitor transition | Desktop + visual | P09 |
| T18 | Benchmarks, idle repaint behavior and long-run resource plateau | Performance | P10 |
| T19 | Offline local playback, URL rejection, no script/config auto-loading and log redaction | Engine + desktop + inspection | P11 |
| T20 | Clean package, native dependency resolution, update/uninstall and licenses | Package | P12 |
| T21 | Picture shape and zoom, snapshot, jump, frame step, A–B loop, chapters, audio delay, shuffle, folder opening, subtitle appearance, shared window and shortcut editing (`scripts/verify_features.py`) | Unit + engine + desktop | P13 |
| T22 | Sound and picture effects, deinterlacing, passthrough fallback and bookmarks (`scripts/verify_effects.py`) | Unit + engine + desktop | P15 |

## Fixture strategy

Use generated or redistributable fixtures with known provenance. Keep small synthetic samples for repeatable automated tests; retain large benchmark media outside Git and identify them by SHA-256. Never assume a developer's personal media folder is available in CI.

Planned fixture manifest fields: ID, source/license, checksum, size, duration, container, video/audio/subtitle codecs, dimensions, frame rate, bit depth, expected track labels, expected behavior and acquisition/generation instructions. Do not fill in invented hashes or public download URLs.

Initial fixture IDs:

| ID | Intended sample |
| --- | --- |
| V01 | 1080p H.264/AAC MP4, known duration and seek points |
| V02 | MKV with two audio tracks, text subtitles and attached fonts |
| V03 | HEVC 10-bit video |
| V04 | VP9 WebM and separately identified AV1 sample |
| V05 | MPEG-2/interlaced and MPEG-4 Part 2 legacy samples |
| V06 | Variable-frame-rate video and known A/V sync pattern |
| V07 | 4K high-bitrate extended benchmark fixture |
| A01 | MP3/FLAC/PCM/AAC/Opus samples, each with its own manifest entry |
| S01 | SRT, styled ASS, WebVTT and complex-script text |
| S02 | Embedded PGS/DVD bitmap subtitle fixtures |
| E01 | Empty, truncated, invalid and missing files |
| E02 | Extreme track count/metadata, large playlist and invalid URL lines |

M1 generated V01-style H.264/AAC, A01 PCM WAV and E01 invalid-byte fixtures with hashes and generation instructions in its [evidence](../verification/m1/README.md). M3 generated a V02-style MKV (two audio tracks, SRT, ASS and a DVD bitmap subtitle; no attached fonts), S01 SRT/ASS/WebVTT samples including Arabic, Japanese and Devanagari text, and invalid/missing subtitle cases; hashes are in its [summary](../verification/m3/tracks/summary.json). A generated single-caption PGS MKV ([pgs_fixture.py](../scripts/pgs_fixture.py)) covers S02's PGS half; real disc rips and the other rows remain plans. Each concrete format gets a unique sub-ID and hash when acquired. An AV1 pass does not satisfy VP9 coverage or vice versa.

## Important boundaries

Resume tests include durations 119.9 and 120 seconds, positions 9.9 and 10 seconds, the 95% threshold, the 30-second remaining threshold, missing duration, NaN/infinity, EOF, stop, and stale events. Confirm that reaching a completion threshold clears an older point, disabling Resume videos stops applying/recording points, and disabling history deletes recent/progress records and prevents new writes. Playlist and queue data must survive these history actions.

Queue tests cover duplicate media entries, concurrent saved-playlist revision changes, removal of the active last entry, Repeat One with failure, and a playlist where every item fails. An advancement cycle must terminate after a bounded number of attempts.

FFI tests must establish ownership of native strings/events, lifetime of callback userdata and the loaded library, and failure unwinding. A Rust test cannot prove absence of all native undefined behavior; review unsafe boundaries and use sanitizers/debug native builds where the toolchain supports them.

## Future command baseline

After M0 and native setup, run:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
```

For M4 queue/persistence checks, run `python scripts/verify_m4.py` after building release; it uses isolated `--data-dir` directories under `.build`. For M3 track/subtitle checks, run `python scripts/verify_m3.py` after building release; it generates its fixtures with FFmpeg under `.build`. For M1's real GUI/native exercises, run `python scripts/verify_m1.py` after building release and
acquiring the runtime. It needs FFmpeg on PATH and an interactive desktop/audio device. Missing
runtime, timeout, absent reports or failed assertions are failures. Generated media/raw captures
stay under ignored `.build`; the evidence record retains JSON and application-owned PNGs only.

Cargo.lock and the local dependency/bootstrap build are verified. M0's headless native check is documented in [development](development.md); stub-based unit tests do not exercise an actual DLL. A native dependency missing from CI must be reported as unavailable/failed or deliberately excluded with an explicit job status; never count it as an engine pass.

## Planned CI

Begin with Windows x64 formatting, linting, pure/storage tests and a release build against pinned native dependencies. Add a separately visible native integration job using redistributable fixtures. Hardware rendering and audio checks remain explicit manual evidence until a suitable runner exists. Add Linux/macOS jobs when their prototypes are supported; do not create green placeholder platform jobs.

## Evidence and defect handling

Store planned release evidence under `verification/<version>/`: commit/build identity, environment, fixture manifest reference, test commands with exit codes, compatibility matrix, screenshots, performance raw data and unresolved issues. This directory will be created when evidence exists. Redact user paths and document manual observations accurately.

Severity: Blocker means crash/data loss/security-critical or unusable release; Major means a core requirement fails; Minor means a recoverable secondary defect; Cosmetic means appearance without loss of use. Blockers and Major defects in the declared baseline matrix prevent release until fixed or the scope is explicitly revised.

## Release gate

Every P01-P12 item maps to test evidence. Required automated suites pass, mandatory media fixtures pass or documented release scope is revised, performance budgets are measured, core keyboard/DPI checks pass, and package verification succeeds on a clean supported machine. Compatibility claims must match [compatibility](compatibility.md), not simply an upstream codec list.
