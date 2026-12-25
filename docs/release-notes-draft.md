# Release notes draft: Velour 0.1.0-alpha.3 (second preview)

Status: **draft, not published.** Remove this section when publishing. Still to fill in or decide at release, following the
[release procedure](releasing.md#release-procedure):

- [ ] Release date and the checksums at the end.
- [x] Online subtitles: the release candidate includes the project's OpenSubtitles key (`online_subtitles: true`).
- [x] Repeat the checks under "Verified on" with the release candidate ([results](../verification/m6/README.md#current-velour-release-candidate-not-published-010-alpha3-2026-12-25)).
      A new build needs them again.
- [x] Sign in to OpenSubtitles with a real account.
- [x] Run the scripted install and upgrade on the current candidate ([results](../verification/m6/alpha3-install-checks-9a7a880.json)).
- [x] Move, snap and resize the window with a real mouse: done by the owner on the installed candidate, 2026-12-25.
- [x] Run the 60-minute playback on the current candidate ([results](../verification/m6/alpha3-measurements-9a7a880.json)).
- [ ] Install by hand on a clean PC, then update the clean-PC limit below.

Everything below links to the evidence it rests on; do not add claims without evidence.

## What Velour is

A focused, offline media player for local video and audio files on Windows. No account, no
telemetry and no online lookup unless you ask for one or turn it on. Licensed GPL-3.0-or-later ([ADR 0009](decisions/0009-m6-release-identity.md)).

## Changes since 0.1.0-alpha.1

- **A new name:** Hushframe is now Velour. It takes over your settings, history and playlists when it first starts,
  and setup offers to remove Hushframe. Choose Velour again for file types you had set to open with Hushframe.
- **Please replace 0.1.0-alpha.1.** Its playback engine contains a component whose license cannot be
  combined with Velour's. This version uses a different engine build. Teletext subtitles in TV recordings are no
  longer available. Settings, history and playlists are kept when you upgrade.
- **A new look:** the picture fills the window and the controls float over it. A home screen shows recent files with
  pictures and how far you got, and the queue shows a picture for each file. The menus are behind one menu button.
- **Faster and lighter:** videos open sooner, the app closes at once, and video takes less power and much less memory. Above
  720p, very fine detail can look slightly rougher than before when the window is smaller than the video.
- **Safer playlists:** an imported playlist can no longer make Windows contact another computer. Files on
  other computers are skipped with a message, unless the playlist is on the same network share.
- **Online subtitles** no longer need your own API key. Sign-in details saved by 0.1.0-alpha.1 are not reused.
- **Fixed:** the screen turning off during a video; 4K stuttering on integrated graphics; the picture freezing when going
  fullscreen; slow closing on laptops with two graphics chips; a command window opening beside the app; files opened in the first moments after launch not playing; a freeze when a sound device refused surround passthrough; stepping past the last frame ending the
  video; a warning about saved data from a newer version disappearing at startup; several small layout flaws.

The [changelog](../CHANGELOG.md) has the full list.

## Features in this preview

- **Playback:** local video and audio, play/pause, stop, seek (keyboard ±5 s and ±30 s, or drag),
  volume up to 150% and mute, speed 0.25×–4×, fullscreen, and Auto (hardware-assisted) or Software
  decoding. Jump to a time, step frame by frame, loop between two points and move by chapter.
- **Picture and sound:** aspect ratio, crop and zoom; PNG snapshots; audio delay; a choice of output
  device; media information. Equalizer, sound effects, pitch, colors, rotation, picture filters and
  deinterlacing. Surround passthrough is included but untested with a receiver.
- **Online subtitles:** search OpenSubtitles.com from the Subtitles menu. A few downloads a day need no
  account; a free account allows more.
- **Bookmarks:** named positions in each file.
- **Tracks and subtitles:** audio and subtitle track menus; SRT, ASS/SSA and WebVTT files, loaded
  explicitly or found next to the video; embedded text, DVD and Blu-ray (PGS) image subtitles;
  subtitle delay in 0.1 s steps; subtitle size, font, color and text encoding; subtitles move above the controls while they are showing.
- **Queue and playlists:** open or drop files or a whole folder to build a queue; reorder, remove,
  shuffle, repeat One/All; saved playlists with protection against edits from two windows; M3U/M3U8 import and
  M3U8 export.
- **Resume and history:** videos continue where you stopped (with Start over); recent files;
  history can be turned off or cleared, after a confirmation.
- **Keyboard and accessibility:** shortcuts can be changed, and media keys can work while
  another app is in front (off by default); F10 and Alt+letter reach the menus;
  a visible focus outline; controls are named for screen readers; layouts tested at 100–175%
  display scaling.
- **Packages:** a portable ZIP and a per-user installer that needs no administrator rights, never
  changes file associations, and keeps your data on uninstall unless you choose otherwise.

## Verified on

| Area | Result | Evidence |
| --- | --- | --- |
| Codecs and containers | H.264, HEVC 8/10-bit, VP9, AV1, MPEG-2, MPEG-4 Part 2 in MP4, MKV, WebM, MOV, MPEG-TS/PS and AVI; 4K; MP3, FLAC, WAV, M4A/AAC, Ogg/Vorbis and Opus audio, Software and Auto decoding | [M5 matrix](../verification/m5/README.md) |
| Subtitles | SRT, ASS, WebVTT, DVD bitmap, generated Blu-ray PGS, attached fonts | [M3 evidence](../verification/m3/README.md) |
| Performance | Launch, seek, memory and 1080p budgets pass on the reference machine; 4K played without dropped frames | [M5 evidence](../verification/m5/README.md) |
| Everyday controls | Picture, sound, loop, chapters, shuffle, folders, shared window and shortcuts | [Feature evidence](../verification/everyday-features.md) |
| New look | Layouts in five languages, window sizes, fullscreen and maximize, 4K against the previous look | [Interface evidence](../verification/capsule-interface.md) |
| Extras | Queue search and sorting, mini view, visuals, online lookups and four more interface languages | [Extras evidence](../verification/extras.md) |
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
- **Window frame:** the app draws its own. Windows 11 does not show its snap layouts when pointing at the maximize
  button; Win+Z and Win+arrow keys do not depend on that button. Moving, snapping and resizing were tried by hand on one screen setup.
- **The way the picture is drawn is new and was tested on one Intel graphics chip only.** If a video shows a wrong picture, try the
  Software decoding setting and please report it.
- **The very first start** after installing can take a second or more; later starts are faster.
- **Translations:** German, Spanish, French and Hindi were written by AI and not reviewed by native speakers.
- **Network playlists:** files on other computers that a playlist lists must be opened by hand.
- **Audio/video sync** is checked by the engine's own estimate, not with capture equipment.
- **Not included yet:** network streams, a media library, thumbnails on the seek bar, disc
  playback, automatic updates, and Linux/macOS builds ([roadmap](roadmap.md#deferred-backlog)).
- Files opened from Explorer use the window that is already open. Starting Velour without a file
  opens another window; the two windows share saved playlists safely.

## Download and verify

Filled in at release from `SHA256SUMS.txt` produced by `scripts/package_windows.py`:

| File | SHA-256 |
| --- | --- |
| `Velour-0.1.0-alpha.3-x64.zip` | `e60f07b96f1a43f75e8647b85e3de7a7c1a33ed96a19541330730b19b1f8417a` (candidate) |
| `Velour-0.1.0-alpha.3-x64-setup.exe` | `da8fb9648bd7b44d93ad542e8b58819dfdc38fbd0bcc20c85d13269cacb646de` (candidate) |

Third-party notices and license texts ship in the `licenses` folder. The playback engine's
components and their sources are in [components.json](../packaging/native/components.json).
