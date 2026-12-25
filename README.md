<img src="packaging/icon/velour-256.png" alt="" width="96">

# Velour

A free and open source video and music player for Windows. The picture fills the window, and the controls step aside while you watch.

**[Download the preview](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.4)** for Windows 11 x64, as an installer or a portable ZIP.

![Velour playing a film with subtitles](docs/images/playing.png)

| Pick up where you left off | Music with its cover and the queue |
| --- | --- |
| ![The home screen with recent files to continue](docs/images/home.png) | ![A song with its cover beside the queue](docs/images/queue.png) |

## What it does

- **Plays your files:** the common video and audio formats, up to 4K ([tested formats](docs/compatibility.md)).
- **Remembers your place:** videos continue where you stopped, and the home screen shows how much is left.
- **Subtitles:** inside the video, next to it, or found online when you ask. Change their size, font, color and timing.
- **Music:** cover art, visuals that move with the sound, a queue and saved playlists.
- **Fine control:** equalizer, playback speed, A–B loop, frame steps, bookmarks, snapshots and a mini view.
- **Private:** no account, no ads and no tracking. It goes online only for the optional features you choose.

The interface comes in English, German, Spanish, French and Hindi. The translations are AI-written and still need review by native speakers.

## Measured against VLC

Medians while playing H.264 video on one laptop with Intel graphics, on 2026-12-25: Velour 0.1.0-alpha.3 and the 32-bit VLC 3.0.24.

| | Velour | VLC |
| --- | --- | --- |
| Memory, 4K | **150 MiB** | 359 MiB |
| Memory, 1080p | **131 MiB** | 194 MiB |
| Processor chip power, 4K | **6.0 W** | 7.6 W |
| Processor chip power, 1080p | **5.6 W** | 7.3 W |
| Closing after 1080p video | **0.07 s** | 0.16 s |

These are Velour's clearest leads. VLC is ahead in some other tests; the [full report](benchmarks/results/2026-12-25-vlc-comparison-3/README.md) has every result, the ranges and the method.

## Download

Get the installer or the portable ZIP from the [0.1.0-alpha.4 preview](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.4).

- **It is an early version,** tested on one laptop. The [release notes](docs/release-notes.md#known-limits) list its limits. If something goes wrong, please [open an issue](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/issues).
- **It is not code-signed,** so Windows may warn about an unknown publisher.
- **If you have 0.1.0-alpha.3,** please update: buttons could ignore clicks while a video with 60 frames per second played.
- **If you have 0.1.0-alpha.1,** published under the name Hushframe, please replace it. Its playback engine contained a component whose license cannot be combined with Velour's.

You can also [build it yourself](#build-and-run).

## Project status

Velour is built with Rust, egui and libmpv. The planned core, performance and packaging work is done and checked on the development laptop. Still open are checks with Narrator, 200% and mixed display scaling, real Blu-ray subtitles, other graphics chips and a second PC. The [roadmap](docs/roadmap.md) links the evidence for each part, and the [manual checklist](verification/manual-checks-m2-m4.md) lists what needs a person.

Linux and macOS versions are planned for later, and other ideas are in the [backlog](docs/roadmap.md#deferred-backlog).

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

Published builds are on the [releases page](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases). `scripts/package_windows.py` builds an unsigned x64 portable ZIP and a per-user installer from one tested bundle; [M6 evidence](verification/m6/README.md) records what was checked. See [releasing](docs/releasing.md).

Velour is licensed under the [GNU General Public License v3.0 or later](LICENSE). The bundled playback engine (libmpv with an LGPL FFmpeg build) keeps its own LGPL license; packages include all notices. See [third-party dependencies](docs/third-party.md) and [ADR 0009](docs/decisions/0009-m6-release-identity.md).

## Project conventions

- The product name is Velour. It was called Hushframe until 2026-12-24 ([ADR 0017](docs/decisions/0017-velour-name.md)), and older evidence keeps that name; the source folder may still carry the first working name, `MediaPlayer`. The GitHub repository was called `My-Own-Media-Player` until 2026-12-25; its old address forwards to the new one.
- Documentation is the current specification, not proof that an application feature exists.
- Performance claims require dated measurements on named hardware.
- Source files, native runtime binaries, and media fixtures are separate dependencies with separate provenance.

See the [changelog](CHANGELOG.md) for repository changes.
