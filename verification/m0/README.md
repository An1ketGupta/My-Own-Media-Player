# M0 verification — completed locally

Date: 2026-12-02. M0's locked Windows build, native initialization and setup/error desktop gates
passed on the development machine. At M0 completion, M1 had only a tested lifecycle reducer.
Subsequent playback/render results are recorded separately in [M1 evidence](../m1/README.md).

## Build environment

- Windows 11 Home Single Language x64, build 10.0.26300.
- Rust/Cargo 1.99.1, named MSVC toolchain installed with rustfmt/Clippy.
- Microsoft Visual Studio Build Tools 2022 17.14.45; MSVC tools 14.44.35207, linker 14.44.35230.
- Windows SDK 10.0.26100.0 installed. No automatic reboot or file-association change performed.
- NVIDIA RTX 4060 Laptop driver 32.0.16.1664 and Intel UHD driver 32.0.101.7026 inventoried.
  This is an inventory, not hardware-decoding certification.
- Cargo.lock resolves 389 packages. SHA-256:
  `937d9f4f790a182ea4bb03e4b87205e209eb6c97c1c32a95d866c8099a049ab1`.

## Checks and actual outcomes

| Check | Outcome |
| --- | --- |
| Exact compiler and minimal MSVC executable link | Pass |
| cargo fmt --all -- --check | Pass |
| cargo clippy --workspace --all-targets --locked -- -D warnings | Pass |
| cargo test --workspace --locked | Pass: 11 M0 tests, then 14 total after M1 lifecycle tests |
| cargo build --release --locked | Pass |
| Missing runtime, headless | Expected exit 1 and actionable diagnostic |
| Real runtime, headless | Initialized/destroyed mpv v0.42.0, client API 2.6; exit 0 |
| Native ready window | Launched with glow; Windows accessibility exposed “Setup complete” |
| Native missing-runtime window | Correct explanation and Retry setup action exposed |
| Retry | Invoked the actual button through Windows accessibility |
| Orderly window close | Ready and error windows exited within the 5-second observation bound |
| PowerShell syntax and local Markdown links/fences | Pass |

The bootstrap verification script retained per-command output and JSON under ignored
`.build/m0-verification/93a205f7085b460190182e94b725834d/`. Source and local inputs are pinned;
no clean-machine release certification or hosted CI run is claimed. No Git remote/publication
identity exists, and nothing was uploaded.

## Native provenance

The selected upstream archive and DLL hashes, contents and header API inspection are recorded in
[bootstrap evidence](bootstrap-2026-12-02.md). The acquired header matches API 2.6. Microsoft dumpbin
inspection found Windows system/UCRT imports, with no separate FFmpeg DLL imports. Archive license
materials are retained locally. Complete transitive source/license redistribution review remains an
M6 release requirement; local development acquisition does not approve redistribution.

## Limits and next milestone

These are limits of the M0 checks. Later M1 results are linked above; they do not turn the
foundation-only observations below into playback or performance tests.

Desktop readiness/error/retry/close was observed through Windows accessibility. This is not full
visual, screen-reader, DPI or GPU verification. A screen capture was occluded by another window and
was discarded; it is not evidence. Idle/performance budgets, render-context lifecycle, actual sound,
media fixtures, replacement races and hardware decode require M1 and later gates.

M1's pure reducer now rejects obsolete A→B→C events, ignores late events after stop/shutdown and
validates unknown/non-finite timestamps. These were the initial M1 checks; the later native
integration and playback results are in the M1 record linked above.

See [development](../../docs/development.md) for reproducible commands and the
[earlier history](restricted-session-history.md) for the resolved sandbox/download failures.
