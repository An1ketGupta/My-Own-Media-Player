# Primary technical references

Reviewed for the initial specification on 2026-12-01. These links explain upstream APIs and capabilities; they are not evidence of application compatibility or performance.

Documentation under `latest`, `stable` or `master` can change. During M0, record the pinned engine/toolchain/crate versions and link implementation notes to their matching documentation, source tags or bundled headers. Do not copy a new API from upstream master into an older binary adapter without checking availability.

The current engine's headers are linked from the runtime manifest ([ADR 0015](decisions/0015-engine-without-zvbi.md)).
M0's selected implementation references were the versioned mpv v0.42.0 headers, eframe 0.38.0 and
libloading 0.9.0 links in [ADR 0004](decisions/0004-m0-runtime-adapter.md). Its native artifact pin
lives in [the runtime manifest](../packaging/mpv-runtime.json). Selection is not runtime verification.

## Playback and rendering

| Source | Use |
| --- | --- |
| [mpv overview](https://mpv.io/) | Engine overview, embedding and upstream capabilities |
| [mpv stable manual](https://mpv.io/manual/stable/) | Commands, properties, options and hardware decoding |
| [mpv client header](https://github.com/mpv-player/mpv/blob/master/include/mpv/client.h) | Client API, callbacks, async command replies and event data lifetimes |
| [mpv render header](https://github.com/mpv-player/mpv/blob/master/include/mpv/render.h) | Render API ownership, current-context and teardown contracts |
| [mpv OpenGL render header](https://github.com/mpv-player/mpv/blob/master/include/mpv/render_gl.h) | OpenGL integration and shared state |
| [libmpv embedding examples and guidance](https://github.com/mpv-player/mpv-examples/blob/master/libmpv/README.md) | Embedding approaches and tradeoffs; check old examples for deprecated APIs |
| [FFmpeg format/codec documentation](https://ffmpeg.org/general.html) | Upstream format and codec capability reference |

## UI and development

| Source | Use |
| --- | --- |
| [eframe](https://docs.rs/eframe/latest/eframe/) | Native app setup, render backend selection and accessibility features |
| [eframe application lifecycle](https://docs.rs/eframe/latest/eframe/trait.App.html) | Lifecycle and graphics teardown integration; version-check actual hooks |
| [egui context](https://docs.rs/egui/latest/egui/struct.Context.html) | Repaint scheduling, input and UI context |
| [egui_glow callback](https://docs.rs/egui_glow/latest/egui_glow/painter/struct.CallbackFn.html) | OpenGL custom rendering callback |
| [Cargo manifests and lockfiles](https://doc.rust-lang.org/cargo/guide/cargo-toml-vs-cargo-lock.html) | Dependency resolution and repeatable inputs |

## Persistence and distribution

| Source | Use |
| --- | --- |
| [rusqlite](https://docs.rs/rusqlite/latest/rusqlite/) | SQLite Rust integration |
| [SQLite foreign keys](https://www.sqlite.org/foreignkeys.html) | Referential integrity and explicit connection configuration |
| [SQLite backup API](https://www.sqlite.org/backup.html) | Consistent backup of database contents |
| [Serde](https://docs.rs/serde/latest/serde/) | Typed preference serialization/deserialization |
| [tracing](https://docs.rs/tracing/latest/tracing/) | Structured local diagnostics |
| [mpv copyright and build licensing](https://github.com/mpv-player/mpv/blob/master/Copyright) | Engine source licensing and build-dependent distribution review |
| [FFmpeg legal information](https://ffmpeg.org/legal.html) | Build-dependent license/distribution requirements |

## How to use sources

Project behavior choices such as resume thresholds, queue semantics, storage limits and performance budgets are this repository's specifications. They are not promises made by the upstream projects. Update the local decision/behavior documents when a selected dependency version changes a relevant capability.
