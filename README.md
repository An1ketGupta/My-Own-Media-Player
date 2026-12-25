# Velour

An open-source desktop media player built with Rust, egui, and libmpv. The product focuses on dependable local playback, a restrained interface, and measured resource usage.

Project repository: [An1ketGupta/My-Own-Media-Player](https://github.com/An1ketGupta/My-Own-Media-Player). Follow the [incremental delivery workflow](docs/development.md#repository-and-incremental-delivery) to commit and push each coherent, checked change as work progresses.

**Current status: M0, M1, M5 and M6 complete locally; M2–M4 implemented with manual checks outstanding.** Velour plays local video and audio with tracks, subtitles, a queue, saved playlists and resume. The [everyday controls](verification/everyday-features.md), [extras](verification/extras.md), [effects and bookmarks](verification/effects-and-bookmarks.md) and [new interface](verification/capsule-interface.md) added since are implemented with local evidence. Every performance budget passes on the reference machine ([M5 evidence](verification/m5/README.md)), and a portable ZIP and per-user installer pass local package checks ([M6 evidence](verification/m6/README.md)). [M2](verification/m2/README.md), [M3](verification/m3/README.md) and [M4](verification/m4/README.md) evidence list the remaining manual items: physical-device input, Narrator, 200% and cross-monitor DPI, real disc-ripped PGS subtitles and Explorer drop. The first preview, [0.1.0-alpha.1](https://github.com/An1ketGupta/My-Own-Media-Player/releases/tag/v0.1.0-alpha.1), was published on 2026-12-22 and its downloads were withdrawn the same day.

![Velour playing a video with subtitles](docs/images/playing.png)

| Home screen with recent files | Music with its cover and the queue |
| --- | --- |
| ![The home screen with recent files to continue](docs/images/home.png) | ![A song with its cover beside the queue](docs/images/queue.png) |

## Download

Get the installer or the portable ZIP for Windows 11 x64 from the [0.1.0-alpha.3 preview](https://github.com/An1ketGupta/My-Own-Media-Player/releases/tag/v0.1.0-alpha.3). It is an early version,
tested on one laptop; the [release notes](docs/release-notes.md#known-limits) list its limits. You can also
[build it yourself](#build-and-run).

The 0.1.0-alpha.1 files, published under the name Hushframe, were withdrawn because their playback engine contained a
component whose license cannot be combined with Velour's. Please replace that version.

Previews are not code-signed, so Windows may warn about an unknown publisher.

## First release

- Windows desktop application; Linux and macOS follow in later milestones.
- Local video and audio playback with seeking, volume, fullscreen, playback speed, frame steps, A–B loop and chapters.
- Aspect ratio, crop, zoom, snapshots, audio delay and a choice of sound device.
- Embedded and external subtitles, audio-track selection, and subtitle timing adjustment.
- Equalizer, sound effects and pitch; picture colors, rotation, filters and deinterlacing.
- Named bookmarks, a mini view, visuals for audio files, and an optional icon next to the clock.
- Optional online subtitle search, cover art and update checks. Ordinary playback stays offline.
- Interface in English, German, Spanish, French and Hindi. The translations are AI-written and still need review by native speakers.
- An editable queue with shuffle and whole-folder opening, saved playlists, recent files, and resume playback.
- An interface designed for mouse and keyboard use, with shortcuts you can change and controls that recede during viewing.

Compatibility means a documented, tested set of containers, codecs, and subtitle types. Actual support depends on the bundled media engine and hardware. See [compatibility](docs/compatibility.md).

## Technical baseline

| Area | Selection |
| --- | --- |
| Application | Rust, stable toolchain pinned during scaffolding |
| Native UI | egui with winit |
| Graphics | Direct3D 11, DirectComposition and libmpv's render API |
| Playback | libmpv with its FFmpeg-based decoding stack |
| Persistent state | SQLite through rusqlite |
| Preferences | Serde + TOML |
| Diagnostics | tracing, with local rotating logs |
| Development | Cargo, rustfmt, Clippy, Rust tests |

The [architecture](docs/architecture.md) defines boundaries and ownership. [Decision records](docs/decisions/README.md) explain the choices. Direct dependency requirements and Rust 1.99.1 are pinned in source; [the runtime manifest](packaging/mpv-runtime.json) selects an exact upstream libmpv archive/checksum. Every library inside it is listed with its source and license in [components.json](packaging/native/components.json).

## Documentation

Start at the [documentation index](docs/index.md). Recommended reading order:

1. [Product](docs/product.md): scope and acceptance criteria.
2. [Design](docs/design.md): visual language, layouts, and interactions.
3. [Architecture](docs/architecture.md) and [playback](docs/playback.md): component contracts and behavior.
4. [Development](docs/development.md): setup and build workflow.
5. [Roadmap](docs/roadmap.md): implementation sequence and milestone gates.
6. [Testing](docs/testing.md) and [performance](docs/performance.md): validation strategy.

Contributors should read [CONTRIBUTING.md](CONTRIBUTING.md). Coding agents should also read [AGENTS.md](AGENTS.md). [prompt.md](prompt.md) provides a reusable task brief.

## Build and run

Follow the [development guide](docs/development.md) for prerequisites and runtime acquisition. After bootstrap:

```powershell
$runtimeDir = (Resolve-Path .\runtime\mpv).Path
cargo run --release --locked -- --runtime-dir $runtimeDir "C:\Media\video.mp4"
```

The executable is `target\release\velour.exe`. Omit the file to open an empty player. Use Open file / Ctrl+O, File > Open path, or drop files onto the window; several files form a queue. Add `--software` to force software decoding; Auto is the default. `--check-engine` checks native initialization/destruction without a window. `--data-dir` keeps settings, history and playlists in a chosen directory.

To build the portable ZIP and the per-user installer (NSIS 3.13 required), run `python scripts/package_windows.py`; see [releasing](docs/releasing.md).

Windows build prerequisites are the Rust MSVC toolchain, Visual Studio C++ Build Tools and Windows SDK, a Direct3D 11 graphics driver, and an architecture-matched libmpv runtime. No cloud service or database server is required.

## Releases and license

Published builds are on the [releases page](https://github.com/An1ketGupta/My-Own-Media-Player/releases). `scripts/package_windows.py` builds an unsigned x64 portable ZIP and a per-user installer from one tested bundle; [M6 evidence](verification/m6/README.md) records what was checked. See [releasing](docs/releasing.md).

Velour is licensed under the [GNU General Public License v3.0 or later](LICENSE). The bundled playback engine (libmpv with an LGPL FFmpeg build) keeps its own LGPL license; packages include all notices. See [third-party dependencies](docs/third-party.md) and [ADR 0009](docs/decisions/0009-m6-release-identity.md).

## Project conventions

- The product name is Velour. It was called Hushframe until 2026-12-24 ([ADR 0017](docs/decisions/0017-velour-name.md)), and older evidence keeps that name; the repository keeps the first working name, `MediaPlayer`.
- Documentation is the current specification, not proof that an application feature exists.
- Performance claims require dated measurements on named hardware.
- Source files, native runtime binaries, and media fixtures are separate dependencies with separate provenance.

See the [changelog](CHANGELOG.md) for repository changes.
