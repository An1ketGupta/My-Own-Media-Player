# Earlier restricted-session evidence

Historical observations, superseded by the current M0 README.

# M0 implementation evidence

Latest update, 2026-12-02: network/admin access now works, the pinned Rust toolchain is installed,
Cargo.lock is resolved, and the checksum-verified native runtime is acquired. MSVC/SDK installation
is running. See [current bootstrap evidence](bootstrap-2026-12-02.md). The results below preserve the
earlier restricted-session history; M0 is still incomplete pending build/native/desktop verification.

Date: 2026-12-01. **Outcome: source scaffold added; M0 completion gates have not passed.**
No executable, rendered screen, actual engine initialization or playback result is claimed.

## Scope and acceptance

Foundation for P08/P12 and T13/T14: native setup window, isolated loader, app-owned engine
configuration, initialization/teardown ownership, retry/shutdown, runtime acquisition and bounded
diagnostics. Those product requirements are not complete; they need runtime, desktop and package
evidence. SQLite/preferences, media opening and rendering are outside this M0 source change.

M0 requires a fresh Windows build/launch, clean native success/failure handling, and recorded
versions/commands. Formatting alone does not satisfy that gate.

## Observed environment

- Rust host: `x86_64-pc-windows-msvc`.
- `rustc 1.99.1 (58cf8f9c3 2026-10-13)`; LLVM 23.1.1.
- `cargo 1.99.1 (5f94df478 2026-08-27)`; Git 2.49.0.windows.1.
- Active installed alias: `stable-x86_64-pc-windows-msvc`. The exact named `1.99.1` toolchain
  requested by the new file is not installed. Local checks used the installed stable alias via
  a process environment override; its reported compiler version matches the requested pin.
- rustfmt and Clippy are listed as installed.
- `cl` is absent from PATH; vswhere is absent from its standard location. Visual Studio/SDK
  directories exist, but a real minimal compiler probe failed to find link.exe.
- OS/GPU CIM inventory: access denied. No Windows build/GPU/driver is certified.
- No Git metadata is present here; no commit, repository URL or remote was invented/published.

## Checks actually attempted

| Check | Result | Meaning |
| --- | --- | --- |
| `cargo metadata --no-deps --format-version 1` | Pass | Manifest parses; not dependency resolution |
| `cargo fmt --all -- --check` | Pass | Source parses for rustfmt and matches formatting |
| `python scripts/check_docs.py` | Pass | Local Markdown file targets/fences; external links/anchors not checked |
| PowerShell AST parse of the setup, inventory and verification scripts | Pass | Syntax only, not successful acquisition |
| Runtime manifest JSON and Cargo renderer configuration | Pass | Valid checksum shape and explicit glow selection with default graphics features disabled |
| Setup with deliberately incorrect archive | Pass | Checksum rejected before extraction/installation; no runtime installed |
| `cargo search eframe --limit 1` | Failed connection | crates.io unavailable to the command environment |
| `cargo generate-lockfile` | Failed registry connection | index.crates.io config.json unavailable |
| `cargo generate-lockfile --offline` | Failed | Required directories package absent from local index/cache |
| Minimal `rustc` MSVC executable probe | Failed | `linker link.exe not found` |
| Runtime setup | Failed connection | GitHub archive not acquired; no DLL hashes measured locally |
| M0 verification runner with installed matching compiler alias | Failed linker preflight | Compiler version passed; real MSVC linking failed; JSON report retained under ignored .build directory |
| Exact Rust toolchain installation into workspace-local homes | Failed, Windows error 10013 | Outbound socket access forbidden; named toolchain not installed |
| Microsoft Build Tools bootstrapper download | Failed connection | Installer not acquired or executed |

The latest recheck found no usable linker or offline installer in the standard Visual Studio,
Windows SDK, installer or Visual Studio package-cache locations. Cargo registry and libmpv downloads
still fail. The workspace-local Rust installer attempt used isolated RUSTUP_HOME/CARGO_HOME directories
under .build; it made no global toolchain or system configuration changes.

`scripts/Verify-M0.ps1 -Bootstrap -Toolchain stable-x86_64-pc-windows-msvc` was actually executed.
It recorded compiler exit 0 and linker-probe exit 1, then stopped before dependency/native/desktop
work. Its report leaves M0 incomplete. M1 has not started because the prerequisite gates remain unmet.

PowerShell initially refused direct script execution. A separate process using
`-ExecutionPolicy Bypass -File scripts\Setup-Runtime.ps1` reached the download, which failed.
No saved user/machine execution policy was changed.

Clippy/test/release checks were also attempted with offline resolution and the installed compiler
override. Each stops at the missing directories dependency. **No application tests ran.**

```powershell
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
```

## Tests authored, not executed

Rust tests cover relative/traversing runtime paths, mismatched receipts, missing/duplicate main
DLL entries, changed hashes, API compatibility, exactly-once FFI teardown after option/init failure,
successful handle ownership, shutdown with pending retries, bounded diagnostics admission/truncation
and five-file rotation. They use stubs/isolated temporary files, not actual decoding. Authored tests
are not passing native evidence.

## Remaining gates

1. Install/verify the exact named toolchain and usable C++ linker/SDK.
2. Resolve/review Cargo.lock; pass formatting, Clippy, tests and release build.
3. Acquire the selected archive; inspect actual headers, DLL dependencies, build/source/license
   materials; retain measured hashes and the receipt.
4. Pass headless initialization/destruction; check missing, corrupt and incompatible components.
5. Launch the actual OpenGL window; verify readiness/error/retry, close during initialization,
   idle repaint behavior and unavailable logging. Inspect its desktop layout.
6. Run CI after retaining the lockfile; record actual outcomes here.

Use [development](../../docs/development.md) for commands. M1 remains not started: render-context
ownership, video/audio playback and hardware/performance claims require its own gates.
