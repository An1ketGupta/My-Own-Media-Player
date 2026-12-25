# Changelog

User-visible changes and significant repository milestones are recorded here. Published builds are on the [releases page](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases).

## Unreleased

## 0.1.0-alpha.4 (2026-12-25)

The third public preview: an unsigned Windows x64 installer and portable ZIP. [Release](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.4)

- **Clicks count the first time while a video plays.** With 60 frames per second, buttons and the volume bar often needed
  several clicks or answered late, because the app spent most of its time waiting for the display.
- **Quick taps move every slider.** A fast tap on a touchpad was ignored by the volume bar.
- **The project has a new address,** `An1ketGupta/Velour-Open_Source_Media_Player`. The update check, the download page and
  all links use it. Earlier versions keep working, because GitHub forwards the old address.

## 0.1.0-alpha.3 (2026-12-25)

The second public preview, and the first under the name Velour: an unsigned Windows x64 installer and portable ZIP.
0.1.0-alpha.2 was not published. [Release](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.3)

### Changed

- **Opens faster.** The first picture of a video appears about a third sooner, while the sound device is still starting.
- **Video takes much less memory, graphics work and power.** The whole window is now drawn with Direct3D, and H.264 frames go
  from the decoder to the screen without a copy. Very fine detail above 720p can look slightly rougher in a window
  smaller than the video. The `--opengl` option is gone.
- **Jumping around in a video raises memory use much less.** It used to stay high for the rest of the session.
- **Controls react at once while a video plays.** They used to wait for the next video frame.
- **Closes about three times as fast.** Your place, queue and settings are saved first, then the app ends at once.
- **The app is now called Velour.** It was Hushframe. The first start takes over your settings, history, playlists and
  saved OpenSubtitles account. If Hushframe is still open, Velour uses the same data and moves it at a later start.
  Setup offers to remove an installed Hushframe. A file type you set to open with Hushframe must be set again, and new
  snapshots go to a Velour folder in Pictures.
- **A new icon:** a red curtain drawn aside from a play mark.
- **Rose instead of blue** for buttons, bars, chosen entries and visuals, to match the icon. Errors are now amber.
- **A new look.** The picture fills the window with rounded corners, and the controls float over it: a capsule at
  the bottom, and small bars at the top for the menu, queue, mini view, fullscreen and window buttons. The six
  menus are behind one menu button; F10 and Alt+letter still work.
- **Home screen** with a drop area and up to six recent files, each with a picture, the time left and how far it
  was played. A click continues there.
- **Queue** as a rounded card with a picture and folder for each file. Saved playlists have their own page in it.
- Volume, tracks and less used controls open from symbols, so the controls have the same size in every language.
- **Online subtitles** no longer ask for your own API key. A few downloads a day need no account; signing in
  with a free OpenSubtitles.com account allows more. Sign-in details saved by 0.1.0-alpha.1 are not reused.
- The playback engine is a newer libmpv build (0.42.0-dev-gaf4a2cd74). The one in 0.1.0-alpha.1 contains the
  zvbi teletext library, parts of which are GPL-2-only and cannot be combined with this app's license.
  Teletext subtitles in TV recordings are no longer available.
- Packages include the license text and exact source revision of every library inside the playback engine.
- `serde_json` is updated to 1.0.157, which fixes three published advisories.

### Fixed

- An imported playlist could make Windows contact a server chosen by whoever wrote it. Files on other computers
  are now skipped with a message, unless the playlist is on the same network share.
- Starting the app no longer opens a command window beside it. If the app cannot start, the reason is shown in a
  message box.
- A file opened in the first moments after launch was not played, and a message said the playback components were
  unavailable. It now plays as soon as they are ready.
- Stepping past the last frame could end the video instead of staying paused on it.
- After Stop, the window could keep showing the last picture until the mouse moved over it.
- The buttons on the "could not be opened" screen are centered under the message, the Sort button no longer
  breaks its label in narrow Spanish windows, and subtitle files you add keep their full name in the menu.
- The screen could turn off, or the computer go to sleep, while a video played. Video now keeps the screen on, and
  sound keeps the computer awake. Nothing is held while playback is paused or stopped.
- Going fullscreen could freeze the picture for two seconds or more on some graphics chips.
- 4K video dropped frames on integrated graphics, most of all in fullscreen. Drawing it now needs a little over half
  of the graphics chip instead of nearly all of it.
