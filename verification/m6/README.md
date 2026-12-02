# M6 Windows release verification

Date: 2026-12-02. M6 is **complete locally**:

- Identity and license are decided.
- One bundle produces both the portable ZIP and a per-user NSIS installer, with notices, license
  texts and build provenance.
- The package checks pass on the development machine.

Nothing has been published, uploaded or signed. A run on a separate clean Windows machine, the
installer's interactive pages, and a real version-to-version upgrade are still open; they are listed
below.

## Decisions

[ADR 0009](../../docs/decisions/0009-m6-release-identity.md) records:

- **License:** GPL-3.0-or-later, chosen by the owner; canonical text in [LICENSE](../../LICENSE).
- **Name:** Hushframe, with executable `hushframe.exe`.
- **Icon and version information:** an application-owned icon and a version resource.
- **Installer policy:** per user, no administrator rights, no file associations, user state kept
  on uninstall unless the person ticks removal.

## Artifacts (version 0.1.0-alpha.1)

Built by [package_windows.py](../../scripts/package_windows.py) from clean commit `6110ecf` (`dirty:
false` in [BUILD_INFO.json](BUILD_INFO.json)) with Rust 1.99.1 and NSIS 3.13.

| File | SHA-256 |
| --- | --- |
| Hushframe-0.1.0-alpha.1-x64.zip (60 MB) | `293fb7e8…5f81` |
| Hushframe-0.1.0-alpha.1-x64-setup.exe (60 MB) | `5d51583d…c638` |

[SHA256SUMS.txt](SHA256SUMS.txt) has the full hashes. The artifacts stay in the ignored `.build`
directory and are not committed.

**Bundle contents:**

- `hushframe.exe`.
- `runtime/mpv/libmpv-2.dll` and its acquisition receipt. The packaging script refuses to copy an
  engine file that does not match the receipt.
- `licenses/`:
  - The project GPL text and the engine's LGPL text.
  - The FFmpeg configure line embedded in the DLL.
  - Font notices.
  - License texts for all 188 shipped Rust crates, taken from the resolved normal dependency graph.
    16 crates were published without license files; for those the standard texts named by their
    SPDX metadata are written, with a note ([rust-crates.json](rust-crates.json)).
- [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt), `BUILD_INFO.json` (commit, toolchain,
  Cargo.lock hash, engine checksums) and a user `README.txt` ([source](../../packaging/README.txt)).

## Package checks ([package-checks.json](package-checks.json))

[verify_m6_package.py](../../scripts/verify_m6_package.py) ran against the artifacts above.

| Check | Result |
| --- | --- |
| ZIP extracted under `Portable Ünïcode 日本 test`, run from an unrelated folder with PATH reduced to System32 | Pass: the engine resolves beside the executable; `--check-engine` succeeds |
| Packaged playback of `clip ü.mp4` with `clip ü.srt` | Pass: Ready, playing (position 3.4 s), `d3d11va-copy`, external SRT selected |
| Engine folder removed | Pass: exit 1, "The playback components are missing. Reinstall Hushframe, or extract the complete download again, then retry." |
| Engine DLL corrupted (64 bytes overwritten) | Pass: exit 1, integrity message; nothing loaded |
| Future-schema database (`user_version` 999) | Pass: file byte-for-byte unchanged, newer-version warning shown, app ran and closed normally |
| Normal launch, closed with the window's close message | Pass: exit 0; state only in `%LOCALAPPDATA%\Hushframe`; bundle and working folder unchanged |
| Silent per-user install | Pass: 573 files in `%LOCALAPPDATA%\Programs\Hushframe`, Start menu shortcut, uninstall entry (HKCU), engine check and normal launch pass |
| Reinstall over an existing installation | Pass: saved state preserved byte-for-byte; engine check passes |
| Silent uninstall | Pass: executable, folder, shortcut and uninstall entry removed; user state kept |
| Privacy with the packaged executable ([privacy-packaged.json](privacy-packaged.json)) | Pass: no sockets, no listener contact, redacted log |

The privacy run passed the development runtime folder explicitly; the packaged runtime has the same
DLL hash.

## Open

- **Clean machine:** run the [clean-machine acceptance](../../docs/releasing.md#clean-machine-acceptance)
  on a separate Windows 11 x64 install. This machine has developer tools, and Windows 11 Home has
  no Windows Sandbox.
- **Installer and package UI:**
  - The installer's interactive pages (license, components, directory, finish).
  - The uninstaller's "Also delete my settings…" option.
  - 100/150/200% DPI, fullscreen, native dialogs and file drop from the package.
- **Version-to-version upgrade:** needs a second release; this run reinstalled the same version.
- **Native SBOM:** a per-library version list for the statically linked engine. Only the FFmpeg
  configure line and a few embedded version strings are known.
- **Signing and publication:** no signing identity exists. Publishing requires the owner's
  authorization.
