# ADR 0014: Sound and picture effects, passthrough and bookmarks

Date: 2026-12-22. Status: Accepted; native checks are recorded in
[effects evidence](../../verification/effects-and-bookmarks.md). Passthrough to a real receiver is untested.

## Context

The owner asked for eight more areas that VLC has. The pinned engine is an LGPL build, so several filters
that players usually use for this (sofalizer, bs2b, rubberband, hqdn3d, eq) are missing from it.

## Decision

- **Filters in the build:** `crossfeed` for headphones, `extrastereo` for width, `aecho` for the room,
  `atadenoise` for noise, and the engine's own pitch, sharpen, deband and color properties.
- **Filter text** is built only from fixed names and bounded numbers in `effects.rs` and `adjust.rs`.
  Settings files hold choices, never filter text.
- **Scope:** sound effects and passthrough describe the listener's equipment, so they are saved for all
  files. Picture changes, stereo mode and pitch usually correct one file, so the next file starts normal.
- **Passthrough gives way** to any change that needs decoded sound. A refusing device otherwise leaves an
  audio file waiting forever, so the worker falls back after two seconds.
- **Deinterlacing is automatic** by default, because it only touches frames marked as interlaced.
- **Bookmarks** are a table in the existing database, linked to the media record by path. They are created
  on purpose, so clearing history keeps them.
- **Second write after picture changes:** the engine's renderer can miss the last of several values changed
  together and keep the older one. The worker follows each change with a write too small to see, which
  refreshes it.

## Alternatives

- **A GPL engine build:** has more filters but changes the runtime, its notices and its verification.
- **`nlmeans` or `fftdnoiz` for noise:** measured at 2 and 16 frames per second in 4K.
- **Bookmark files beside the media:** would write into the user's folders.

## Consequences

- Schema version 2: an older app version refuses the upgraded database instead of changing it.
- Noise reduction and flips run in main memory. On systems where the decoder keeps frames on the graphics
  card, frames are copied back while such a filter is on. That path could not be tested on this machine.
- Headphone mode is a simple crossfeed, not measured head-related filtering.
