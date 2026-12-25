# Development guide

The app is developed and checked on Windows 11 x64. [Testing](testing.md) lists what has been verified and what is
still open.

## Repository and incremental delivery

The project repository is [An1ketGupta/Velour-Open_Source_Media_Player](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player).
Use `https://github.com/An1ketGupta/Velour-Open_Source_Media_Player.git` as `origin`.
The owner authorizes routine commits and pushes of requested project work to this repository.
Release publication, uploads of release artifacts, and changes to repository visibility or settings
still require authorization covering those actions.

Before editing, inspect the checkout, current branch, upstream and existing changes:

```powershell
git status --short --branch
git remote -v
git branch -vv
```

For a fresh checkout, clone into a new directory from its intended parent:

```powershell
git clone https://github.com/An1ketGupta/Velour-Open_Source_Media_Player.git
Set-Location Velour-Open_Source_Media_Player
```

If an existing checkout has no `origin`, add it with
`git remote add origin https://github.com/An1ketGupta/Velour-Open_Source_Media_Player.git`.
If `origin` points elsewhere, inspect the history and intended checkout before changing it.
A source folder without `.git` has no commit history: preserve its files and reconcile them with
the remote checkout before committing. Do not overwrite the folder or manufacture a replacement
history without inspecting the remote. Use the established working branch; create a task branch
when needed, and respect remote branch protections. Do not assume a default branch name.

Deliver work in small, coherent increments throughout the task:

1. Choose one reviewable outcome, such as a focused fix, a complete behavior slice or a docs update.
   Split larger tasks at useful boundaries before starting the next independent outcome.
