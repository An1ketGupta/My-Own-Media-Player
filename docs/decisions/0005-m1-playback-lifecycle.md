# ADR 0005: M1 worker, render surface and shutdown lifetime

Date: 2026-12-02. Status: Accepted; local M1 fixture and lifecycle checks passed.

## Context

M0's worker-owned dynamically loaded core needs real playback without synchronous client calls
in painting. libmpv's render context must share eframe's current OpenGL context and be destroyed
before its core/DLL. Native file events carry engine playlist-entry identifiers, not app generations.
Repeated opens/seeks and close during initialization must preserve those ownership guarantees.

## Decision

Extend the existing private adapter using the acquired v0.42.0 client/render headers. Keep normal
client commands, event draining, path validation and property reads on one worker. Copy native event
data before the next wait; release native property strings with the same DLL's mpv_free.

Use a capacity-128 Rust intent queue with replaceable pending opens and generation-specific
seek/pause coalescing. Admission uses try-locks; failed admission leaves the previous open intact.
Stop and shutdown have separate latches. Serialize asynchronous native commands through replies,
and serialize file loads through FILE_LOADED/END_FILE. Map START_FILE entry IDs to the pending
generation and reject obsolete reducer events. Publish replaceable progress independently of the
ordered capacity-128 setup/error channel. Explicitly fail on native event-queue overflow.

Sample confirmed progress at 4 Hz while playing. Recompute the playing state after sampling before
parking: unpause can change that state in the same iteration. Idle/paused operation parks until a
native wake or user intent; frame notifications request repaint. Client callbacks only unpark the
worker. Frame callbacks only notify repaint and contain panics. Neither callback calls the engine,
waits for work, renders or writes files.

Confirm pause even before a position exists. Under the snapshot lock, recheck the sampled
generation/Ready phase before publishing any property, including decoder/audio metadata: a new open
can arrive while worker-side native reads are in progress.

Create the render context in an egui glow callback before dispatching startup media. Retain the GL
symbol resolver in stable boxed storage through render-context destruction. The internal shared
surface contains native pointers only within the FFI module; graphics access is serialized and
checked against its creating thread. Render to a private physical-pixel RGBA8 framebuffer, then GPU
blit to egui's actual target with the viewport/clip. Preserve relevant shared GL state, aspect and
orientation. Do not enable advanced render control or claim swap/presentation timing.

On close, latch shutdown; App::on_exit unregisters render notifications and frees the render context,
framebuffer and texture with the correct context current. Release an atomic closed flag and wake
the worker. The worker services events/stops until render teardown is acknowledged, then detaches
client notifications and destroys the core before unloading the DLL. Stable callback storage outlives
native destruction. If no renderer was created, shutdown retires that state under the same graphics
lock. Join the worker outside painting. Never free graphics from an arbitrary Drop thread or detach
a live worker to conceal a timeout.

Normal playback has no CPU frame readback. An explicit developer verification flag permits one
application-owned GPU capture and bounded in-memory state sampling; disk output follows native
teardown/worker join. Generated fixtures and raw captures stay in ignored .build.

## Alternatives and consequences

- A dedicated GL thread/shared context adds cross-context synchronization; defer until measurements
  demonstrate a need. No async runtime, second engine or graphics backend is introduced.
- Directly calling client APIs from egui painting risks UI stalls and render/client deadlocks.
- Untagged events or independently concurrent load commands cannot reliably identify replaced files.
- CPU RGBA upload as the normal playback bridge adds avoidable copies. Auto on this machine reached
  d3d11va-copy; this is hardware decode with copying, not a zero-copy pipeline.
- Shutdown remains dependent on a healthy native library/driver. M1 tests do not prove recovery from
  arbitrary native crashes or context/device loss; those remain reliability work.

## Verification and limits

[M1 evidence](../../verification/m1/README.md) records 20 passing tests, three real playback exercises,
five timed close cases, correct framebuffer pixels/aspect, software/Auto diagnostics and the user's
picture/tone confirmation. The exercise caught a stale progress issue after unpause and now asserts
continued progress after a paused seek. [Initial measurements](../../benchmarks/results/2026-12-02-m1/README.md)
are readiness proxies and short resource samples. Cross-monitor DPI/fullscreen/accessibility,
additional GPU vendors, device loss, presentation latency, long-run budgets and package certification
remain M2/M5/M6 gates. This records the M1 architecture without claiming those later results.

The first-release contracts remain authoritative in [architecture](../architecture.md) and
[playback](../playback.md). This decision extends [ADR 0002](0002-opengl-rendering.md) and
[ADR 0004](0004-m0-runtime-adapter.md).
