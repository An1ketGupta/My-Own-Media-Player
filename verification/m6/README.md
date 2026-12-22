# M6 Windows release verification

Date: 2026-12-02. M6 is **complete locally**:

- Identity and license are decided.
- One bundle produces both the portable ZIP and a per-user NSIS installer, with notices, license
  texts and build provenance.
- The package checks pass on the development machine.

Nothing is signed. The 0.1.0-alpha.1 preview was published on 2026-12-22 ([below](#published-preview-2026-12-22)); it is
a later build than the one recorded under Artifacts. A run on a separate clean Windows machine, the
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

## Install destination regression (2026-12-07)

On the development machine the earlier preview installer accepted a folder with an unrelated
generated file under `runtime` and removed the file. The repaired installer refused the same
destination with exit code 2, preserved the file, and created no uninstall entry. A silent
reinstall from the previous installer to the repaired installer of the same preview version
preserved a populated test database byte-for-byte. The test playlist survived application startup
and the database survived silent uninstall. [Results](destination-check.json)

## Published preview (2026-12-22)

[0.1.0-alpha.1](https://github.com/An1ketGupta/My-Own-Media-Player/releases/tag/v0.1.0-alpha.1) was built from clean commit `154bbc9` and published as an unsigned GitHub
pre-release. Format, Clippy, tests and CI passed on that commit.

| File | SHA-256 |
| --- | --- |
| Hushframe-0.1.0-alpha.1-x64.zip | `f9347dde4f4890661e66424842ef236f7cd4fda88bebec6c55c37fa7964f6da7` |
| Hushframe-0.1.0-alpha.1-x64-setup.exe | `4cd0028affc0989918d0c2bc72807dd367e3bcee1953eb870a107dbb89d7a77c` |

The package checks ran twice on these files. The second run passed every check. In the first, the
newer-database warning was not recorded, although the database was unchanged; it appeared in three
targeted repeats and in the second run. Reading the code later showed that opening a file at startup
cleared the warning if saved data had loaded first. That is fixed for 0.1.0-alpha.2, and the package
check now fails without the warning. The published files were downloaded again without an account and match these hashes.

The installer and ZIP were deleted from the release on 2026-12-22, at the owner's request, because the engine contains
zvbi ([ADR 0015](../../docs/decisions/0015-engine-without-zvbi.md)). The release page and checksums remain.

## Next version, not published (0.1.0-alpha.2, 2026-12-22)

Built from the clean commit after `568e75c`, with the [new playback engine](../engine-0.42.0-dev.md).
This build has no OpenSubtitles app key, so it leaves online subtitles out (`online_subtitles: false`).
It is a test build; a release must be built again with the key.

| Check | Result |
| --- | --- |
| Package checks on the ZIP and installer | Pass, including the newer-database warning |
| Silent upgrade from the published 0.1.0-alpha.1 installer | Pass: a saved playlist was kept |
| Fresh user on this machine ([results](fresh-user-alpha2.json)) | Pass: no earlier Hushframe data, silent install, a video loaded on two launches, both closed normally, uninstall removed the program and kept the data |

The fresh-user run used an ordinary user terminal and moved existing data aside. This machine still has
developer tools, so it does not replace the clean-machine run. The interactive installer pages were
not exercised.

## Open

- **Clean machine:** run the [clean-machine acceptance](../../docs/releasing.md#clean-machine-acceptance)
  on a separate Windows 11 x64 install. This machine has developer tools, and Windows 11 Home has
  no Windows Sandbox.
- **Installer and package UI:**
  - The installer's interactive pages (license, components, directory, finish).
  - The uninstaller's "Also delete my settings…" option.
  - 100/150/200% DPI, fullscreen, native dialogs and file drop from the package.
- **Version-to-version upgrade:** silent upgrade passes on this machine (2026-12-03,
  [upgrade-check.json](upgrade-check.json), [verify_upgrade.py](../../scripts/verify_upgrade.py)):
  the 0.1.0-alpha.1 installer from this milestone, then a test-only 0.1.0-alpha.2 installer built
  from the current code with the version raised temporarily (not committed). The uninstall entry
  and executable report the new version, the engine initializes, the installer leaves the state
  files byte-for-byte unchanged, a playlist saved under the old version survives the new version's
  startup, and uninstall keeps user state. The script moves the person's own state aside and
  restores it. Still open: the same with the interactive installer pages, and on a clean machine.
- **Native SBOM:** partly addressed 2026-12-03. [native-inventory.json](native-inventory.json),
  generated by [native_inventory.py](../../scripts/native_inventory.py), records the DLL hash, the
  embedded mpv and FFmpeg build configurations, 17 components with versions taken from the
  strings they embed (for example mpv 0.42.0, FFmpeg git-2026-11-04-baa68e6, OpenSSL 3.6.5,
  libbluray 1.5.1, zlib 1.3.2.1) and 58 enabled components whose version is not embedded (for
  example libass, dav1d, HarfBuzz, FreeType, libplacebo). An authoritative list needs the
  upstream build's pinned dependency manifest.
- **Signing:** no signing identity exists. Each publication requires the owner's authorization.