2. Implement that outcome and update its affected docs and meaningful tests together.
3. Run the applicable checks from [verification](#verification) and [testing](testing.md).
   For docs-only changes, run `python scripts/check_docs.py` and review consistency and examples.
   Fix relevant failures before committing; state any checks that could not run.
4. Inspect the diff and stage only the files or hunks belonging to this increment. Review
   `git diff --cached` and run `git diff --cached --check`. Preserve unrelated work. Keep credentials,
   personal media/paths, private runtime binaries, logs and generated build output out of commits;
   retain the existing ignore rules and the tracked lockfile/provenance records.
5. Commit with a message describing the concrete change, then push that commit immediately,
   before beginning the next independent increment. Do not wait until a milestone or session ends
   to commit or push a large accumulated batch. Do not create a commit for every edit or save.
6. Check the push result and branch status. Report commit IDs, branch, push outcome and actual
   verification in the completion report; a local commit alone is not a successful push.

For example, after checking a change limited to this guide:

```powershell
git diff -- docs/development.md
git add -- docs/development.md
git diff --cached
git diff --cached --check
git commit -m "docs: document incremental commit and push workflow"
git push --set-upstream origin HEAD
git status --short --branch
```

Use `git push origin HEAD` for later increments on the same branch. Run commands individually and
stop this sequence if a check, commit or push fails. Never force-push, discard unrelated changes,
or rewrite published history as routine delivery. For a rejected push, fetch and inspect the remote
changes before reconciling them; rerun affected checks afterward. If authentication, connectivity,
branch protection or a missing checkout blocks delivery, preserve completed local work and report
the exact blocker and any unpushed commits. Resume pending pushes when access is restored;
do not silently accumulate a backlog or claim synchronization.

## Prerequisites

- Rust 1.99.1 MSVC toolchain, rustfmt and Clippy, as pinned in rust-toolchain.toml.
- Microsoft C++ Build Tools with Desktop development with C++, x64 compiler/linker and Windows SDK.
- Direct3D 11 graphics driver; network access for first dependency/runtime acquisition.

The development machine now has the exact Rust toolchain, Build Tools 2022 17.14.45, MSVC 14.44
and SDK 10.0.26100.0. Cargo.lock is generated and retained. Compiler/linker and full baseline passed.
The previous restricted-session failures are historical; no need to work around a missing linker here.

## Bootstrap and run

```powershell
rustup toolchain install 1.99.1 --profile minimal --component rustfmt,clippy --target x86_64-pc-windows-msvc
cargo fetch --locked
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\Setup-Runtime.ps1
$runtimeDir = (Resolve-Path .\runtime\mpv).Path
cargo run --locked -- --runtime-dir $runtimeDir
cargo run --locked -- --check-engine --runtime-dir $runtimeDir
```

Runtime setup is only needed when runtime/mpv is absent. It checks the exact archive SHA-256,
preserves contents and writes acquisition.json with measured DLL hashes. Existing runtime data
is never overwritten. Use -ArchivePath with a local copy of the selected archive for offline setup.
The PowerShell execution-policy option applies only to that process, not saved machine/user policy.

The app never downloads the playback engine. Its optional online lookups are described in [security and privacy](security-and-privacy.md#online-lookups). Default DLL lookup uses runtime/mpv beside the executable;
development uses the absolute override above. Loading is scoped to the DLL directory and System32.
The GUI shows setup/readiness/error and offers retry. --check-engine runs the same native verification,
initialization and destruction without a window. The app is a windowed program: in PowerShell, pipe a direct call to `Out-Host` to wait for its text and exit code. Pass one local file argument to autoplay, add
--software to force software decoding, use Open file / Ctrl+O, File > Open path, or drop one file.
Several startup/dropped media files form the queue and the first plays; one `.m3u`/`.m3u8` imports. Subtitle files dropped with media attach to the first item, or to a playing item. Ctrl+Shift+O loads one. Settings, history, the queue and saved playlists persist in the per-user locations; `--data-dir ABSOLUTE_DIRECTORY` keeps them elsewhere, and developer verification modes use memory unless it is given.
The native picker runs on an owned thread; closing the app cancels and joins it.

For a built checkout, powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts/Run-Player.ps1 launches the release player with the private runtime path. Pass one optional media path and/or -Software. This changes no saved execution policy.

## Verification

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
python scripts/check_docs.py
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\Verify-M0.ps1
```

The runner saves actual command output/JSON under ignored .build/m0-verification. It verifies the
exact compiler version and real linker before building, then checks missing-runtime and native
initialization/destruction. -Bootstrap allows generation of a missing lockfile/acquisition of a
missing runtime; it does not install system tools or certify desktop observations. Hosted CI
([ci.yml](../.github/workflows/ci.yml)) runs on every push; see [M5 evidence](../verification/m5/README.md#open)
for its status. Hardware/media/performance checks remain separate.

## Source and state

One Cargo application package contains the setup UI, platform paths, bounded diagnostics, isolated
engine FFI/worker/render bridge, controller and M2 interface/input policy. egui and egui-winit 0.38.0 with winit are resolved; drawing uses
the `windows` crate directly. `scripts/build_shaders.py` compiles the two small shaders after a change (Windows SDK). SQLite/rusqlite and
Serde/TOML remain the agreed future persistence stack. Serde/JSON currently serves runtime records.

| Data | Windows location |
| --- | --- |
| Logs | %LOCALAPPDATA%\Velour\logs; implemented |
| Preferences | %APPDATA%\Velour\settings.toml; implemented |
| Database | %LOCALAPPDATA%\Velour\player.sqlite3; implemented |

An ordinary start renames folders saved under the earlier name, Hushframe ([ADR 0017](decisions/0017-velour-name.md)).
Directories come from OS APIs. Diagnostics queue capacity is 256, records are capped at 8 KiB,
and a worker rotates five files capped at 2 MiB each. Overflow is counted; disk failure disables
further file writes. Normal logs omit full paths and raw engine output. No user media is changed.

## Interface verification

After building release, run:

```powershell
python scripts/verify_m1.py --output-dir .build/m2-playback
python scripts/verify_m2.py --fixtures .build/m2-playback --output-dir .build/m2-interface
python scripts/verify_m3.py --output-dir .build/m3-evidence
python scripts/verify_m4.py --output-dir .build/m4-evidence
```

Outputs must be new directories. The M2 runner uses stdlib Python, real libmpv and explicit
`--verify-interface SCRIPT.json` developer mode. It injects egui input events, captures only the
application picture, verifies transport/fullscreen/panel behavior and idle frame counts, and
uses process-scoped Win32 automation for native picker selection/cancel. Zoom factors exercise
layout; they do not certify monitor transitions or Windows screen-reader output. Captures and raw
RGBA remain in `.build`; retained evidence lives under `verification/m2`. Probe timers/readback are
absent from normal sessions. Closing with a picker open cancels its dedicated thread before join.
A restricted Shell location notice is acknowledged only in the test process and recorded as an
environment notice; unavailable runtime, timeout or missing captures remain failures.

## Playback verification

After the release build, `python scripts/verify_m1.py` generates synthetic media using FFmpeg on
PATH and runs three visible playback exercises plus five timed close cases. It records actual
decoder/audio output, state samples, render orientation/aspect, errors and orderly teardown under
ignored `.build`. Verification mode alone enables bounded in-memory sampling and one explicit
GPU readback; files are written after GL teardown and worker join. Ordinary playback has neither.

For a short normal-session resource baseline:

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File scripts\Measure-M1.ps1 -FixtureDirectory .build\YOUR-VERIFICATION-DIRECTORY -OutputDirectory .build\NEW-MEASUREMENT-DIRECTORY
```

The output directory must be new. This runs empty/software/Auto sessions and closes their own
windows normally. It is an initial sample, not the long-run release benchmark protocol.
