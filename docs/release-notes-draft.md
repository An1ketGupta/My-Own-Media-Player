# Release notes draft: Hushframe first preview

Status: **draft, not released.** Nothing has been published, uploaded or signed. The version number,
release date, checksums and the final "verified" column are filled in only when the owner
authorizes a release and the [release procedure](releasing.md#release-procedure) is complete.
Everything below links to the evidence it rests on; do not add claims without evidence.

## What Hushframe is

A focused, offline media player for local video and audio files on Windows. No account, no
telemetry and no online lookup. Licensed GPL-3.0-or-later ([ADR 0009](decisions/0009-m6-release-identity.md)).

## Features in this preview

- **Playback:** local video and audio, play/pause, stop, seek (keyboard ±5 s and ±30 s, or drag),
  volume and mute, speed 0.25×–4×, fullscreen, and Auto (hardware-assisted) or Software decoding.
- **Tracks and subtitles:** audio and subtitle track menus; SRT, ASS/SSA and WebVTT files, loaded
  explicitly or found next to the video; embedded text, DVD and Blu-ray (PGS) image subtitles;
  subtitle delay in 0.1 s steps; subtitles move above the controls while they are showing.
- **Queue and playlists:** open or drop several files to build a queue; reorder, remove, repeat
  One/All; saved playlists with protection against edits from two windows; M3U/M3U8 import and
  M3U8 export.
- **Resume and history:** videos continue where you stopped (with Start over); recent files;
  history can be turned off or cleared, after a confirmation.
- **Keyboard and accessibility:** every action has a shortcut; F10 and Alt+letter reach the menus;
  a visible focus outline; controls are named for screen readers; layouts tested at 100–175%
  display scaling.
- **Packages:** a portable ZIP and a per-user installer that needs no administrator rights, never
  changes file associations, and keeps your data on uninstall unless you choose otherwise.

## Verified on

| Area | Result | Evidence |
| --- | --- | --- |
| Codecs and containers | H.264, HEVC 8/10-bit, VP9, AV1, MPEG-2, MPEG-4 Part 2 in MP4, MKV, WebM, MOV, MPEG-TS/PS and AVI; 4K; MP3, FLAC, WAV, M4A/AAC, Ogg/Vorbis and Opus audio, Software and Auto decoding | [M5 matrix](../verification/m5/README.md) |
| Subtitles | SRT, ASS, WebVTT, DVD bitmap, generated Blu-ray PGS, attached fonts | [M3 evidence](../verification/m3/README.md) |
| Performance | All budgets pass on the reference machine | [M5 evidence](../verification/m5/README.md) |
| Packaging | ZIP and installer checks, silent upgrade from an earlier build | [M6 evidence](../verification/m6/README.md) |
| Platform | Windows 11 x64, one development machine (Intel UHD/NVIDIA RTX 4060 Laptop) | [M5 evidence](../verification/m5/README.md) |

## Known limits

- **Not code-signed.** Windows SmartScreen may warn about an unknown publisher. Do not turn off
  Windows protection to install it; choose "More info" → "Run anyway" only if you trust the
  download and its checksum matches the published one.
- **Tested on one machine.** A separate clean Windows install, AMD/NVIDIA graphics, Windows 10 and
  a second machine are not yet tested.
- **Manual checks still open:** physical keyboard/mouse, Narrator speech, 200% scaling, two
  monitors with different scaling, Explorer drag-and-drop, the installer's interactive pages, and
  real Blu-ray PGS tracks (only a generated one is tested). See the
  [manual checklist](../verification/manual-checks-m2-m4.md).
- **Audio/video sync** is checked by the engine's own estimate, not with capture equipment.
- **Not included yet:** network streams, a media library, thumbnails on the seek bar, global media
  keys, automatic updates, volume above 100%, and Linux/macOS builds ([roadmap](roadmap.md#deferred-backlog)).
- A second launch opens a second window; the two windows share saved playlists safely.

## Download and verify

Filled in at release from `SHA256SUMS.txt` produced by `scripts/package_windows.py`:

| File | SHA-256 |
| --- | --- |
| `Hushframe-<version>-x64.zip` | *at release* |
| `Hushframe-<version>-x64-setup.exe` | *at release* |

Third-party notices and license texts ship in the `licenses` folder. The playback engine's
component inventory is in [native-inventory.json](../verification/m6/native-inventory.json).
