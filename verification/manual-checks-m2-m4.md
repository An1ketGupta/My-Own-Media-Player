# Manual checks for M2, M3, M4 and newer features

These are the acceptance checks that automated runs cannot establish. They need a person at the
machine with a physical keyboard, mouse, speakers or headphones and, for some steps, Narrator and a
second monitor. Allow about 30–40 minutes for M2–M4, plus time for the newer features. Record what you actually observe; leave a box unticked
and write a note when something differs. The results feed the M2–M4 evidence records
([M2](m2/README.md), [M3](m3/README.md), [M4](m4/README.md)).

## Before you start

- Build is current: `cargo build --release --locked`.
- Do not run benchmark or verification scripts at the same time; they open their own windows.
- Test files are in `.build\manual\fixtures` (generated, not personal media). If that folder is
  missing, create it with the commands under [Create the test files](#create-the-test-files). Settings, history
  and playlists for these checks go to `.build\manual\data`, not your normal profile.

Start the player with this command (run from the repository folder). Use the same command for
every step unless a step says otherwise:

```powershell
& .\target\release\hushframe.exe --runtime-dir "$PWD\runtime\mpv" --data-dir "$PWD\.build\manual\data"
```

To start with a file, add its full path at the end, for example
`"$PWD\.build\manual\fixtures\video test.mp4"`.

### Create the test files

This needs Python and ffmpeg on PATH, and a `.build\manual` folder without `m1`, `m3` or `m4` in it.
The first command opens and closes player windows; the whole set takes about a minute and a half.

```powershell
python scripts\verify_m1.py --output-dir .build\manual\m1
python -c "import sys; from pathlib import Path; sys.path.insert(0, 'scripts'); import verify_m3, verify_m4; root = Path('.build/manual').resolve(); verify_m3.fixtures(root / 'm3', 'ffmpeg'); verify_m4.fixtures(root / 'm4', 'ffmpeg')"
New-Item -ItemType Directory -Force .build\manual\fixtures | Out-Null
Copy-Item '.build\manual\m1\video test.mp4', '.build\manual\m1\audio test.wav', '.build\manual\m1\invalid media.bin' .build\manual\fixtures
Copy-Item .build\manual\m3\*, .build\manual\m4\* .build\manual\fixtures -Recurse -Force
python scripts\pgs_fixture.py .build\manual\fixtures
```

The two attached-font files are not generated. Skip that item if you do not have them; it was
checked in the desktop-controlled run.

Result key: tick the box for pass; for a failure, write what happened after the item.

A desktop-controlled run of most of these items is recorded in
[manual-run-2026-12-02.md](manual-run-2026-12-02.md). The boxes here stay for a person's own
observations with physical devices.

---

## M2: Core interface

### Keyboard and focus (mouse untouched)

Open `video test.mp4` with Ctrl+O, typing the path in the dialog and pressing Enter.

- [ ] Ctrl+O opens the file dialog in front of the player, with focus in the dialog.
- [ ] Space pauses and resumes; the transport shows the matching state.
- [ ] Left/Right seek 5 s; Shift+Left/Shift+Right seek 30 s.
- [ ] Up/Down change volume by 5; M mutes and unmutes, and the volume icon changes.
- [ ] F enters fullscreen; F or Esc leaves it.
- [ ] Tab and Shift+Tab move a clearly visible focus ring through every transport control in a
      sensible order, without getting stuck.
- [ ] With a transport button focused, Space activates that button (not play/pause).
- [ ] With the seek or volume slider focused, arrow keys adjust that slider only.
- [ ] Tab reaches the menu bar; in an open menu, arrow keys move, Enter activates and Esc closes.
- [ ] F10 puts focus on File; Left/Right move along the menu bar. Alt+F, Alt+P, Alt+A, Alt+S and
      Alt+V open File, Playback, Audio, Subtitles and View. A clear blue outline shows the focused
      entry at every step.
- [ ] Ctrl+, opens Settings; Esc closes it. Esc closes a popup first, then the panel, then
      fullscreen.
- [ ] Typing in a text field (Settings language fields, or the playlist name in the queue panel)
      does not trigger shortcuts: Space, M, F and arrows type or move the caret only.
- [ ] While video plays, controls hide after a few seconds; pressing Tab or a shortcut shows them.
- [ ] Ctrl+Q closes the window promptly.

### Mouse

- [ ] Dragging the seek bar previews the position; releasing seeks there once.
- [ ] Double-clicking the video toggles fullscreen.
- [ ] Clicking menus, transport buttons and the volume slider works on the first click.
- [ ] Hovering controls shows tooltips that describe the action.

### Picture and sound

- [ ] `video test.mp4` shows a moving picture with no tearing or black frames, and sound plays.
- [ ] `audio test.wav` plays sound; the audio-only screen keeps the transport visible.
- [ ] `invalid media.bin` shows a clear error message; opening `video test.mp4` afterwards plays.

### Screen reader (Narrator: Ctrl+Win+Enter to start and stop)

- [ ] Tabbing through the transport announces each control by name (Play/Pause, Seek, Volume,
      Mute, Fullscreen, and so on), not "button" or an empty name.
- [ ] Toggle states are announced (for example muted/unmuted, paused/playing).
- [ ] Disabled controls are announced as unavailable when nothing is loaded.
- [ ] Menu items and Settings controls are announced with their labels.

### Display scaling and monitors

Change scaling in Windows Settings > System > Display > Scale. Check each scale with a video
playing and with Settings open.

- [ ] 100%: text sharp, nothing clipped or overlapping.
- [ ] 150%: same.
- [ ] 200%: same.
- [ ] Shrinking the window to its minimum size keeps the transport usable and nothing overlaps.
- [ ] Fullscreen fills the screen; leaving it restores the previous size.
- [ ] With two monitors at different scales: dragging the window from one to the other re-scales
      text and controls correctly, and video keeps playing. (Skip and note if only one monitor.)

## M3: Tracks and subtitles

Open `tracks test.mkv`. It has two audio tracks (English 440 Hz tone, Japanese 660 Hz tone) and
three subtitle tracks (English text, French styled, German bitmap).

- [ ] Audio menu lists two tracks with readable labels. Switching to Japanese gives an audibly
      **higher** tone; switching back gives the lower tone.
- [ ] Subtitles menu lists three tracks plus Off. Each one, when selected, shows on the video;
      Off hides subtitles.
- [ ] The German bitmap subtitle appears as an image on the picture.
- [ ] Move the mouse while English subtitles show: the text moves up above the controls, and moves
      back down when the controls hide. Check text and bitmap subtitles.
- [ ] `[` and `]` shift subtitle timing by 0.1 s, with a short message; the delay resets when you
      open another file.
- [ ] Ctrl+Shift+O loads `styled.ass` and its styling (colors/position) appears.
- [ ] Opening `subtitle test.mp4` loads its same-named sidecar subtitles automatically.
- [ ] Loading `garbage.ass` shows a clear message and playback continues.
- [ ] `unicode ü 字幕.vtt` loads and displays its text correctly.

`pgs test.mkv` is a generated Blu-ray PGS fixture (`python scripts/pgs_fixture.py
.build\manual\fixtures`). If you have a real Blu-ray rip (MKV with a PGS track, or a `.sup`
file), try that too and note what it was.
The attached-font check uses `attached font.mkv` and `no attached font.mkv`: the first renders in a
serif font, the second in the system sans-serif fallback.

- [ ] `pgs test.mkv` shows a white "PGS OK" caption in a box mid-picture; Subtitles > Off hides it.
- [ ] (Optional) A real Blu-ray PGS track displays and stays in sync.
- [ ] A subtitle using a font attached to the MKV renders in that font.

## M4: Queue, playlists and resume

Use `.build\manual\fixtures` for these files.

### Native file dialogs

- [ ] File > Open files: select `a first.mp4`, `b second.mp3` and `c third.flac` together
      (Ctrl+click). All three are queued and the first plays.
- [ ] File > Add to queue: select `# ünïcode 曲.mp3`. It is appended without interrupting playback.
- [ ] File > Export queue: the save dialog suggests `.m3u8`; save to `.build\manual\export.m3u8`.
      Saving over an existing file asks for confirmation first.
- [ ] File > Import playlist: choose `export.m3u8`. Its items are appended to the queue.
- [ ] Cancelling each dialog leaves the queue unchanged.

### Queue panel with the mouse (Ctrl+L)

- [ ] Drag a file from Explorer onto the window; it opens.
- [ ] Drag an entry to a new position; the order changes and playback is not interrupted.
- [ ] Double-click an entry to play it.
- [ ] The remove (✕) button removes an entry; the file on disk is unchanged.
- [ ] With 100+ entries (Add to queue several times), scrolling the panel stays smooth.
- [ ] Widening the window past about 900 pixels docks the panel at the side; narrowing it turns the
      panel into an overlay.

### Two windows on the same data

Start the player twice with the same command so both use the same data folder.

- [ ] In window A, save a playlist named `Shared`. Close and restart window B; its queue panel
      lists `Shared`.
- [ ] Load `Shared` in both windows, change the queue in each, and save `Shared` from each. The
      second save shows "This playlist was changed in another window" with Reload and Save as new,
      and nothing is lost.
- [ ] Change the queue in both windows. The later window shows a message that the saved queue was
      changed elsewhere, with Load the other queue / Keep this queue.

### Restore and resume

- [ ] Play `long video.mkv` to about 1 minute, then close the window. Restart: the queue is back,
      stopped, and nothing plays by itself.
- [ ] Press Play: it continues near 1 minute with `Resumed at …`; Start over goes back to 0.
- [ ] Saving a new playlist under a name already in the list (try different capitals) asks
      whether to Replace it or Save as new; Save as new creates `Name (2)`; Cancel changes nothing.
- [ ] Delete on a saved playlist asks first; Cancel keeps it, Delete playlist removes it.
- [ ] Settings > History > Clear history… asks first, and "History cleared." appears afterwards.
- [ ] Settings > History > Clear history removes recent files and resume points but keeps
      playlists and the queue.

## Newer features

- [ ] Ctrl+E opens the equalizer. Turning it on and moving a band changes the sound at once, and the
      settings are still there after a restart.
- [ ] Changing the stereo mode and pitch is audible and does not interrupt playback.
- [ ] R rotates the picture; Picture colors changes it, and its reset restores it.
- [ ] B adds a bookmark. Ctrl+B lists it; rename it, seek to it and delete it.
- [ ] Ctrl+M opens the mini view. Drag and resize it; Esc restores the full window.
- [ ] Turn on Show an icon next to the clock. The icon looks right; clicking it hides and shows the
      window, and its right-click menu works.
- [ ] Pointing at the taskbar button shows working Previous, Play/Pause and Next buttons.
- [ ] With `audio test.wav` playing, Audio > Visuals shows Bars, Waves and Stereo scope.
- [ ] Each interface language can be chosen under Settings > Appearance, and no text is cut off.
- [ ] In a build with the app's OpenSubtitles key, Subtitles > Find subtitles online works without signing in,
      finds subtitles for a real video and attaches the chosen ones.

---

## After the checks

Send the result list (ticks and notes) back, and the evidence records, roadmap and changelog will
be updated with your observations. A failure becomes a tracked defect rather than a pass.
