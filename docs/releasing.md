# Windows release process

Status: planned release workflow. No package definition, signing setup, CI publisher or downloadable artifact exists.

## Outputs

Produce an x64 portable ZIP first, then a per-user Windows installer. Prefer a simple NSIS installer as the initial packaging default; confirm its toolchain and license when introduced in M6. The ZIP and installed application must use the same tested executable and engine bundle.

The ZIP is portable for distribution, but user state remains in the platform app-data directories. A fully self-contained portable-data mode is deferred. Linux/macOS packages have their own later acceptance gates.

## Version and identity

Use `0.1.0-alpha.1` as a proposed first preview version and follow semantic versioning thereafter. This is a naming plan, not an existing release. The source repository is selected in the [development guide](development.md#repository-and-incremental-delivery). Before packaging, resolve product name, executable name, application ID, publisher metadata, icon rights, release artifact URLs and final project license. Record them consistently in Cargo metadata, version resources, installer and notices.

## Source and dependency provenance

Record app commit, clean/dirty status, pinned toolchain, Cargo.lock hash, target triple, build profile, native runtime version/source/flags/checksum, and dependency inventory. Pin engine assets by immutable version and hash. Preserve required corresponding-source and license materials with the release.

Reproducible inputs are required; bit-for-bit reproducible binaries are an additional objective to verify, not a claim made by using `--locked` alone. Build the release executable from the reviewed commit and do not replace its runtime bundle after testing without repeating native/package checks.

## Bundle layout

```text
MediaPlayer/
  <application executable>
  runtime/mpv/<pinned engine and required DLLs>
  licenses/<third-party license texts and notices>
  THIRD_PARTY_NOTICES.txt
  BUILD_INFO.json
  README.txt
```

Exact native filenames are recorded in the M0 runtime manifest; the angle-bracket labels above describe contents, not literal filenames. Include only approved runtime files. Do not include personal logs, test media, build credentials, debug dump files, or arbitrary DLLs from the developer machine.

## Release procedure

1. Resolve release identity/license and select the supported platform/media matrix.
2. Complete automated checks and native/manual verification from [testing](testing.md).
3. Build with pinned dependencies; assemble the approved native runtime and notices.
4. Generate build metadata, dependency inventory and SHA-256 checksums for distributed archives/installers.
5. Test the ZIP on a clean supported Windows machine from a directory with spaces/non-ASCII characters and with no globally installed mpv.
6. Build and test the installer, installation into a normal user location, launch, upgrade, rollback considerations and uninstall.
7. If signing is configured and authorized, sign through protected release credentials, then verify signature and final checksums. No signing identity exists yet.
8. Assemble release notes with actual features, known limits, verified codecs/platforms and evidence links. Update the changelog.
9. Publish only through the authorized repository/release workflow. Creating these docs does not publish or upload anything.

## Clean-machine acceptance

- The app resolves its private runtime independent of the working directory or an unrelated mpv installation.
- Missing/corrupt/incompatible native components produce the documented loader failure flow where process startup permits it.
- Baseline video/audio/subtitle playback, file drop, queue save and resume work.
- User app-data directories are writable and no state is written into protected installation folders.
- 100%, 150% and 200% DPI, fullscreen, keyboard focus and native file dialogs work.
- A new install and an upgrade preserve existing compatible settings/playlists.
- A future-schema database is preserved and reported, not overwritten by an older version.
- Uninstall removes installed application files and optional shortcuts. User state is retained unless the user explicitly selects removal.
- File associations are opt-in through Windows-supported mechanisms; the installer never silently takes over defaults.
- No network request or automatic engine download is required for ordinary playback.

## Signing, updates and rollback

Signing is optional for development previews and should be explicitly described in release notes. Never claim an unsigned package is signed or hide identity warnings by instructing users to disable OS protection. Production signing requires an owned identity and secure credential handling.

Automatic updates are deferred. Ship complete versioned bundles; do not silently replace a loaded engine DLL. Schema migrations can prevent an older app from reading newer state, so retain pre-migration backups and document supported downgrade behavior. Rolling back binaries alone does not roll back the database.

## Release evidence

Keep exact commands/results, fixture matrix, benchmark reports, screenshots, clean-machine observations, native inventory, license records and final artifact hashes under the versioned verification directory described in [testing](testing.md). No placeholder result counts as a release pass.
