# MediaPlayer

A planned open-source desktop media player built with Rust, egui/eframe, and libmpv. The product focuses on dependable local playback, a restrained interface, and measured resource usage.

Project repository: [An1ketGupta/My-Own-Media-Player](https://github.com/An1ketGupta/My-Own-Media-Player). Follow the [incremental delivery workflow](docs/development.md#repository-and-incremental-delivery) to commit and push each coherent, checked change as work progresses.

**Current status: M0/M1 complete locally; M2 core interface implemented.** The Windows player now has native file selection, menus, playback/audio/error screens, overlay controls, volume/mute/speed, fullscreen, focus-aware shortcuts and session appearance settings. All 25 Rust tests pass. [M2 evidence](verification/m2/README.md) distinguishes automated native checks from pending physical input, screen-reader and cross-monitor DPI acceptance. [M1 evidence](verification/m1/README.md) records the original playback proof. M3 adds audio/subtitle track selection, external and same-name subtitles and subtitle delay; [M3 evidence](verification/m3/README.md) records passing native checks and the pending PGS/attached-font/audible-track items. M4 adds the multi-file queue, saved playlists, M3U/M3U8 import and export, history, video resume and saved settings; [M4 evidence](verification/m4/README.md) records the passing native checks and what is still manual.

## First release

- Windows desktop application; Linux and macOS follow in later milestones.
- Local video and audio playback with seeking, volume, fullscreen, and playback speed.
- Embedded and external subtitles, audio-track selection, and subtitle timing adjustment.
- An editable queue, saved playlists, recent files, and resume playback.
- An interface designed for mouse and keyboard use, with controls that recede during viewing.

Compatibility means a documented, tested set of containers, codecs, and subtitle types. Actual support depends on the bundled media engine and hardware. See [compatibility](docs/compatibility.md).

## Technical baseline

| Area | Selection |
| --- | --- |
| Application | Rust, stable toolchain pinned during scaffolding |
| Native UI | egui + eframe |
| Graphics | eframe's OpenGL `glow` backend and libmpv's render API |
| Playback | libmpv with its FFmpeg-based decoding stack |
| Persistent state | SQLite through rusqlite |
| Preferences | Serde + TOML |
| Diagnostics | tracing, with local rotating logs |
| Development | Cargo, rustfmt, Clippy, Rust tests |

The [architecture](docs/architecture.md) defines boundaries and ownership. [Decision records](docs/decisions/README.md) explain the choices. Direct dependency requirements and Rust 1.99.1 are pinned in source; [the runtime manifest](packaging/mpv-runtime.json) selects an exact upstream libmpv archive/checksum. Cargo.lock is resolved and the checksum-verified runtime is acquired; release redistribution review remains pending.

## Documentation

Start at the [documentation index](docs/index.md). Recommended reading order:

1. [Product](docs/product.md): scope and acceptance criteria.
2. [Design](docs/design.md): visual language, layouts, and interactions.
3. [Architecture](docs/architecture.md) and [playback](docs/playback.md): component contracts and behavior.
4. [Development](docs/development.md): planned setup and build workflow.
5. [Roadmap](docs/roadmap.md): implementation sequence and milestone gates.
6. [Testing](docs/testing.md) and [performance](docs/performance.md): validation strategy.

Contributors should read [CONTRIBUTING.md](CONTRIBUTING.md). Coding agents should also read [AGENTS.md](AGENTS.md). [prompt.md](prompt.md) provides a reusable task brief.

## Build and run

Follow the [development guide](docs/development.md) for prerequisites and runtime acquisition. After bootstrap:

```powershell
$runtimeDir = (Resolve-Path .\runtime\mpv).Path
cargo run --release --locked -- --runtime-dir $runtimeDir "C:\Media\video.mp4"
```

Omit the file to open an empty player. Use Open file / Ctrl+O, File > Open path, or drop one file onto the window. Add `--software` to force software decoding; Auto is the default. `--check-engine` checks native initialization/destruction without a window. The queue and persistent preferences arrive in M4; current settings last for the session.

Planned Windows prerequisites are the Rust MSVC toolchain, Visual Studio C++ Build Tools and Windows SDK, a working OpenGL driver, and an architecture-matched libmpv runtime. No cloud service or database server is required.

## Releases and license

No release is available. See [releasing](docs/releasing.md) for the planned portable archive and installer workflow.

Open-source distribution is agreed. The project's exact license is not yet selected; GPL-3.0-or-later is the proposed starting point, subject to checking the actual bundled dependency set. This repository does not currently contain a license grant. Do not label it MIT or infer the engine's license from its Rust wrapper. See [third-party dependencies](docs/third-party.md).

## Project conventions

- `MediaPlayer` is a working name.
- Documentation is the current specification, not proof that an application feature exists.
- Performance claims require dated measurements on named hardware.
- Source files, native runtime binaries, and media fixtures are separate dependencies with separate provenance.

See the [changelog](CHANGELOG.md) for repository changes.
