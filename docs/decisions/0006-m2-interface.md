# ADR 0006: M2 interface and transport ownership

Date: 2026-12-02. Status: Accepted; local automated checks are recorded in
[M2 evidence](../../verification/m2/README.md), with manual desktop acceptance still pending.

## Context

The M1 render/lifecycle proof had path entry and basic transport. M2 needs a product interface,
native file selection, volume/mute/speed, fullscreen, keyboard focus and quiet idle behavior.
Tracks belong to M3; multi-file queue, persistent preferences and history belong to M4.

## Decision

Keep the M1 current-context render bridge and engine worker. Widgets enqueue typed actions for the
logic pass; they perform no filesystem/database/native command calls while painting. The worker
validates transport ranges, coalesces settings, captures desired settings before each load and
publishes confirmed native values separately. A rejected optional transport command reports a
recoverable warning without turning a loaded file into a failed load.

Use the already resolved Windows bindings (`windows-sys` 0.61.2) for a single-file native picker.
All native calls, pointers and cancellation remain in the engine adapter's audited native boundary.
The dedicated picker thread owns UTF-16 buffers and its native window; normal application state
contains neither HWNDs nor raw pointers. App destruction posts cancellation to that thread's own
windows and joins it. The dialog does not change the working directory or add Windows recent files.
The window is unowned; the app suppresses global shortcuts and duplicate pickers while it is open.
File > Open path remains available as an alternative. Other desktop platforms have a recoverable
picker-unavailable result until their dedicated platform work.

Implement pure overlay timing/transport validation apart from widgets. Paused/audio/focused/menu/
drag/message states pin controls. Active video uses one hide deadline and a bounded fade; empty
and paused states have no application polling timer. Settings are clearly session-only in M2.
One app panel is open at a time, making Esc ordering deterministic before leaving fullscreen.

Explicit developer verification modes may schedule scripted input, collect bounded observations
and read back app-owned pixels. Ordinary sessions do none of this. Store capture/report files only
after graphics teardown/worker join. Native callback and core ownership contracts stay unchanged.

## Alternatives and consequences

A new file-dialog crate was considered, but registry downloads were unavailable in the session.
The cached Windows bindings avoid another subsystem or async runtime. The small native adapter
requires explicit unsafe review and Windows-specific cancellation checks. This does not advertise
Linux/macOS file-picker support. Persisting a separate M2 settings format was rejected because M4
already owns the authoritative TOML/SQLite concurrency and recovery contract.

Raw egui input tests and application screenshots are reproducible evidence of the app input/render
path. They cannot establish OS keyboard layout, actual screen-reader output or monitor migration.
Those checks remain explicit in the M2 acceptance record and the [test strategy](../testing.md).