- Closing the app could take two to four seconds to finish in the background on laptops with a second, NVIDIA
  graphics chip. The app no longer wakes that chip.
- The app could freeze when a sound device refused surround passthrough.
- A warning about saved data from a newer version could disappear when the app was started with a file.

## 0.1.0-alpha.1 (2026-12-22)

The first public preview: an unsigned Windows x64 installer and portable ZIP. Both files were withdrawn on
2026-12-22 because of the engine license problem described above. [Release](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.1)

### Added

- **Position:** jump to a typed time, next and previous frame, A–B loop, and chapters with marks on the
  seek bar.
- **Picture:** a Video menu with aspect ratio, crop, zoom and PNG snapshots.
- **Sound:** audio delay, a choice of output device, and volume up to 150%.
- **Subtitles:** size, font, color and text encoding.
- **Queue:** shuffle, and Open folder. Folders can also be dropped or passed as arguments.
- **Window:** always on top, media information, and opening files in the window that is already open
  (can be turned off in Settings).
- **Queue search and sorting:** find entries by name with Ctrl+F, and sort by name, folder or file type.
- **Mini view:** Ctrl+M shrinks the window to the picture and one row of controls, above other windows.
- **Icon next to the clock:** optional; click it to hide or show the window, right-click for playback
  controls.
- **Taskbar preview buttons:** previous, play/pause and next.
- **Online subtitles:** Subtitles > Find subtitles online searches OpenSubtitles.com with your own account
  and API key, and attaches the chosen subtitles. They come back when you open the same video again.
- **Cover art:** Audio files without a cover use an image named cover, front, folder or album beside them.
  Audio > Find cover art online searches MusicBrainz; a setting (off by default) does it for every file.
- **Update checks:** Settings can check GitHub for a newer version, on request or once a day at startup
  (off by default), and open the download page. Nothing is downloaded or installed.
- **Visuals:** Audio > Visuals draws bars, waves or a stereo scope for files without video.
- **Languages:** the interface is available in German, Spanish, French and Hindi as well as English. It
  follows Windows unless a language is chosen under Settings > Appearance.
- **Equalizer and sound effects:** Ctrl+E opens a ten-band equalizer with presets, volume evening, a
  compressor and effects for headphones, wide stereo and room echo.
- **Stereo mode and pitch:** swap or isolate channels, play in mono, and change pitch without speed.
- **Surround passthrough:** send Dolby Digital, DTS and other surround formats to a receiver. If the
  sound device refuses, playback continues with decoded sound.
- **Picture effects:** colors, rotation, flips, sharpening, noise reduction and smoother color bands.
- **Deinterlacing:** automatic for recordings marked as interlaced; D switches it on or off.
- **Bookmarks:** press B to mark a position, and Ctrl+B to name, open or delete bookmarks.
- **Close at the end:** Playback > Close when the queue ends closes the window after the last item.
- **Shortcuts:** every shortcut can be changed under View > Keyboard shortcuts. Media keys and global
  shortcuts can work while another app is in front; this is off by default.

### Fixed

- Play pressed right after a frame step starts playback; the key press could be lost.
- Audio files with cover art are treated as audio: the cover, title and controls stay visible, and playback
  starts at the beginning instead of resuming.
- Open path is ready for typing or pasting as soon as it opens, replaces the path from last time, and
  accepts the quotes that Copy as path adds in Explorer.
- Web addresses get a clear "not supported" message instead of being queued as files that couldn't play.
- The floating queue shows its title once, and counts say "1 item" instead of "1 items".
- Text copied in other apps can be pasted into Hushframe's text fields, including the file path box.
- A finished video keeps its last frame on screen instead of showing the audio screen, and seeking to
  the end while paused no longer skips to the next item.
- Queue items that couldn't be played show a leading warning mark that narrow panels cannot cut off.
- Windows Setup rejects occupied first-install destinations before it can replace unrelated files.
- The local upgrade verifier preserves existing state when a backup fails partway through.
- The performance verifier retains samples from interrupted tests and reports sessions where it restored a minimized window.

- M3U8 exports preserve filenames beginning with `#` and resolve relative launch paths before
  writing. The player reports an error if the export would exceed its import limits.

- Hosted CI: the missing-runtime check no longer fails the job after passing (GitHub ends `pwsh`
  steps with `exit $LASTEXITCODE`). `actions/checkout` moves to v5 (Node 24).

