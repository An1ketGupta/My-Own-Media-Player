# Repository instructions

## Scope and present state

This repository implements a Windows-first, open-source media player. M0 and M1 are verified locally: locked builds, native setup, local video/audio, OpenGL composition, software/Auto decoding, transport, replacement and shutdown checks passed. See [M0 evidence](verification/m0/README.md) and [M1 evidence](verification/m1/README.md). M2 core interface is implemented, with local automated evidence in [M2 verification](verification/m2/README.md); a [desktop-controlled acceptance run](verification/manual-run-2026-12-02.md) covered keyboard, pointer, UI Automation names and 100/150/175% scaling; physical devices, Narrator speech, 200% and cross-monitor DPI remain pending. M3 tracks/subtitles are implemented with local evidence in [M3 verification](verification/m3/README.md); attached-font rendering, the audio-track output difference and a generated Blu-ray PGS fixture are now checked; real disc-ripped PGS tracks remain untested. M4 queue/persistence is implemented with local evidence in [M4 verification](verification/m4/README.md); native dialogs, pointer drag and two-window conflicts were exercised in the desktop-controlled run, and Explorer drop remains manual. M5 reliability/performance is complete locally: every budget passes on the reference machine and the codec/4K/subtitle matrix passes ([M5 verification](verification/m5/README.md)); observed A/V offset and a second machine remain. M6 Windows packaging is complete locally: the product is Velour under GPL-3.0-or-later, and the ZIP and per-user installer pass local package checks ([M6 verification](verification/m6/README.md)); a silent version-to-version upgrade passes locally; a separate clean-machine run and the interactive installer pages remain, and nothing is signed. The 0.1.0-alpha.1 preview was published on GitHub and its installer and ZIP were withdrawn on 2026-12-22; [Velour 0.1.0-alpha.3](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.3) and [0.1.0-alpha.4](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.4), which fixes lost clicks ([ADR 0022](docs/decisions/0022-input-before-frames.md)), were published on 2026-12-25 as unsigned pre-releases. The interface was replaced on 2026-12-23 by the Capsule design ([ADR 0016](docs/decisions/0016-capsule-interface.md)), with local evidence in [capsule interface](verification/capsule-interface.md); the owner moved, snapped and resized the window with a real mouse on 2026-12-25. The product was renamed from Hushframe to Velour on 2026-12-24 ([ADR 0017](docs/decisions/0017-velour-name.md)); older evidence keeps the earlier name. Keep authored code distinct from verified product behavior.

Read [product](docs/product.md), [architecture](docs/architecture.md), and the relevant behavior document before making an implementation change. Read [design](docs/design.md) for UI work and [playback](docs/playback.md) for player behavior.

## Agreed constraints

- Use Rust with egui on winit, Direct3D 11 with DirectComposition, and libmpv ([ADR 0021](docs/decisions/0021-one-direct3d-window.md)).
- Use SQLite/rusqlite for application state, Serde/TOML for preferences, and tracing for local diagnostics.
- Target Windows first. Keep domain logic and storage portable for future Linux/macOS support.
- Build local playback, subtitles, playlists, and resume before adding other product areas.
- Treat the design document as the visual specification. Product-facing copy should describe user actions, not rendering or library internals.
- Keep user media unchanged. Store app state in the platform's per-user application-data directories.

## Implementation rules

- Isolate unsafe FFI, raw pointers, native handles, and dynamic loading in the engine adapter.
- Document each unsafe operation's validity, ownership, lifetime, and threading assumptions.
- Own graphics resources on the window's thread, which alone uses the shared Direct3D device's drawing context. Follow the pinned libmpv headers' lifecycle requirements.
- Keep blocking I/O, database operations, and synchronous engine calls outside UI painting.
- A native callback may signal work; it must not block, unwind into C, render, or perform reentrant engine work.
- Keep command queues bounded, coalesce obsolete seeks and progress updates, and preserve important lifecycle/error events.
- Use typed messages and structured errors. Preserve Windows paths without lossy conversion in identity or persistence.
- Avoid panic-based handling for invalid media, missing files, unavailable tracks, and recoverable storage failures.
- Never execute media paths or subtitle text through a shell.
- Avoid adding an async runtime, network service, second playback engine, or large subsystem without a concrete product need and an updated decision record.

## Development and verification

Cargo.lock, the pinned Rust toolchain, MSVC/SDK and the private libmpv runtime are available on the development machine. The baseline below passes locally; see [development](docs/development.md) and record actual results after changes.

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
```

Dynamic loading means compilation and stub-based tests do not require libmpv. Actual engine checks require the acquired runtime described in [development](docs/development.md). An unavailable native dependency is not a passing engine test. Report what actually ran and what did not.

Use tests for consequential behavior: state transitions, stale events, resume rules, path identity, schema migrations, playlist parsing, FFI ownership, and rendering lifecycle. Use manual hardware checks for playback correctness, DPI, audio, fullscreen, and GPU behavior. Follow [testing](docs/testing.md).

For documentation-only changes, check relative links, code fences, consistency, and any executable specification examples. Do not invent test results.

## Documentation maintenance

- Keep one authoritative home for each behavior; link to it elsewhere.
- Update affected acceptance criteria, roadmap status, and the changelog when behavior or implementation status changes.
- Record significant architectural changes in `docs/decisions/` with context, decision, consequences, and status.
- Keep proposals, targets, measured results, and verified support visibly distinct.
- Do not fabricate project URLs, signing identities, license selections, release artifacts, or dependency versions.

## Collaboration and permissions

The owner has selected `https://github.com/An1ketGupta/Velour-Open_Source_Media_Player.git` as the project remote and authorizes routine commits and pushes of requested project work. Follow [incremental delivery](docs/development.md#repository-and-incremental-delivery): commit each small, coherent, verified change and push it before starting the next independent increment. Do not accumulate a milestone or session's work into one large commit or delayed push. Preserve unrelated work and report any blocked or unpushed commits explicitly.

Complete authorized local work and verification. Release publication, release artifact uploads, contacting others, changing repository visibility/settings, and changing system associations require authorization covering those actions. Routine local implementation choices and the authorized commit/push workflow do not require repeated confirmation. No sub-agent workflow is required by this file.
