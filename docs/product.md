# Product specification

Status: first-release specification. See [roadmap](roadmap.md) for implementation status.

M0 and M1 are verified locally, including video/audio, basic transport and safe render teardown.
M2 adds the core product interface, native single-file picker, volume/mute/speed and fullscreen.
M3 adds audio/subtitle selection and external subtitles; P03/P04 pass locally with generated text and
DVD bitmap fixtures, attached fonts and the audio-track output difference are checked, and PGS remains ([M3 evidence](../verification/m3/README.md), [desktop-controlled run](../verification/manual-run-2026-12-02.md)).
M4 adds the queue, saved playlists, import/export, history and resume; P05/P06 pass locally
and native dialogs, pointer drag and two-window conflicts pass in the [desktop-controlled run](../verification/manual-run-2026-12-02.md) ([M4 evidence](../verification/m4/README.md)).
M6 packages Hushframe as a portable ZIP and per-user installer; P12 package checks pass on the development machine, and a separate clean-machine run remains ([M6 evidence](../verification/m6/README.md)).
M5 measures P10 efficiency budgets, a codec/4K/subtitle matrix, a 60-minute soak and the P11 privacy check, all passing locally ([M5 evidence](../verification/m5/README.md)).
P01/P02/P07/P08 still have partial release evidence: physical
input/DPI/accessibility and broad recovery coverage remain pending. See [M2 evidence](../verification/m2/README.md).
See [M1 evidence](../verification/m1/README.md) for the exact checks and limitations.

## Purpose

Create an open-source desktop media player that makes everyday local viewing pleasant: open a file quickly, watch without visual clutter, choose tracks easily, and continue later. Efficiency means measured responsiveness, bounded background work, and sensible hardware use. It does not imply a blanket performance advantage over VLC.

Primary user: an individual who regularly watches local videos or listens to local audio and wants a focused replacement for a general-purpose player. The first release is for Windows; later versions may support Linux and macOS.

## Product principles

1. Playback remains responsive while controls, queues, and local storage change.
2. Video is the visual focus. Controls are discoverable and usable by keyboard.
3. Failures explain the next action: retry, locate a file, change decoding mode, or open another item.
4. Local playback works offline. Preferences, history, and playlists stay on the device.
5. Compatibility claims come from a published test matrix.
6. Defaults are restrained; advanced engine options are outside the ordinary viewing flow.

## First-release requirements

| ID | Requirement | Acceptance criterion |
| --- | --- | --- |
| P01 | Open local media | File dialog, file drop, and command-line file arguments open supported fixtures, including spaces and non-ASCII paths |
| P02 | Playback controls | Play/pause, stop, seeking, volume/mute, fullscreen and speed work without duplicate commands or a frozen UI |
| P03 | Track selection | Available audio and subtitle tracks have meaningful labels; switching updates confirmed selection |
| P04 | External subtitles | SRT, ASS/SSA and WebVTT target fixtures can be selected explicitly; timing adjustment and disable work |
| P05 | Queue and playlists | Add, remove, reorder, select, save, reopen, and export/import supported playlists without modifying source media |
| P06 | Resume | Eligible videos reopen at the documented saved position; start-over and history clearing work |
| P07 | Audio playback | Audio-only fixtures expose time, transport and track controls without a blank-video error |
| P08 | Reliability | Bad, missing, or unsupported files produce recoverable states; the next valid item can play |
| P09 | Usability | Core actions are keyboard accessible, focus is visible, and controls remain usable at supported display scaling |
| P10 | Efficiency | Run and publish the agreed benchmark suite; meet or explicitly revise provisional budgets with evidence before release |
| P11 | Privacy | No telemetry, and no network access during ordinary local playback. Online lookups run only when asked for or when their setting, off by default, is on |
| P12 | Distribution | A clean Windows machine can launch the packaged player with its documented prerequisites and native dependencies |
| P13 | Everyday controls | Picture shape and zoom, snapshots, jump to time, frame steps, A–B loop, chapters, audio delay and output device, shuffle, folder opening, subtitle appearance, media information and editable shortcuts work as described in [playback](playback.md) and [design](design.md); see the [evidence](../verification/everyday-features.md) |
| P14 | Extras | Queue search and sorting, mini view, icon next to the clock, taskbar buttons, closing when the queue ends, visuals, online subtitles, cover art, update checks and interface languages work as described in [design](design.md); see the [evidence](../verification/extras.md) |
| P15 | Effects and bookmarks | Equalizer and presets, volume evening, compressor, space effects, stereo mode, pitch, surround passthrough, colors, rotation, flips, picture filters, deinterlacing and named bookmarks work as described in [playback](playback.md); see the [evidence](../verification/effects-and-bookmarks.md) |

For P10, all mandatory budgets must pass on the designated reference machine or be revised before release with a recorded rationale. An unmeasured result does not satisfy the requirement.

## Scope details

- One application window and one active playback engine instance per process.
- One visible queue; named saved playlists are managed from the queue panel.
- Recent files capped at 100 visible records. Resume storage is described separately in the [data model](data-model.md).
- Playback speed range 0.25x to 4x; preserve pitch where the engine supports it.
- Volume range 0 to 150 percent; above 100 amplifies and can distort.
- Explicit subtitle loading plus same-folder, same-basename subtitle discovery.
- Relative playlist file paths resolve against the playlist's directory.
- No background full-disk media indexing in the first release.
- Opening files while a window is open uses that window, unless turned off in Settings. Launching without files still opens another window; persisted queue saves use the revision checks in the data model.

Detailed behavior belongs to [playback](playback.md); appearance belongs to [design](design.md).

## Deferred features

Network URLs and streaming UI, internet media extraction, DRM streaming, casting, disc menus, DVD/Blu-ray navigation, native HDR output certification, Dolby Vision certification, recording/transcoding, frame interpolation, AI enhancement, plugins, cloud sync, mobile apps, and a searchable indexed media library are outside the first release.

Local HDR-encoded files may be evaluated for SDR tone-mapped playback. That does not certify an HDR output pipeline. Network paths supplied by the user are best effort and excluded from local performance guarantees.

## Main user journeys

### Watch a file

Open or drop a file, see loading feedback, then playback. Controls appear on interaction. Choose subtitles or audio without leaving the viewing context. Closing preserves an eligible resume point.

### Watch a group of files

Drop multiple media files to populate the queue, play the first item, reorder upcoming entries, and continue in order. A broken entry is marked and skipped once; a queue of broken entries terminates in a recoverable state.

### Continue a video

Reopen an eligible video, resume automatically after loading, and briefly display a start-over action. Reaching completion clears the resume point. See exact eligibility thresholds in [playback](playback.md).

### Listen to audio

Open an audio-only file and use the same transport and queue. Show title and artist when available; show embedded cover art, or a quiet static placeholder without it. Visuals can be chosen and are off by default.

## Release success

Every P01-P12 requirement has linked test evidence. The first release must have no known crash, persistent data-loss, or core-playback blocker in its declared matrix. Comparison with VLC uses the same fixtures, machine, decoder mode, output size, and recorded versions. Neither universal format support nor superior resource usage is claimed in advance.

## Change control

Keep new feature requests in the roadmap backlog until their acceptance criteria and effects on playback, storage, tests, and packaging are understood. Use a decision record for changes to the agreed stack or thread/render model.
