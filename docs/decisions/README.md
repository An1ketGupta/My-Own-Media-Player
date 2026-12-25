# Architecture decision records

Decision records capture context, alternatives, the selected direction and consequences. Operational details live in the current behavior documents. A later decision can supersede an earlier record without deleting its rationale.

## Records

| Record | Status | Date |
| --- | --- | --- |
| [0001: Native Rust stack](0001-native-rust-stack.md) | Accepted direction | 2026-12-01 |
| [0002: OpenGL composition](0002-opengl-rendering.md) | OpenGL parts superseded by 0021 | 2026-12-01 |
| [0003: Local persistence](0003-local-persistence.md) | Accepted; storage, migration and recovery checks passed | 2026-12-01 |
| [0004: M0 runtime adapter](0004-m0-runtime-adapter.md) | Accepted; local M0 build/native checks passed | 2026-12-01 |
| [0005: M1 playback lifecycle](0005-m1-playback-lifecycle.md) | Accepted; local playback/render/shutdown checks passed | 2026-12-02 |
| [0006: M2 interface ownership](0006-m2-interface.md) | Accepted; native checks passed; physical input, Narrator, 200% and mixed-DPI checks pending | 2026-12-02 |
| [0007: M3 track and subtitle ownership](0007-m3-tracks.md) | Accepted; native track/subtitle, font and generated PGS checks passed; real disc rips untested | 2026-12-02 |
| [0008: M4 queue, persistence and resume ownership](0008-m4-queue-persistence.md) | Accepted; native queue/storage/resume, drag, two-window and dialog checks passed | 2026-12-02 |
| [0010: Everyday controls, one shared window and global shortcuts](0010-everyday-controls.md) | Accepted; native feature checks passed | 2026-12-22 |
| [0011: Mini view, icon next to the clock and taskbar buttons](0011-window-controls.md) | Accepted; native checks passed | 2026-12-22 |
| [0012: Online lookups](0012-online-lookups.md) | Accepted; native checks passed | 2026-12-22 |
| [0013: Interface languages](0013-interface-languages.md) | Accepted; native checks passed, native-speaker review pending | 2026-12-22 |
| [0014: Sound and picture effects, passthrough and bookmarks](0014-effects-and-bookmarks.md) | Accepted; native checks passed, real receiver untested | 2026-12-22 |
| [0015: Playback engine without zvbi](0015-engine-without-zvbi.md) | Accepted | 2026-12-22 |
| [0016: Capsule interface, own window frame and Windows thumbnails](0016-capsule-interface.md) | Accepted | 2026-12-23 |
| [0017: The product is called Velour](0017-velour-name.md) | Accepted; silent upgrade from Hushframe passed, real account takeover open | 2026-12-24 |
| [0018: End the process once everything is saved](0018-closing-without-teardown.md) | Accepted; closing checks passed | 2026-12-24 |
| [0019: Prepare playback before the window](0019-faster-opening.md) | Accepted; behaviour checks passed | 2026-12-24 |
| [0020: Draw 4K with Direct3D](0020-direct3d-for-4k.md) | Superseded by 0021 | 2026-12-24 |
| [0021: Draw the whole window with Direct3D](0021-one-direct3d-window.md) | Accepted; local checks passed, one graphics chip tested | 2026-12-25 |
| [0022: Input before video frames](0022-input-before-frames.md) | Accepted; local checks passed, one graphics chip and 60 Hz tested | 2026-12-25 |

Accepted means a selected direction, not a benchmark result or a completed implementation.

## New records

Name records with an increasing four-digit number and a descriptive filename. Include title, date, status, context, decision, alternatives, consequences, verification required and links to affected documents. Use Proposed, Accepted, Superseded or Rejected; qualify an accepted direction when its prototype has not yet run.

Appropriate topics include switching the engine/UI stack, changing render ownership, adopting process isolation, adding an async runtime, changing persistent identity, or revising distribution strategy. Small refactors and routine widget choices do not need records.
