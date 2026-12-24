# ADR 0001: Native Rust application with egui and libmpv

Date: 2026-12-01. Status: Accepted; implemented, with performance measured on one machine ([M5 evidence](../../verification/m5/README.md)). eframe was replaced in [ADR 0021](0021-one-direct3d-window.md).

## Context

The project needs a clean desktop interface, broad local media support and efficient playback. The user selected Windows first with Linux/macOS later, Rust with a native UI and libmpv, egui/eframe, an initial scope of local media/subtitles/playlists/resume, and open-source publication. Interface design is delegated to implementation.

## Decision

Build one Rust desktop application using egui/eframe and an isolated libmpv adapter. Use libmpv's decoding, timing, audio, seeking, subtitle and render capabilities rather than implementing a playback pipeline from codec libraries. Compose the interface with eframe's glow backend as specified in [ADR 0002](0002-opengl-rendering.md).

Use Cargo with a committed lockfile and a pinned stable toolchain. Keep platform-specific file/window/runtime behavior behind adapters. Start with Windows x64 validation; future platform support requires its own evidence.

## Alternatives considered

- C++ with Qt/QML and libmpv: technically suitable and initially recommended, but the user chose Rust.
- Rust with a declarative UI such as Slint: viable direction, but the user selected egui/eframe.
- Direct FFmpeg integration: substantially increases responsibility for timing, audio, subtitles, rendering and device behavior beyond the product's initial goal.
- libVLC: an established alternative engine, but libmpv is the selected integration baseline.

## Consequences

The project owns native FFI and graphics lifecycle work, as well as UI styling and accessibility verification. Rust does not remove native decoder or driver failure modes. Broad upstream support still needs packaged-build testing. A clean egui interface needs deliberate visual implementation rather than default widget styling alone.

M0's dynamic adapter and upstream artifact in [ADR 0004](0004-m0-runtime-adapter.md) pass local acquisition/build/initialization checks. M1's [render/playback prototype](0005-m1-playback-lifecycle.md) also passes its local fixture gate. Open-source distribution requires an explicit project license and review of the actual bundle; see [third-party](../third-party.md).

## Verification required

Build a native window, load the approved engine, play video and audio, check the render/decoder path, and exercise replacement/shutdown before expanding the UI. Record measurements rather than claiming this stack is universally faster than another player.

## References

[Product scope](../product.md), [architecture](../architecture.md), [mpv overview](https://mpv.io/), and [eframe documentation](https://docs.rs/eframe/latest/eframe/).
