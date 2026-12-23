# Compatibility targets and verification

Status: M1 and M5 have local results on Windows 11 x64 build 10.0.26300 with an Intel UHD/NVIDIA RTX 4060 Laptop machine (per-process GPU counters showed only shared, not dedicated, GPU memory); the matrix below lists only what ran. See [M1 evidence](../verification/m1/README.md). Neither a file extension nor upstream engine support is application-level verification.

## Platforms

| Platform | First-release position | Evidence required |
| --- | --- | --- |
| Windows 11 x64 | Primary implementation and validation default | Clean-machine launch, GPU/audio checks, display scaling, fixture and performance suites |
| Windows 10 x64 | Candidate additional target; not promised | Dependency/runtime validation plus the same critical smoke tests |
| Windows ARM64 | Deferred native build | Native dependency distribution and hardware validation |
| Linux | Later milestone | Display-server, packaging, audio and GPU prototypes |
| macOS | Later milestone | Graphics/context lifecycle, Apple Silicon, packaging and signing prototypes |

Only explicitly tested OS builds and architectures appear as supported in release notes. On x64 Windows, use `x86_64-pc-windows-msvc` as the initial Rust target and matching native binaries. Building Rust for a platform does not establish engine or UI compatibility.

## Media targets

Each row needs real fixtures. Combinations matter: a working MKV/H.264 sample says nothing about MKV/HEVC or MP4/AV1.

| Area | Baseline targets | Extended/conditional targets |
| --- | --- | --- |
| Containers | MP4/M4V, MKV, MOV, AVI, WebM | MPEG-TS, MPEG-PS, WMV/ASF, Ogg |
| Video codecs | H.264/AVC, HEVC/H.265, VP9, AV1, MPEG-2, MPEG-4 Part 2 | Legacy/professional formats available in the bundled build |
| Audio files | MP3, FLAC, WAV/PCM, M4A/AAC, Ogg/Vorbis, Opus | WMA and other build-dependent formats |
| Embedded audio | AAC, MP3, PCM, FLAC, Opus, Vorbis | AC-3/E-AC-3/DTS when included in the audited distribution |
| External subtitles | SRT, ASS/SSA, WebVTT | Legacy encodings beyond the documented fixture set |
| Embedded subtitles | UTF-8 text/ASS, PGS, DVD bitmap subtitles when present | Unusual codecs and font/attachment combinations |
| Video properties | 24/25/30/50/60 fps, variable frame rate, 720p/1080p | 4K, 10-bit, unusual dimensions, interlacing, HDR->SDR tone mapping |

Baseline means a required first-release test target, not a guarantee for every possible encoding profile. Extended rows are tested as available and released with explicit qualifications. Malformed/truncated examples must fail recoverably even if no decoder can play them.

