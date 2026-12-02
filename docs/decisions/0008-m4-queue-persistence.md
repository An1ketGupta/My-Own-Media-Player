# ADR 0008: M4 queue, persistence and resume ownership

Date: 2026-12-02. Status: Accepted; local native checks are recorded in
[M4 evidence](../../verification/m4/README.md). Pointer drag reordering, two simultaneous
windows and the native multi-select/save dialogs still need manual confirmation.

## Context

M4 adds a multi-item queue, saved playlists, M3U/M3U8 import and M3U8 export, recent history,
video resume and persisted settings. [ADR 0003](0003-local-persistence.md) chose SQLite for state
and TOML for preferences. M4 must apply that choice without letting storage block painting or
playback, and without changing user media or another window's saved state.

## Decision

The application owns queue order and next-item policy (`queue.rs`). The engine still holds one
item at a time, opened with `loadfile ... replace`, so two playlist systems never advance at
once. Each open returns the generation that owns the active entry. Natural end, load failure and
the first Ready observation are matched to that generation once, so a late event from a replaced
item cannot advance or mark the wrong entry.

A dedicated storage thread (`persistence.rs`) owns the SQLite connection and the preferences file.
The UI sends typed requests over a bounded channel (256) with `try_send` and polls replies. The
worker drains each batch and coalesces queue, preference and per-file progress saves to the newest
state. Resume lookups, file-identity reads (size and modification time), playlist import/export
and history clearing all happen there. Dropping the handle sends a shutdown marker; queued saves
are written before the thread exits.

`storage.rs` embeds the schema from the [data model](../data-model.md) as migration 1 and tracks it
with `user_version`. A newer schema, a corrupt file or a failed migration leaves the file untouched
and the app continues with an in-memory store and a recoverable message. Media identity is the
platform plus the native path bytes (UTF-16LE on Windows), never display text. Saved playlists and
the queue draft carry revisions. A stale write returns a typed conflict instead of overwriting.
The queue then stops saving and the queue panel offers to load the other queue or keep this one.

`preferences.rs` validates each key and falls back per key, reporting rejected keys. It ignores
unknown keys and never overwrites a newer schema. Saves merge changed fields against the latest
file, keep a `.bak` copy of the last valid file, set aside an unreadable file before replacing it,
and replace atomically through a synced sibling temporary file. Saves are throttled to one per
750 ms, plus a final flush on close.

Resume follows [playback](../playback.md#resume-playback). The worker returns a stored point only
when the file's size and modification time still match. The engine applies it after FILE_LOADED,
once duration, seekability and video are confirmed, by issuing the seek before the unpause. The
snapshot reports the applied position so the UI can offer Start over. Progress is captured at most
every 5 seconds while playing, and immediately on pause, stop, replacement, removal of the active
entry and close.

Developer verification modes (`--verify-session`, `--verify-interface`) use in-memory storage
unless `--data-dir` names an isolated directory, so tests never read or change the person's state.

## Alternatives and consequences

Letting libmpv own a playlist would have duplicated next-item policy and complicated stale-event
filtering. Synchronous storage calls from the UI were rejected even though SQLite is fast, because a
locked or slow disk would stall painting. Coalescing means intermediate positions and queue states
can be skipped; only the newest matters. A second window keeps working, but its queue is not
saved after a conflict until the person chooses.
