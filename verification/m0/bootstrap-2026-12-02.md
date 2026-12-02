# M0 bootstrap, 2026-12-02

Final update: installation completed and M0 build/native/desktop setup checks passed. The numbered
observations below describe bootstrap progress; [the current evidence](README.md) records final results.

Full execution access resolved the previous sandbox/network blocker. This record tracks actual
bootstrap results; it does not yet certify native initialization, desktop behavior or playback.

- Administrator token confirmed; crates.io and Microsoft download endpoints returned HTTP 200.
- Installed the exact Rust 1.99.1 MSVC toolchain with rustfmt and Clippy.
- Cargo generated Cargo.lock with 389 resolved packages; dependency acquisition succeeded.
- The resolved Windows normal-dependency graph has no active wgpu dependency.
- Acquired upstream libmpv 0.42.0's pinned LGPL x64 archive and verified its SHA-256:
  `8e5f77430efc53ef175804ba6618527e3af0448a0dcabf04d3cc72659d1a6fce`.
- Extracted libmpv-2.dll: 125,790,720 bytes; SHA-256
  `94fb87247732c59915cd59808bc582e843a71c22214b7b6c1e5563aa8149cef4`.
- The archive contains client/render/OpenGL headers, LICENSE.LGPL, an import library and two
  libbluray JARs. Its client header declares API 2.6. The local receipt preserves acquisition data.
- Downloaded and verified the Microsoft-signed Visual Studio Build Tools bootstrapper. Installation
  of the C++ workload and recommended SDK components is in progress; no automatic reboot requested.
- OS inventory: Windows 11 Home Single Language, build 10.0.26300, x64. GPUs: NVIDIA RTX 4060 Laptop
  (driver 32.0.16.1664), Intel UHD Graphics (driver 32.0.101.7026).
- Formatting and local Markdown checks passed. The initial compile attempt reached real dependency
  build scripts, then failed because the linker was not yet installed. Retry after installation.

The original [M0 evidence](README.md) preserves the earlier restricted-session observations. M0
remains incomplete until build, tests, native checks and desktop launch are actually verified.
