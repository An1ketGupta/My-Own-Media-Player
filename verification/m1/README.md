# M1 verification — complete locally

Date: 2026-12-02. M1's local playback/render proof passed on the Windows development machine.
The user explicitly confirmed: **“Picture and tone both work.”** This records audible/visible
playback, separate from automated native status and framebuffer checks. It does not certify a release.

## Scope and build identity

The prototype opens one local video/audio file from a startup argument, pasted path or single-file
drop. It provides play/pause, stop, replay, absolute seek, five-second keyboard seeks and replacement.
Auto is default; Software applies on next open. File dialogs, complete keyboard/focus/fullscreen,
volume/speed, tracks, queue, resume and persistence remain later milestones.

- App: 0.1.0-alpha.1; Rust/Cargo 1.99.1, eframe/egui/glow 0.38.0.
- Windows 11 Home Single Language x64, build 10.0.26300.
- CPU: Intel Core i7-13650HX, 14 cores / 20 logical processors; RAM: 25,463,480,320 bytes.
- GPU inventory: NVIDIA RTX 4060 Laptop, driver 32.0.16.1664; Intel UHD, driver 32.0.101.7026.
  The exact decoder adapter was not separately identified. Display: 1920×1080 at 60 Hz.
- Build Tools 2022 17.14.45, MSVC tools 14.44.35207, linker 14.44.35230, SDK 10.0.26100.0.
- libmpv v0.42.0, client API 2.6. DLL SHA-256:
  `94fb87247732c59915cd59808bc582e843a71c22214b7b6c1e5563aa8149cef4`.
- Executable/fixture hashes and actual observations are in [summary.json](summary.json).
  There is no Git repository metadata/commit identity; the executable hash identifies this local build.
- [Build checks](build-checks.json) retain real command exit codes and the Cargo.lock hash.
  That foundation runner deliberately leaves its desktop/milestone status unset; the separate
  desktop/native observations here and in [M0 evidence](../m0/README.md) supply those gates.

## Checks actually run

| Check | Result and evidence |
| --- | --- |
| rustfmt, Clippy with warnings denied, release build | Pass, [build checks](build-checks.json) |
| Rust unit tests | Pass: 20 tests, [output](unit-tests.txt) |
| Real native initialization/destruction | Pass: v0.42.0 / API 2.6; missing runtime returned expected exit 1 |
| Software video + audio exercise | Pass: decoder no, WASAPI, four successful loads; [report](software.json) |
| Auto video + audio exercise | Pass: d3d11va-copy reached, WASAPI, four loads; [report](auto.json) |
| Invalid media → valid video/audio | Pass: Failed then successful playback, three successful loads; [report](recovery.json) |
| Pause → exact seek to six seconds → resume | Pass: confirmed pause preserved during seek and progress continued after unpause |
| Stop and late progress | Pass: final Empty state retained with no position |
| Resize and minimize/restore | Passed exercised transitions without reported render error; multi-DPI/monitor certification remains pending |
| Close at 0/100/600/2200/4000 ms | All five exited normally without rendering error or timeout; [summary](summary.json) and individual close reports |
| Physical picture/sound | User confirmed moving pattern and tone from the generated test |
| Initial resource/timing measurements | Recorded with raw samples in [baseline](../../benchmarks/results/2026-12-02-m1/README.md); release budgets unverified |

Unit coverage includes stale A→B→C events, stop/shutdown invalidation, invalid timestamps, accumulated
seek targets, bounded/coalesced queues, atomic open admission under contention, Unicode and unpaired
Windows-surrogate handling, FFI ownership, runtime integrity and bounded diagnostics. Native lifecycle
stress provides real teardown evidence beyond stub tests; it does not prove the absence of all FFI bugs.

The render capture confirms a nonblack 16:9 image in a 1355×704 framebuffer with side letterboxing
and red/green/blue/white corners in the expected orientation. [Software PNG](software.png),
[Auto PNG](auto.png) and [recovery PNG](recovery.png) contain only the app-owned video framebuffer.
They are GPU readbacks enabled explicitly for verification, not desktop captures or the normal
playback pipeline. Resize/minimize commands are recorded as exercised, not a complete visual DPI audit.

## Reproduce

After the prerequisites and runtime setup in [development](../../docs/development.md):

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
python scripts/verify_m1.py
```

The runner requires FFmpeg on PATH and a real interactive desktop/audio output. It generates:

- 30-second 1920×1080/30 fps, 8-bit yuv420p H.264/AAC MP4 with moving testsrc2, corner boxes and
  440 Hz / 48 kHz mono tone; libx264 ultrafast CRF 25, one-second GOP, AAC 128 kbit/s.
- 30-second 48 kHz mono signed-16-bit PCM WAV with 660 Hz tone.
- An invalid-byte media file for recovery.

The exact FFmpeg command arguments are in [verify_m1.py](../../scripts/verify_m1.py); source/version,
sizes and SHA-256 values are in the summary. These are locally generated synthetic fixtures, not
personal or downloaded films. Media and raw RGBA stay in ignored .build. State sampling is bounded
and every failure/timeout remains a failure. The exercise caught a worker sleep decision that left
progress stale after unpause; it now asserts progression beyond the seek point.

FFprobe confirmed the generated [video/AAC streams](video-streams.json) and [PCM audio](audio-streams.json).
The final reducer test also confirms unpause before time-pos becomes available and rejects stale
pause observations; all sampled metadata is gated by that generation/phase check under the snapshot lock.

## Remaining verification

- Only the two concrete media formats above were tested. Subtitles, other codecs and GPU vendors,
  device disconnect/context loss and arbitrary corrupt input are not certified.
- Auto's early Ready samples can report no before hardware selection settles. Playing samples
  reached d3d11va-copy. This is a copying path; no zero-copy claim is made.
- Readiness snapshots are not first-presented-frame timing. Resource samples are short single runs;
  full benchmark repetition, presentation/seek latency, dropped frames, A/V sync and soak tests remain M5.
- Cross-monitor 100/150/200% DPI, fullscreen, complete keyboard/focus and screen-reader checks remain M2.
- Hosted CI, clean-machine packaging, full transitive license/source review and release publication
  have not run. No file associations were changed and nothing was published.

The [roadmap](../../docs/roadmap.md) is updated to M1 complete locally, with M2 next.
