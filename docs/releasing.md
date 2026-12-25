# Windows release process

Status: M6 implements local packaging. [package_windows.py](../scripts/package_windows.py) builds the bundle, portable ZIP and NSIS per-user installer, and [verify_m6_package.py](../scripts/verify_m6_package.py) checks them ([M6 evidence](../verification/m6/README.md)). Two previews were published on GitHub. No signing setup or CI publisher exists.

## Outputs

Produce an x64 portable ZIP first, then a per-user Windows installer. The installer is built with NSIS 3.13 using its zlib compressor (zlib/libpng-licensed stub; see [third-party](third-party.md)). It installs per user into `%LOCALAPPDATA%\Programs\Velour` without administrator rights, adds a Start menu shortcut (desktop shortcut optional) and never changes file associations. The installer script is [velour.nsi](../packaging/installer/velour.nsi). The ZIP and installed application must use the same tested executable and engine bundle.

The ZIP is portable for distribution, but user state remains in the platform app-data directories. A fully self-contained portable-data mode is deferred. Linux/macOS packages have their own later acceptance gates.

The installer accepts a new or empty directory for the first install. Reinstall or upgrade in the registered Velour directory. Setup checks the destination before replacing bundle files, including when invoked silently. Where the app is installed under its earlier name, Hushframe, setup also offers to remove that installation ([ADR 0017](decisions/0017-velour-name.md)).

## Version and identity

The first preview version is `0.1.0-alpha.1`; semantic versioning follows. It was [published](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.1) on 2026-12-22 as a pre-release; its installer and ZIP were withdrawn the same day ([ADR 0015](decisions/0015-engine-without-zvbi.md)). 0.1.0-alpha.2 was built but not published. [0.1.0-alpha.3](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.3) was published on 2026-12-25, the first under the name Velour. 0.1.0-alpha.4 was built from commit `1757ebb` the same day for the owner's own use, with the fix for lost clicks ([ADR 0022](decisions/0022-input-before-frames.md)), and is not published. Its ZIP passed the package checks. Its installer was only tried as a silent upgrade from alpha.3 under another product name, because Velour was in use on the machine. [ADR 0009](decisions/0009-m6-release-identity.md) and [ADR 0017](decisions/0017-velour-name.md) settle identity: product **Velour**, executable `velour.exe`, publisher text "Velour contributors", an application-owned icon and the GPL-3.0-or-later license. These are recorded in Cargo metadata, the executable's version resource, the installer and the notices. Release artifact URLs are assigned only when publishing is authorized.

## Source and dependency provenance

Record app commit, clean/dirty status, pinned toolchain, Cargo.lock hash, target triple, build profile, native runtime version/source/flags/checksum, and dependency inventory. Pin engine assets by immutable version and hash. Preserve required corresponding-source and license materials with the release.

Reproducible inputs are required; bit-for-bit reproducible binaries are an additional objective to verify, not a claim made by using `--locked` alone. Build the release executable from the reviewed commit and do not replace its runtime bundle after testing without repeating native/package checks.

## Bundle layout

```text
Velour/
  velour.exe
  runtime/mpv/libmpv-2.dll, acquisition.json
  licenses/<third-party license texts and notices>
  THIRD_PARTY_NOTICES.txt
  BUILD_INFO.json
  README.txt
```

The engine is copied only after each file matches its acquisition receipt. `licenses/` holds the project GPL text, the engine LGPL text, the embedded FFmpeg configure line, font notices and one folder per shipped Rust crate (from the resolved graph). Include only approved runtime files. Do not include personal logs, test media, build credentials, debug dump files, or arbitrary DLLs from the developer machine.

## Release procedure

1. Resolve release identity/license and select the supported platform/media matrix.
2. Complete automated checks and native/manual verification from [testing](testing.md).
3. Build with pinned dependencies; assemble the approved native runtime and notices.
4. Generate build metadata, dependency inventory and SHA-256 checksums for distributed archives/installers.
5. Test the ZIP on a clean supported Windows machine from a directory with spaces/non-ASCII characters and with no globally installed mpv.
6. Build and test the installer, installation into a normal user location, launch, upgrade, rollback considerations and uninstall. `python scripts/verify_upgrade.py --old <previous setup.exe> --new <new setup.exe>` automates the silent upgrade path.
7. If signing is configured and authorized, sign through protected release credentials, then verify signature and final checksums. No signing identity exists yet.
8. Assemble release notes with actual features, known limits, verified codecs/platforms and evidence links, starting from the [previous text](release-notes.md). Update the changelog.
9. Publish only through the authorized repository/release workflow. Creating these docs does not publish or upload anything.

The package and upgrade checks start the app normally, so they rename your own data folders first and put them back
afterwards. Close the app before running them. Run `python scripts/test_verify_upgrade.py` to verify this on generated
data: a folder in use stops the check before any installer starts, and a failed check puts everything back.

## Clean-machine acceptance

- The app resolves its private runtime independent of the working directory or an unrelated mpv installation.
- Missing/corrupt/incompatible native components produce the documented loader failure flow where process startup permits it.
- Baseline video/audio/subtitle playback, file drop, queue save and resume work.
- User app-data directories are writable and no state is written into protected installation folders.
- 100%, 150% and 200% DPI, fullscreen, keyboard focus and native file dialogs work.
- A new install and an upgrade preserve existing compatible settings/playlists.
- Setup refuses a first install into an occupied directory before changing any files there.
- A future-schema database is preserved and reported, not overwritten by an older version.
- Uninstall removes installed application files and optional shortcuts. User state is retained unless the user explicitly selects removal.
- File associations are opt-in through Windows-supported mechanisms; the installer never silently takes over defaults.
- No network request or automatic engine download is required for ordinary playback.

## Signing, updates and rollback

Signing is optional for development previews and should be explicitly described in release notes. Never claim an unsigned package is signed or hide identity warnings by instructing users to disable OS protection. Production signing requires an owned identity and secure credential handling.

Automatic updates are deferred. Ship complete versioned bundles; do not silently replace a loaded engine DLL. Schema migrations can prevent an older app from reading newer state, so retain pre-migration backups and document supported downgrade behavior. Rolling back binaries alone does not roll back the database.

## Release evidence

Keep exact commands/results, fixture matrix, benchmark reports, screenshots, clean-machine observations, native inventory, license records and final artifact hashes under the versioned verification directory described in [testing](testing.md). No placeholder result counts as a release pass.
