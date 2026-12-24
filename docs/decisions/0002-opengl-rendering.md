# ADR 0002: Compose video through the OpenGL render API

Date: 2026-12-01. Updated: 2026-12-02. Status: Accepted; local M1 software/Auto render prototype passed. [ADR 0005](0005-m1-playback-lifecycle.md) records the concrete lifecycle and [M1 evidence](../../verification/m1/README.md) records results. Full DPI/context-loss and release performance checks below remain M2/M5 work. 4K files are drawn with Direct3D since [ADR 0020](0020-direct3d-for-4k.md).

## Context

Video and egui controls need to share the same window with reliable overlays, resizing, fullscreen and DPI behavior. Video output, GPU rendering and hardware decode are related but separate parts of the pipeline. Avoid introducing CPU-frame copies purely to connect the UI to the engine.

## Decision

Explicitly select eframe's glow/OpenGL renderer and integrate libmpv's OpenGL render API through an egui custom paint callback. The UI/graphics thread owns the render context; an engine worker handles normal client commands/events. A native frame notification signals that rendering work is available, rather than drawing immediately in a native callback.

Use the pinned API's documented initialization/current-context/destruction contracts. Start with a straightforward framebuffer-based integration. Do not enable advanced render-control modes or swap-timing claims before the event/render schedule can satisfy them. The [architecture](../architecture.md) defines ownership and lifecycle.

## Alternatives considered

- Native child-window embedding: simpler for some Windows use cases but complicates overlapping controls, focus and future platform behavior.
- CPU-rendered RGBA frames uploaded as textures: easy to reason about superficially but adds memory bandwidth, conversion and ownership costs.
- A wgpu-first composition path: would require proven compatible native render or interop support for the selected engine version; avoid adding that bridge before the simpler selected path is tested.
- Dedicated offscreen render thread and shared texture/context: possible later optimization, with additional synchronization and resource-sharing complexity.

## Consequences

GL state, framebuffer geometry, clipping, orientation, context loss and shutdown are explicit engineering responsibilities. Never assume a current context outside the render lifecycle. UI painting cannot wait on a worker while the worker is waiting for rendering. Idle operation needs controlled repaint scheduling.

This design does not guarantee zero-copy decode, D3D11 decoder interop, native HDR output or a performance advantage on every GPU. Those are separate measured capabilities. Future Linux/macOS support may require revised lifecycle or rendering decisions.

## Prototype acceptance

1. Render a baseline video with correct aspect, orientation and overlay controls.
2. Resize and move across 100/150/200% DPI without stale dimensions or cropping.
3. Pause, seek and switch files without rendering stale media or blocking input.
4. Prove software decode; evaluate Auto and record the active decoder/interop path.
5. Minimize/restore without a busy loop, then resume visible rendering correctly.
6. Close during initialization/loading/playing and verify resource/callback teardown.
7. Collect first-frame, seek, CPU and memory baselines.

If the path fails these gates on target hardware, record the cause and revise this decision with evidence before building around it.

## References

[libmpv embedding guidance](https://github.com/mpv-player/mpv-examples/blob/master/libmpv/README.md), [render header](https://github.com/mpv-player/mpv/blob/master/include/mpv/render.h), [OpenGL header](https://github.com/mpv-player/mpv/blob/master/include/mpv/render_gl.h), and [egui custom callback](https://docs.rs/egui_glow/latest/egui_glow/painter/struct.CallbackFn.html).