Use [FFmpeg's format/codec documentation](https://ffmpeg.org/general.html) as an upstream capability reference, then inspect the actual selected build. See [third-party](third-party.md) for binary provenance and build flags.

## Hardware decoding and rendering

- Default policy is Auto with software fallback; Software is a user-selectable troubleshooting mode.
- First validate software decode and OpenGL composition, then Auto mode on Intel, AMD and NVIDIA machines where available.
- Record active decoder, interop mode, GPU/driver, engine build, source format/profile, bit depth and output dimensions.
- A hardware decoder may copy surfaces through system memory. Do not call that path zero-copy.
- The eframe OpenGL context must interoperate with the selected engine path; availability of D3D11 video decode alone does not establish that.
- Heavy codecs may use software decoding on hardware without the right fixed-function decoder. Document the resulting playback/performance limits.

Follow the selected engine version's [hardware decoding documentation](https://mpv.io/manual/stable/#options-hwdec); do not force an unsafe backend globally to make one fixture pass.

## Filesystem and text

Required checks: spaces, accented Latin, CJK, Devanagari, emoji, long Windows paths where supported by the packaged process, read-only files, removable-drive removal, missing paths and moved files. Preserve native paths internally. UNC/network-mounted paths are best effort and are not benchmark fixtures.

Subtitle rendering must be checked with right-to-left and complex scripts as well as missing fonts. Display labels may use a lossy fallback only if needed for presentation; stored paths and engine requests must not silently change identity. See [data model](data-model.md).

## Explicit exclusions

Encrypted/DRM streaming, commercial streaming-service integrations, disc menus, universal HDR/Dolby Vision output, every legacy codec, and every GPU/driver combination are outside the first release. Importing an internet URL through a playlist is also outside the local-playback contract.

## Verification record format

For every tested fixture record: fixture ID and SHA-256, app commit/build, OS/architecture, CPU/RAM, GPU/driver/display, engine build and flags, container/streams, decode mode requested/active, open/seek/audio/subtitle outcome, dropped frames, known limits, and evidence path.

| Fixture / environment | Requested / actual mode | Result | Evidence |
| --- | --- | --- | --- |
| Generated 1080p30 8-bit H.264/AAC MP4; Windows 11 x64 10.0.26300 | Software / no | Pass: rendered aspect/orientation, pause, seek, replace and sound | [M1](../verification/m1/README.md) |
| Same MP4 and machine | Auto / d3d11va-copy reached; early no samples also recorded | Pass: copy-based hardware mode evaluated, not zero-copy certification | [M1 reports](../verification/m1/summary.json) |
| Generated 48 kHz mono PCM WAV; same machine | Software and Auto / no video decoder | Pass: WASAPI audio-only replacement and progress | [M1](../verification/m1/README.md) |
| Generated invalid byte file; same machine | Software | Pass: recoverable failure followed by valid playback | [M1 recovery](../verification/m1/recovery.json) |
| Generated MKV: H.264, two AAC, SRT, ASS and DVD bitmap subtitles; same machine | Auto | Pass: track labels and switching; text, styled and bitmap subtitle composition | [M3](../verification/m3/README.md) |
| Generated external SRT/ASS/WebVTT, including Arabic, Japanese and Devanagari text | Auto | Pass: explicit load/selection, sidecar discovery, delay direction; script shaping inspected visually | [M3](../verification/m3/README.md) |
| Generated 1080p30 H.264/AAC MP4 and 1080p60 H.264/AAC MP4 | Software / no; Auto / d3d11va-copy | Pass: open, 30 s playback, 0 dropped frames after warm-up | [M5 matrix](../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Generated 1080p30 HEVC Main/AAC MKV | Software / no; Auto / d3d11va-copy | Pass: 0 dropped frames | [M5 matrix](../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Generated 1080p30 HEVC Main 10 (10-bit)/Opus MKV | Software / no; Auto / d3d11va-copy | Pass: 0 dropped frames; Auto working set 556 MiB | [M5 matrix](../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Generated 1080p30 VP9/Opus WebM | Software / no; Auto / d3d11va-copy | Pass: 0 dropped frames | [M5 matrix](../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Generated 1080p30 AV1/Opus MKV | Software / no; Auto / d3d11va-copy | Pass: 0 dropped frames | [M5 matrix](../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Generated 720p H.264 with PCM in MOV, and with AC-3 in MPEG-TS | Software / no; Auto / d3d11va-copy | Pass: 0 dropped frames | [M5 matrix](../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Generated 576p25 MPEG-2/MP2 MPEG-PS and 480p MPEG-4 Part 2/MP3 AVI | Software and Auto / no (no hardware path chosen) | Pass: 0 dropped frames, software decoding in both modes | [M5 matrix](../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Generated 2160p30 HEVC Main/AAC MKV and 2160p30 H.264/AAC MP4 | Software / no; Auto / d3d11va-copy | Pass: 0 dropped frames; Auto 606–647 MiB, Software 881–918 MiB working set | [M5 matrix](../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| 1080p H.264 with dense external SRT and styled/moving ASS | Software and Auto | Pass: subtitle-loaded playback, 0 dropped frames | [M5 matrix](../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Generated MP3, FLAC, WAV, M4A/AAC, Ogg/Vorbis and Opus audio files | Auto / no video | Pass: open and progress | [M5 matrix](../benchmarks/results/2026-12-02-m5-rerun/README.md) |
| Generated MKV with one Blu-ray PGS subtitle (single caption, `pgs_fixture.py`) | Auto | Pass: PGS image label, default selected, rendered, Off and reselect | [M3 evidence](../verification/m3/README.md) |
| Generated 720p WMV 8 and MS-MPEG-4 (WMV/ASF), Theora (Ogg), MPEG-1, FLV, H.263 (3GP) and WMA audio | Software and Auto / no (no hardware path chosen) | Pass: open, 1 to 5 s of playback, one seek, 0 dropped frames | 2026-12-23, development build after `f033cf8` |
| Generated 2160p30 H.264 and HEVC, drawn by the laptop's NVIDIA chip | Auto / d3d11va-copy | Pass: about 6 s each, 0 dropped frames | 2026-12-23, development build with the same engine settings |
| WMV 9 and VC-1, real disc-ripped PGS tracks, AMD graphics and other platforms | Not measured | Not tested | M7 or later |

Use Pass, Fail, or Not tested. A software fallback pass and a hardware-decode pass are different results. Publish only claims justified by the dated release matrix.
