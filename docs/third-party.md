# Third-party dependencies and distribution

Status: Cargo.lock is resolved and the pinned native archive is acquired/initialized locally. M6 packaging generates the shipped Rust crate inventory, license texts and notices from the resolved graph ([package_windows.py](../scripts/package_windows.py), [M6 evidence](../verification/m6/README.md)). Every library inside the native engine is listed with its source revision and license in [components.json](../packaging/native/components.json), written with the license texts by [native_licenses.py](../scripts/native_licenses.py) ([ADR 0015](decisions/0015-engine-without-zvbi.md)). The earlier [native-inventory.json](../verification/m6/native-inventory.json) describes the engine in 0.1.0-alpha.1.

## Planned inventory

| Component | Purpose | Version / provenance state |
| --- | --- | --- |
| Rust toolchain and standard library | Build and application runtime foundations | Named 1.99.1 MSVC toolchain installed; local baseline and release build passed |
| egui / egui-winit / egui_system_font_provider | Native UI, its window input and fonts | =0.38.0; resolved in Cargo.lock |
| winit | Window and event loop | =0.30.13 |
| windows | Direct3D 11, DXGI and DirectComposition bindings | =0.62.2 |
| libmpv | Playback core and render API | Upstream 0.42.0-dev-gaf4a2cd74 x64 LGPL build, pinned by checksum in the runtime manifest ([ADR 0015](decisions/0015-engine-without-zvbi.md)) |
| Rust libmpv adapter/bindings | Client/render FFI | Small application-owned dynamic adapter; libloading =0.9.0; see ADR 0004 |
| FFmpeg libraries | Container and codec implementation used by the engine | Revisions in [components.json](../packaging/native/components.json); options in the package's notices |
| libass and font/render dependencies | Subtitle composition | Revisions in [components.json](../packaging/native/components.json) |
| rusqlite / SQLite | Persistent local state | rusqlite =0.43.0 with `bundled` SQLite (libsqlite3-sys 0.40.0 resolved in Cargo.lock), M4 storage repository |
| Serde / TOML implementation | Preferences | Serde =1.0.228 used for runtime records; toml =1.2.3 for M4 preferences |
| serde_json / sha2 / thiserror | Runtime records, integrity and typed failures | =1.0.157 / =0.10.9 / =2.0.21 in Cargo.toml (raised from 2.0.18 for rusqlite 0.43); resolved inventory pending |
| tracing and subscriber/rotation implementation | Local diagnostics | tracing =0.1.44; subscriber =0.3.23; bounded application-owned rotation worker |
| File dialogs / platform directories | Desktop integration | directories =6.0.0; windows-sys =0.61.2 for the native file dialog/cancellation adapter, resolved in Cargo.lock |
| Fonts and icons | Product assets | M2 uses built-in Ubuntu Light/Hack and egui's small logo subset with system fallback. [Font notices](../packaging/fonts/README.md) are retained. Transport/music icons use application-owned vector geometry; full release inventory remains pending |
| NSIS | Windows installer | NSIS 3.13 builds the per-user installer with the zlib compressor, so the stub, plugins and compressor embedded in the setup executable are zlib/libpng-licensed (the CPL-1.0 LZMA module is not used) ([ADR 0009](decisions/0009-m6-release-identity.md)) |
| winresource | Build-time icon/version resource | =0.1.34 (MIT), build dependency only, default features off |

This inventory is intentionally not a license declaration for unselected versions. Generate the resolved inventory from actual manifests, lockfiles and native build artifacts.

The exact native download URL, SHA-256, header and source/build references are in
[packaging/mpv-runtime.json](../packaging/mpv-runtime.json). [ADR 0004](decisions/0004-m0-runtime-adapter.md)
records selection limits. Setup preserves archive contents and records measured DLL hashes only
after successful acquisition. Do not replace unknown native dependency versions/license texts with
the top-level mpv version or treat upstream's LGPL label as a completed redistribution review.

## Project license decision

The owner selected **GPL-3.0-or-later** on 2026-12-02. [LICENSE](../LICENSE) holds the canonical GNU text, `Cargo.toml` declares it, and [ADR 0009](decisions/0009-m6-release-identity.md) records the decision. The bundled libmpv/FFmpeg build is LGPL-3.0-or-later (FFmpeg `--enable-version3`), which is compatible with a GPL-3.0 program, and it stays a separate, replaceable DLL. Each package ships `THIRD_PARTY_NOTICES.txt`, the full license texts and the FFmpeg configure line embedded in the DLL.

mpv's own [copyright documentation](https://github.com/mpv-player/mpv/blob/master/Copyright) describes a default GPLv2-or-later build and a conditional LGPL build path. Its configuration flag alone is not a blanket license grant for every component. The permissive license on an API header or Rust wrapper does not determine the whole playback engine's license.

FFmpeg's applicable terms also depend on the build configuration and linked components; use its [official legal page](https://ffmpeg.org/legal.html) and the selected build's records. The purpose of this document is to track the actual artifacts and their terms; it does not assume every available binary can be redistributed together.

## Per-dependency records

For every direct and transitive native dependency and each bundled asset, record:

- Name, exact version or source commit, origin URL, artifact SHA-256 and acquisition date.
- Target architecture, build toolchain and relevant configure/link flags.
- Applicable license identifiers and full required license/notice texts.
- Local changes, patch references and matching source/build instructions.
- Static/dynamic linking and whether it is bundled or an explicit platform prerequisite.
- Redistribution/source obligations and how the release satisfies them.

Rust crate license metadata helps discovery; check shipped files and the actual dependency graph. Native dependencies must be inventoried separately from Cargo.lock.

## Update policy

Pin source/native artifacts, review release notes and relevant security fixes, update the inventory, then repeat ABI, rendering, decode, subtitle and package smoke checks. Keep one known working engine bundle per application release. Do not download an unpinned latest DLL at app startup.

Reassess licenses and source availability when build flags or transitive dependencies change. Record why a wrapper or binary source was selected in a decision record when its maintenance, safety or distribution properties affect the architecture.

## Release materials

Before a distributable release exists, generate a human-readable notices file, full applicable license texts, a resolved dependency inventory/SBOM in a standard format, and corresponding-source access/materials where required. These are release outputs and are not fabricated here without an actual bundle.

See [releasing](releasing.md) for placement and [references](references.md) for primary sources.
