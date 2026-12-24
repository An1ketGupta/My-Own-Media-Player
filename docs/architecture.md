# Architecture

Status: M0/M1 build, native playback and OpenGL lifecycle checks passed locally. The worker, generation-aware reducer and render bridge are implemented; the M2 core product UI, M3 tracks and M4 storage worker, queue and resume are implemented ([ADR 0008](decisions/0008-m4-queue-persistence.md)). Native interface checks and remaining desktop acceptance are recorded in [M2 evidence](../verification/m2/README.md). See [M1 evidence](../verification/m1/README.md) and [ADR 0005](decisions/0005-m1-playback-lifecycle.md).

## System boundary

One native Rust process owns a window, a single libmpv core, an OpenGL render context, a player controller, and a local storage worker. libmpv handles decoding, audio output, media timing, video presentation content, and subtitle composition. The application handles UI, queue policy, preferences, history, file selection, packaging, and user-visible errors.

Use [ADR 0001](decisions/0001-native-rust-stack.md), [ADR 0002](decisions/0002-opengl-rendering.md), and [ADR 0003](decisions/0003-local-persistence.md) for rationale.

```mermaid
flowchart LR
    Input[File dialog / drop / CLI] --> UI[egui UI]
    UI --> Controller[Typed controller / state reducer]
    Controller --> Worker[Engine worker]
    Worker --> MPV[libmpv core]
    MPV --> Audio[Audio device]
    MPV --> Render[libmpv renderer: OpenGL, or Direct3D for 4K]
    Render --> Surface[eframe glow paint callback]
    Worker --> Events[Owned event messages]
    Events --> Controller
    Controller --> Storage[Storage worker]
    Storage --> DB[(SQLite)]
    Storage --> Config[TOML preferences]
    Controller --> UI
```

## Proposed module structure

| Path under `src/` | Responsibility |
| --- | --- |
| `main.rs` | Startup, platform initialization and top-level error handling |
| `app.rs` | eframe integration, input dispatch and repaint coordination |
| `ui/` | Layout, controls, accessibility labels and visual tokens |
| `controller/` | State reduction, commands, queue policy and load sequencing |
| `engine/` | Safe libmpv adapter, native loading, commands and event translation |
| `engine/ffi.rs`, `engine/ffi/playback.rs` | Implemented isolated unsafe bindings, client events, OpenGL bridge and native lifetimes |
| `engine/ffi/direct3d.rs` | Direct3D device and the texture it shares with OpenGL, for 4K files |
| `render/` | Possible future extraction; current-context rendering/cleanup currently stays inside the engine FFI boundary |
| `storage/` | SQLite repository, migration runner and TOML persistence |
| `media/` | Native path identity, track models and local playlist parsing |
| `tracks.rs` | Implemented M3 track labels, selection policy, delay clamping and bounded sidecar matching; may move under `media/` |
| `queue.rs`, `resume.rs`, `playlist.rs` | Implemented M4 queue policy, resume rules and M3U/M3U8 parsing/export; pure, no I/O |
| `storage.rs`, `preferences.rs`, `persistence.rs` | Implemented M4 SQLite repository, TOML preferences and the bounded storage worker; may move under `storage/` |
| `adjust.rs`, `shortcuts.rs`, `media_files.rs` | Implemented picture/sound/subtitle values, shortcut commands and chords, and bounded folder scanning; no UI or engine access |
| `effects.rs` | Implemented sound settings, presets and the bounded engine filter text built from them |
| `app_effects.rs` | Implemented sound, color and bookmark menus and panels |
| `app_features.rs` | Implemented everyday controls, their menus and panels |
| `engine/ffi/tray.rs`, `engine/ffi/taskbar.rs`, `engine/ffi/com.rs` | Implemented icon next to the clock (own thread and hidden window), taskbar preview buttons on the window's thread, and shared COM method-table calls |
| `online.rs`, `engine/ffi/web.rs` | Implemented online lookups: one lazily started thread, typed jobs and replies, and the WinHTTP adapter ([ADR 0012](decisions/0012-online-lookups.md)) |
| `engine/ffi/hotkeys.rs`, `engine/ffi/instance.rs` | Implemented global shortcut thread and the pipe that hands files to an open window |
| `platform/` | Platform paths, file dialogs, fullscreen and loader differences |
| `diagnostics/` | Local logging, engine metadata and benchmark markers |