- Pause and play are confirmed by the engine within about 70 ms (p95), down from about 290 ms.

- Tab now moves through the right-hand transport controls in screen order (Tracks, More, Queue,
  Fullscreen) instead of reverse.
- Screen readers announce the playlist name field, queue row buttons (for example "Remove *name*
  from queue") and the speed button ("Playback speed 1×"). Long queue names truncate instead of
  running under the row buttons.
- The window keeps its 640×400 minimum size after the display scale changes.
- A quick tap on the seek bar (press and release in one frame) now seeks.
- The window is moved, and shrunk if needed, onto the usable desktop at launch and after a display
  scale change, so its title bar and transport are never left off-screen or under the taskbar.
- Deleting a saved playlist and clearing history now ask for confirmation, and Settings shows
  "History cleared." afterwards. Saving a playlist under a name that is already used asks whether
  to replace it or save as `Name (2)` instead of silently creating a second one. Saved playlist
  entry counts refresh after Reload.
- Menus work from the keyboard: F10 moves focus to the menu bar, Alt+F/P/A/S/V open the File,
  Playback, Audio, Subtitles and View menus, and arrow keys move through an open menu. Whatever has
  keyboard focus, including menu entries, now shows a clear accent outline.
- Subtitles move up above the controls while they are showing, instead of being hidden behind
  them, and return to the bottom when the controls hide.
- These were found in a [desktop-controlled acceptance run](verification/manual-run-2026-12-02.md)
  of the M2–M4 manual checklist.

### Added

- A draft of the first preview's release notes (`docs/release-notes-draft.md`), unpublished, with features, known limits and evidence links; the packaged README lists the menu keys.
- `scripts/verify_upgrade.py`: installs an older and a newer installer in turn and checks the
  version, engine, untouched state files, a surviving saved playlist and a clean uninstall. It
  passes for 0.1.0-alpha.1 → a test-only 0.1.0-alpha.2 build
  ([evidence](verification/m6/upgrade-check.json)).

- `scripts/native_inventory.py` and [native-inventory.json](verification/m6/native-inventory.json):
  the playback engine's embedded build configurations, 17 component versions found in the DLL, and
  58 enabled components without an embedded version.

- Developer probe: a minimized test window is restored at once (not at the next step), and every
  record carries `window_restores`; `benchmark_m5.py` reports `runs_with_hidden_window`. This
  explains the M5 "30 s render stall": the desktop had minimized the test window.

- A generated Blu-ray PGS subtitle fixture (`scripts/pgs_fixture.py`) and an automated PGS session in
  `verify_m3.py`: the track is labelled `PGS image`, selected by default, drawn, hidden by Off and
  shown again. See [M3 evidence](verification/m3/README.md).

- M6 Windows release packaging, complete locally. The product is now **Hushframe**
  (`hushframe.exe`) under GPL-3.0-or-later, with its own icon and version information.
  `scripts/package_windows.py` builds a portable ZIP and a per-user installer that needs no
  administrator rights, never changes file associations and keeps your data on uninstall unless
  you choose otherwise. Packages include third-party notices, license texts and build provenance.
  Settings and history now live in `Hushframe` folders; development data from the `MediaPlayer`
  folders is not migrated. See [M6 evidence](verification/m6/README.md).

- M5 complete locally: a codec/container matrix (H.264, HEVC 8/10-bit, VP9, AV1, MPEG-2,
  MPEG-4 Part 2; MP4, MKV, WebM, MOV, MPEG-TS/PS, AVI), 4K, subtitle-loaded and audio-format
  playback in Software and Auto, GPU memory sampling, and a rerun in which every performance
  budget passes on the reference machine. The 4K memory budget now names Auto mode. See
  [M5 evidence](verification/m5/README.md).

- M5 measurement: timing markers and engine frame counters in the developer probe, benchmark,
  60-minute soak and privacy scripts, and a [first local baseline](benchmarks/results/2026-12-02-m5/README.md).
  The queue panel now draws only visible rows, so a 10,000-entry queue stays responsive, and a
  window that cannot start shows a plain message. [M5 evidence](verification/m5/README.md)
  lists budgets that pass, three that are exceeded and what is not measured.

- M4 queue and persistence: open or drop several files to build a queue that advances at the end
  of each item, skips an unplayable entry once and stops when none can play. Previous/Next
  (PageUp/PageDown), Repeat Off/One/All, add, remove, reorder and clear in a queue panel (Ctrl+L).
  Saved playlists with revision conflict handling, M3U/M3U8 import and M3U8 export, recent files,
  video resume with `Resumed at` and Start over, History settings (record, resume, clear), and
  saved settings. A SQLite store and versioned TOML preferences live on a bounded storage worker;
  newer, corrupt or read-only data is preserved and playback continues. `--data-dir` isolates
  state. ADR 0008 and [M4 evidence](verification/m4/README.md) record native checks.

- M3 tracks and subtitles: Audio track and Subtitles menus plus a transport Tracks popup with
  meaningful labels, subtitles Off, explicit subtitle loading (Ctrl+Shift+O, menu or drop),
  bounded same-name sidecar discovery, 0.1-second subtitle delay (`[`/`]`, reset per item) and
  session Auto/Off/Always and preferred-language settings. Selections are confirmed by the engine
  and never attach to a superseded file. ADR 0007 and [M3 evidence](verification/m3/README.md)
  record native checks with generated SRT/ASS/WebVTT/DVD-bitmap fixtures; PGS, attached fonts and
  audible track confirmation remain pending.
- The developer interface probe restores a minimized test window before captures and waits for
  injected input to be handled, removing a frame-stall ordering failure in the M2 runner.

- M2 core interface: design tokens, native single-file picker and owned cancellation, compact menus,
  empty/loading/video/audio/error screens, opaque transport overlay, vector icons and named controls.
- Volume/mute/speed validated and coalesced on the engine worker, applied before autoplay and
  retained across files within a session; native observations confirm the values.
- Fullscreen, Shift seeks, focus-aware shortcuts, responsive controls, reduced-motion/always-visible
  session settings, help and diagnostics panels. Idle controls use bounded timers.
- Deterministic overlay/range/admission/contrast tests, font notices, native interface capture/input
  runner and [M2 evidence](verification/m2/README.md). Physical keyboard, screen-reader and
  cross-monitor DPI acceptance remain pending; no complete M2 gate or release certification is claimed.

- Owner-selected GitHub repository and an incremental delivery workflow: commit and push each
  coherent, checked change as work progresses, with standing agent authorization and explicit
  reporting of blocked pushes. This documents policy; it does not establish remote synchronization.

- Partial M0 foundation: single Cargo package, requested Rust 1.99.1 pin, exact direct requirements,
  OpenGL setup/error window, worker-owned dynamic libmpv adapter and headless initialization check.
- Pinned upstream runtime manifest, checksum-based acquisition/receipt checks, bounded diagnostics,
  foundation unit tests, Windows CI definition and Markdown validation script.
- ADR 0004 and an M0 evidence record separating source completion from blocked verification.
- An M0 verification runner with compiler/linker preflight, checked build/native commands and local
  JSON/output reports; execution confirms the missing linker, and tool installation/download attempts
  remain blocked by connection/socket restrictions.

- Initial product requirements and acceptance criteria for a Windows-first Rust media player.
- Interface design, architecture, playback semantics, compatibility targets and performance budgets.
- Data model, testing strategy, implementation roadmap, development and release guides.
- Dependency provenance, security/privacy boundaries, contributor/agent instructions and a reusable implementation prompt.
- Decision records for the Rust/egui/libmpv stack, OpenGL integration and local persistence.

### Verified locally, 2026-12-02

- M0: exact Rust/C++ SDK setup, dependency lockfile, runtime acquisition/checksums, Clippy,
  tests, release build, native initialization and desktop ready/error/retry/close checks.
- M1 complete locally: one-file video/audio playback, OpenGL FBO composition, pause/seek/stop/replay,
  generation-aware replacement, recoverable file errors and ordered worker/render shutdown.
- Software decode and Auto evaluated on generated H.264/AAC MP4 and PCM WAV; Auto reached
  d3d11va-copy, WASAPI selected, and the user confirmed picture and tone.
- Three real playback exercises, five timed close cases and 20 unit tests pass. The exercise caught
  and fixed a worker parking bug that could leave displayed progress stale after unpause.
- Confirm pause independently of an initially unknown position and reject stale decoder/audio
  property samples if a replacement is admitted while native reads are in progress.
- Added reproducible fixture/render verification, a normal-session CPU/memory baseline, retained
  JSON/PNG evidence and ADR 0005. Full product UI/DPI, codec matrix, performance budgets,
  persistence and clean-machine packaging remain later milestones.
