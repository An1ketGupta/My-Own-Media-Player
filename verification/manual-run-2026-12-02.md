# Desktop-controlled acceptance run, 2026-12-02

This record covers the [M2–M4 manual checklist](manual-checks-m2-m4.md) items that were run by
desktop control on the development machine. It is separate from the automated evidence in
[M2](m2/README.md), [M3](m3/README.md) and [M4](m4/README.md).

## How the checks ran

- **Machine:** one 1920×1080 laptop panel, normally at 125% scale. 150%, 175% and 100% were set
  in Windows Settings and then restored to 125%. 175% is the largest scale Windows offers on this
  panel, so 200% could not be checked.
- **Input:** OS-level mouse and keyboard events (`SendInput`), going through the same Windows input
  path as a physical device, including native dialogs. No physical key or button was pressed.
- **Builds:** release builds at commits a8830d8 (before fixes) and ea304d7 (after the fixes below).
- **Data:** isolated test data via `--data-dir .build\manual\data`, and generated fixtures from
  `.build\manual\fixtures`.
- **Screen reader:** Narrator speech was not listened to. Instead, the UI Automation tree that
  Narrator reads was dumped (names, roles, toggle states, values, enabled flags), and the focused
  element was read after each Tab press.
- **Sound:** the default output device was recorded with WASAPI loopback, and the dominant
  frequency was measured. This shows what the player sent to the speakers; nobody listened.

## Results

| Area | Result |
| --- | --- |
| Keyboard | Pass: Ctrl+O picker in front with focus; typed path opens. Space, ±5 s / ±30 s seeks clamp at the ends; volume Up/Down, M. Focused button takes Space. Enter opens a focused menu and Esc closes it. Text fields swallow shortcuts. Tab reveals hidden controls. Ctrl+Q closes promptly (stderr log empty). |
| Focus order | **Fixed** (15cbcd6): right-hand transport controls were reached Fullscreen → Queue → More. Now Tracks → More → Queue → Fullscreen, matching the screen. |
| Mouse | Pass: seek drag previews and seeks on release; a held click seeks; double-click and F/Esc fullscreen; tooltips. **Fixed** (ea304d7): a click whose press and release arrive in one frame was ignored on the seek bar; it now seeks. |
| Picture and sound | Pass: video plays; loopback 440 Hz (RMS 0.087). WAV 660 Hz (RMS 0.049), and the audio-only screen keeps the transport. `invalid media.bin` gives a clear error, and the next file plays. |
| Screen-reader tree | Pass: named transport (Play (Space), Stop playback, Mute (M)/Unmute (M), Seek position and Volume percent sliders with values). Repeat On/Off states; Stop disabled when nothing is loaded. **Fixed** (15cbcd6): playlist name field (was empty), queue row buttons (were `✕`/`↑`/`↓`, now e.g. "Remove *name* from queue") and speed button (was `1×`, now "Playback speed 1×"). |
| Display scale | Pass at 100% and 150%: the window rescales live and text stays sharp. At 175% the restored window (1110×729 points) was larger than the work area until maximized; maximized fits. **Fixed** (9a7dd03): after a scale change the minimum window size stayed at its launch pixel size, so the window could be shrunk to 457×285 points with the transport clipped; it is now 640×400 points at any scale. |
| M3 audio tracks | Pass: Main (English) measured 440 Hz (RMS 0.107); after switching to Commentary (Japanese), 660 Hz (RMS 0.119). |
| M3 subtitles | Pass: English text, French styled ASS, German DVD bitmap, and Off. `]`/`[` show "Subtitle delay +0.2 s" and reset on the next file. Sidecar SRT/VTT are found and the SRT is selected. Ctrl+Shift+O opens a subtitle-filtered picker; `styled.ass` keeps its styling. `garbage.ass` shows a clear message and keeps the current subtitle. `unicode ü 字幕.vtt` shows its name in the menu and renders Arabic, Japanese and Devanagari. |
| M3 attached font | Pass after the fixture was rebuilt (see below). The ASS style names DejaVu Serif, which is not installed. With the font attached it renders serif; without it, it falls back to sans-serif. Checked in the player and directly in libmpv. |
| M4 dialogs | Pass: multi-select open queues three files in order and plays the first. Add to queue appends without interrupting playback. Export writes M3U8, and re-export asks "replace it?" (No by default) before overwriting. Import appends 2 items and reports "2 lines were skipped". Cancelling Add, Import or Export changes nothing. Queue buttons are disabled while a picker is open. |
| M4 queue panel | Pass: drag reorder (the active marker follows its entry), double-click play, remove. The panel docks at 1100 points and floats at 800. |
| M4 two windows | Pass: both windows show the queue conflict banner with Load the other queue / Keep this queue. A stale playlist save shows "This playlist was changed in another window…" with Reload / Save as new, and Reload applies the other window's order. |
| M4 restore and resume | Pass: after Ctrl+Q and relaunch, the queue and active entry are restored and nothing plays by itself. Resume shows "Resumed at 0:47" with Start over. Clear history empties recent files and resume points (checked in SQLite), keeps playlists and the queue, and the next resume starts at 0:00. |

## Fixture correction

The first attached-font fixture could not prove anything. Its only cue started at 0.000 s, and
libmpv never activated it (`sub-text` stayed empty even in a bare libmpv session). It also used an
Office symbol font with no Latin glyphs, so libass fell back for every character. Both MKVs were
rebuilt with the cue at 0.3–29.5 s, the default flag set, and the DejaVu Serif font, uninstalled
and copied from a local Python package, either attached or not. The fonts and fixtures stay local
and are not committed.

## Findings not fixed in this run

- While the controls are visible, they cover subtitles placed at the bottom of the picture. The
  subtitles show again once the controls hide. **Fixed** afterwards: subtitles move above the
  visible controls and return when they hide (checked with app captures).
- After a scale change makes the restored window larger than the work area, it is not clamped back
  on screen. At launch on 125%, part of the window starts off-screen. **Fixed** afterwards: the
  window is fitted to the monitor's work area at launch and after each scale change.
- A saved playlist's button keeps its old entry count after Reload in the stale window, until the
  next restart. **Fixed** afterwards: loading a playlist refreshes the saved-playlist list.
- Saving under an existing name creates a second playlist with the same name, which the data
  model allows. Delete has no confirmation or undo. Clear history gives no confirmation message.
  **Fixed** afterwards: same-name saves ask Replace / Save as new / Cancel; Delete and Clear history
  ask first, and Settings confirms "History cleared.".
- Arrow keys do not visibly move within an open menu. The menu-bar focus indicator is faint. There
  is no Alt/F10 menu access. The native picker is unowned by design (ADR 0006). **Fixed**
  afterwards: a 2-point accent outline marks the focused control, including menu entries; F10 and
  Alt+F/P/A/S/V reach the menus.

## Not covered

- Physical devices.
- Narrator speech.
- Two monitors with different scales, because there is one display.
- 200% scale.
- PGS subtitles, because there is no encoder for a fixture.
- Dropping files from Explorer.
- 100+ entry scrolling by hand (the 10,000-entry queue is covered by the M5 benchmark).