Use one Cargo application package. M0's library target shares testable foundation code between the GUI and headless engine check; it is not a separate package/service. No service backend or async runtime is introduced.

## Thread and ownership model

| Owner | Work | Restrictions |
| --- | --- | --- |
| UI / OpenGL thread | egui state, pure controller reduction, painting and graphics resource lifecycle | No blocking engine, database or filesystem work |
| Engine worker | Own normal libmpv client interaction, consume commands, drain events, publish snapshots | No OpenGL render calls |
| Storage worker | One SQLite connection, migrations, history, playlist and preference writes | No UI or render access |
| Native callbacks | Signal engine wake or request a UI repaint through a lifetime-safe notification bridge | No reentrant engine calls, waits, rendering, allocations with unbounded work, or unwinding into C |

The renderer references the engine through an internal, lifetime-controlled handle. The core outlives its render context. Render callbacks never acquire a lock held while another thread calls a potentially blocking client API.

The engine worker uses a bounded channel plus notification for command arrival and a wakeup callback for engine events. Drain libmpv events until empty after a wake; do not assume one wake equals one event. Copy event data into owned Rust values before requesting the next event. Base exact API use on the matching pinned [client header](https://github.com/mpv-player/mpv/blob/master/include/mpv/client.h).

## Commands and event contracts

UI actions produce typed intents, such as `OpenMedia`, `SetPaused`, `SeekAbsolute`, `SetVolume`, `SelectAudio`, `SelectSubtitle`, `AddSubtitle`, and `Stop`. Keep these application types independent of raw C values. Every asynchronous engine command has a request ID and a completion/error path.

A controller-assigned load generation increases for each requested media item. Serialize load/replace commands and use command replies plus engine file lifecycle events to identify the active load. Native file events are not automatically tagged with application generations. The adapter must map them using the pinned engine's identifiers where available and serialized load bookkeeping. A delayed property update cannot set the new item's duration, position, or resume record.

Maintain an immutable, owned view snapshot: media identity, load generation, phase, paused/buffering flags, position, optional duration, seekability, volume, tracks, selected IDs and last error. UI code reads snapshots; it does not poll native properties while painting.

Initial command capacity is 128. Coalesce pending seek/volume changes by generation and property. If full, surface a busy result for non-coalescible user actions; do not block the UI. Never discard quit/stop or a file lifecycle/error event silently. Use a separately latched shutdown signal. Share replaceable progress snapshots separately from an ordered lifecycle channel; the worker may wait on that channel only outside native callbacks. Drain it while awaiting lifecycle acknowledgements.

## Rendering integration

Use eframe's `glow` backend explicitly. Create libmpv's OpenGL render context with eframe's current context and function resolver, then draw the video through an egui custom paint callback before transport overlays. See the [eframe documentation](https://docs.rs/eframe/latest/eframe/) and [callback API](https://docs.rs/egui_glow/latest/egui_glow/painter/struct.CallbackFn.html).

The render bridge translates logical viewport coordinates to framebuffer pixels, respects clipping, preserves letterboxing, handles framebuffer orientation, and restores shared GL state. It must not assume framebuffer zero, unit pixel scale, or an always-visible window. Render updates request repaint; paused/empty windows repaint only for actual state, input, or bounded timers. Audio-only progress can refresh at 4 Hz while visible.

For a 4K file the render context is a Direct3D one, and its picture reaches OpenGL as a shared texture. The worker asks for the change between opening a file and choosing its tracks; the UI thread makes it. See [ADR 0020](decisions/0020-direct3d-for-4k.md).

Rendering owns no file selection, queue logic, or persistence. Avoid CPU RGBA frame readback as the playback pipeline. Hardware decoding and rendering are separate capabilities: OpenGL rendering does not prove a zero-copy decoder path or hardware decoding. Confirm the active mode through engine diagnostics.

Use the current-context and destruction contracts in the pinned [render header](https://github.com/mpv-player/mpv/blob/master/include/mpv/render.h) and [OpenGL header](https://github.com/mpv-player/mpv/blob/master/include/mpv/render_gl.h). Detailed prototype acceptance is in [ADR 0002](decisions/0002-opengl-rendering.md).

## Initialization

1. Resolve local app paths and start bounded diagnostics. Read preferences on a worker before playback; an unusable preferences file falls back to defaults with a recoverable message.
2. Open storage, enable foreign keys, migrate supported schema versions, or enter temporary history-disabled mode on failure.
3. Resolve an approved libmpv library path, retain the loaded library for all handles' lifetimes, check the client API, and create the core.
4. Apply explicit app defaults before engine initialization, including no external user config/scripts and app-owned input/OSD policy.
5. Start client event handling and observers. In a current eframe GL context, create the render context and notification bridge.
6. Signal readiness. Only then load startup file arguments and begin playback.

Steps 2 to 4 run on their workers while the window is being created, and the saved place of a file named at launch is looked up at the same time. The sound device starts after the first picture. See [ADR 0019](decisions/0019-faster-opening.md).

M0 selects a small libloading-based adapter and the upstream libmpv-2.dll artifact in [ADR 0004](decisions/0004-m0-runtime-adapter.md). Its core remains explicitly non-Send/non-Sync and worker-owned. M1's internal shared surface references that retained core under the teardown protocol in [ADR 0005](decisions/0005-m1-playback-lifecycle.md). The callback creates the renderer before startup media is dispatched. Serialized asynchronous commands and native playlist-entry IDs map file events to generations; confirmed position/pause/decoder/audio properties are sampled on the worker at 4 Hz during playback. Stop and shutdown have independent atomic latches. The UI reads owned Rust snapshots.

## Shutdown

An ordinary close saves everything and then ends the process without the teardown below, unless a snapshot is still being written: see [ADR 0018](decisions/0018-closing-without-teardown.md). The teardown applies to developer checks, to that case, and to restarting the engine.

Stop accepting new intents; preserve the latest eligible resume snapshot and queue draft. Stop playback through the worker and continue servicing required events and render work during shutdown. Detach native notifications and quiesce their users while retaining callback storage. Free the render context while its owning GL context is current and the engine still exists. Confirm render teardown before terminating/destroying the core and joining the engine worker. Release callback storage and the dynamic library only when native access has ended. Flush storage on its worker and close it last.

The implementation must establish a concrete happens-before relationship for each step. Test close during loading, playback, seeking, initialization failure, and device/context loss. Never solve a shutdown stall by freeing live userdata or detaching an owner thread. Report and diagnose bounded shutdown timeout; retain safety over an unsafe forced teardown.

## Data and failure boundaries

The [data model](data-model.md) owns identity and schema rules. Database work cannot pause playback; failed writes produce a history-disabled message and allow an in-memory queue. UI settings apply only after validation. Preferences are written atomically, with a last-known-good backup.

Native decoder crashes can terminate this in-process design; it does not provide process isolation. Catching a Rust panic does not recover a crashed native core. A helper-process engine is a possible later architectural change if crash-isolation requirements justify its graphics and IPC cost.

## Portability and open questions

Keep native paths and window/load abstractions behind `platform/`. Avoid Win32 identifiers in product state. macOS OpenGL lifecycle and distribution, Linux display servers, and platform decoder interop require separate prototypes before those platforms are advertised. Exact pinned versions, reference hardware, and license selection are tracked in the [documentation index](index.md).
