# Interface and interaction design

Status: product design specification with M2 core interface implemented: menus, empty/loading/video/audio/error screens, overlay transport, session settings, native file picker and fullscreen. [M2 evidence](../verification/m2/README.md) separates native automated input/capture checks from pending physical keyboard, screen-reader and cross-monitor DPI acceptance. M3 adds the Subtitles menu, audio track list, transport Tracks popup, subtitle picker and session subtitle/language settings ([M3 evidence](../verification/m3/README.md)). M4 adds the queue panel (beside the picture in wide windows, over it in narrow ones), recent files, the resume message with Start over, the History settings section and persisted settings ([M4 evidence](../verification/m4/README.md)). The layout below is the "Capsule" design chosen by the owner on 2026-12-23 ([ADR 0016](decisions/0016-capsule-interface.md)); evidence for M2–M6 shows the earlier layout. Dimensions are logical pixels unless stated otherwise.

## Visual direction

A dark, quiet application with the video as the strongest visual element. Use familiar transport symbols, precise labels, and a small number of panels.

The picture fills the window with a 10-pixel edge and rounded corners. Everything else floats over it in fully rounded bars: the menu button and title in the top left corner; queue, mini view, fullscreen and the window buttons in the top right; and one capsule with the playback controls near the bottom. There is no Windows title bar and no menu row. Modal dialogs are reserved for file selection and actions that need an explicit choice.

```text
+------------------------------------------------------------------+
|  ( ≡  Title )                   ( Queue Mini Full ) ( _  []  X ) |
|                                                  +-------------+ |
|                                                  | Queue    ⤨ ↻ …| |
|                    Picture                       | Find        | |
|                                                  | 1. Current  | |
|                                                  | 2. Next     | |
|   ( |<  (>)  >|  12:34 ------o------ 1:42:10 | Vol CC … )      | |
|                                                  +-------------+ |
+------------------------------------------------------------------+
```

This diagram defines information placement, not a pixel-perfect mockup.

## Design tokens

| Token | Value / rule |
| --- | --- |
| Window background | `#0E1014` |
| Stage behind covers and messages | `#15181F` |
| Panel surface: bars, capsule, cards, menus | `#1B1E26` |
| Raised control surface | `#2A303C` |
| Divider, unfilled part of a bar | `#3A4150` |
| Chosen entry | `#7A2E4A` |
| Meaningful control boundary | `#758298` |
| Primary text | `#F2F4F8` |
| Secondary text | `#B7BECC` |
| Accent / focus | Rose `#FF8FA9`; symbols on it `#2A0D16` |
| Error and warning text | Amber `#FFC46B`, so that it never looks like the accent |
| Video letterbox | `#000000` |
| Spacing | Multiples of 4; normal gaps 8/12/16/24 |
| Radius | Bars and round buttons: half their height; video 18; cover 32; drop area and queue card 28; recent files 20; windows 18; menus 14; buttons 10 |
| Body / secondary / heading size | 14 / 12–13 / 18; home title 28 |
| Typical control target | At least 36 x 36; symbols 40 x 40, play 52 x 52; row buttons in the queue 30 x 30 |
| Focus indicator | 2-pixel accent outline with visible offset |

On Windows, text uses the computer's own Segoe UI, with Semibold for names and headings; nothing is bundled. If it is missing, and on other systems, egui's built-in Ubuntu Light is used. Hack Regular shows diagnostics. System fallback fonts cover CJK, Devanagari, Arabic, and other scripts; never turn a missing glyph into an application error. License texts of the built-in fonts are retained under [packaging/fonts](../packaging/fonts/README.md); all icons are application-owned vector geometry with text tooltips and accessible names. Bundle no untracked font/icon asset.

Validate ordinary text at a contrast ratio of at least 4.5:1 and meaningful UI boundaries/focus indicators at least 3:1 against their actual background. The palette is a starting point; verify disabled, hover and overlay states as well.

Use an opaque panel surface behind transport text and controls so their readability does not depend on the video frame underneath. Fade the bars and the capsule together only while it becomes inactive; while one is used or has keyboard focus, all are fully visible.

## Window and layout

- Initial size: 1100 x 700, clamped to the available work area; minimum target: 640 x 400.
- Move the window by dragging the picture or the strip at the top; a double-click on the strip maximizes, on the picture it toggles fullscreen. A maximized window leaves the edge of a hidden taskbar free, so that the taskbar can come back. The outer 6 pixels of each edge resize the window.
- Queue card: 360 wide beside the picture by default, resizable. In windows narrower than 1000 it lies over the picture instead, so video remains usable.
- The capsule is at most 820 wide and 72 high and holds only symbols and times, so it fits the smallest window in every language.
- Preserve aspect ratio and letterbox by default. The Video menu offers other aspect ratios, crop and zoom for the current file.
- Menus taller than the window scroll and show a scroll bar.
- Recompute layout and physical-pixel render dimensions on resize and monitor/DPI changes.
- Fullscreen removes the edge, the rounded corners and the window buttons; the other bars and the capsule stay available. The window is one pixel taller than the screen: at exactly its size, some graphics drivers take over the display and freeze the picture while switching. On a screen below, that pixel row can be visible.

## Screens and states

| State | Presentation and available actions |
| --- | --- |
| Empty (home) | Drop area with Open files and Open folder, highlighted while files are dragged over the window; Resume queue when one was restored; recent files when enabled. No capsule |
| Loading | File name and unobtrusive progress indicator; open another item remains possible |
| Video playing | Video with transport shown on interaction |
| Paused | Last frame, visible transport, clearly indicated paused state |
| Audio only | Square cover art with rounded corners, or the chosen visual, above the title and artist; otherwise a simple music symbol, title/artist and transport |
| Ended | Retained last frame where available, replay action and queue access |
| File error | Short explanation, retry/locate/open actions; queue remains usable |
| Engine unavailable | Setup explanation and diagnostics access; file playback disabled |

While the controls are visible over video, subtitles move up just above them (never above mid-picture) and return to their normal position when the controls hide.

Controls do not disappear while paused, a menu is open, keyboard focus is inside them, the pointer is over them, seeking is in progress, or an actionable message is visible.

## Home

Under "Pick up where you left off", up to six recent files appear as cards in three columns, or two or one when there is less room. A card shows a picture, the name, and the time left with a progress bar; without a saved position it shows the folder. A click opens the file and continues there. Clear history asks first.

Pictures come from Windows, as in Explorer, and load in the background; until then, or when there is none, a film or music symbol is shown. Files on other computers always show the symbol, so that a list never contacts one.

## Menu

The button in the top left corner opens File, Playback, Audio, Video, Subtitles, View and Settings.

## Transport behavior

The capsule holds, in this order: previous, play/pause (the only filled button), next, elapsed time, seek bar, total time, volume, audio and subtitle tracks, and More. More has speed, stop, open files, video, media information, settings and keyboard shortcuts.

While video is playing, hide the capsule and the bars at the top after 2.5 seconds without relevant interaction and fade over 150 milliseconds. Pointer movement, focus navigation, or a transport shortcut reveals it. An accessibility preference disables hiding and animations. Audio-only playback keeps transport visible.

The seek bar shows elapsed and total time; unknown duration uses a neutral track with no draggable thumb. During dragging show the target timestamp, but issue the final seek on release. Small marks below the bar show chapter starts, and an accent bracket shows the A–B loop. Hover thumbnails are deferred. The final seek behavior and keyboard increments are specified in [playback](playback.md).

Volume opens a popup with a mute button, a 0-150 slider and the percentage; the symbol shows when sound is muted. Track labels combine name, language, codec when useful, and forced/default indicators; supply Audio 1 or Subtitle 1 when metadata is absent.

## Find subtitles online

Subtitles > Find subtitles online opens a panel. It shows the title guessed from the file name, the languages from the subtitle preferences and a Search button. Results list the release name with language, "Matches this file", "For hard of hearing", "Machine translated" and the download count; exact matches come first. A download is attached and shown at once, and the panel reports how many downloads are left today. No account is needed for a few downloads a day; Sign in… opens fields for an OpenSubtitles.com user name and password, and they also appear when the daily downloads are used up. The panel credits OpenSubtitles.com with a link and states what a search sends.

## Cover art and visuals

Files without video show their embedded cover, an image named cover, front, folder, album or albumart (JPEG or PNG) from the same folder, or a cover found online earlier, scaled to fit between the top bar and the title. Audio > Visuals replaces it with Bars, Waves or Stereo scope, drawn in the accent color on black; Off is the default. The choice is saved and applies to every file without video, and changing it does not interrupt the sound. Audio > Find cover art online is available when the file names its artist and has no cover; a short message reports the result. Reduce motion turns visuals off and disables the menu. The controls stay visible for audio, except over a cover or visual in fullscreen, where they fade as for video.

## Sound, color and bookmark panels

Equalizer and sound effects (Ctrl+E) has an on/off box, a preset list, a preamp and ten vertical band sliders of ±12 dB with their value above and frequency below, then Even out volume, Compressor and Surround effect. Changes are heard at once and there is no Apply button. The panel scrolls in small windows. Picture colors has five sliders from -100 to 100 and a reset. Every slider has a spoken name.

Bookmarks (Ctrl+B) lists the open file's bookmarks in time order: the time button seeks, the name is edited in place and saved when the field loses focus, and Delete removes it. Small accent triangles above the seek bar show bookmarks; chapter marks stay below it.

## Mini view

A 400 x 225 window in the bottom right corner of the usable desktop, above other windows. It shows the video or the audio screen and one row of controls: play/pause, previous, next, seek and back to the full window, and a close button in the top right corner. The menu and queue are hidden. The controls fade like the normal transport.

Drag the picture to move the window and resize it from its edges, down to 280 x 158. It reopens where it was last left in this window. Esc, the last button or Ctrl+M restores the full window's size, position, maximized state and always-on-top choice. Opening the queue, settings or another panel also leaves the mini view, because they need the space. Fullscreen works from the mini view and returns to it.

## Icon next to the clock and taskbar buttons

Settings has Show an icon next to the clock, off by default. Clicking the icon hides or shows the window; playback and the queue continue while it is hidden. Its menu has Show/Hide window, Play/Pause, Previous, Next and Close Velour, and its tooltip is the window title. The window can only be hidden while Windows shows the icon, and turning the setting off brings a hidden window back. Minimize and Close work as usual, and files opened from other apps show the window again.

Pointing at the taskbar button shows Previous, Play/Pause and Next under the window preview. They are always available and are disabled when they would do nothing.

## Queue and playlists

Each row shows a picture, the name and the folder, or that the file could not be played. The current item is filled with the color for chosen entries. Move up, move down and remove appear while the pointer is over a row or the keyboard is in it; they always exist for the keyboard and screen readers. Shuffle and repeat (off, all, one) are symbols in the heading, and More has sorting and Clear queue. Saved playlists opens a second page with saving, import and export. Support keyboard selection, drag reordering, add/remove, clear queue, save as a named playlist, and M3U8 import/export. Removing an entry never deletes its media file. Clearly distinguish Remove from queue from Clear history.

A search box sits above the list with a clear button; numbers beside results are positions in the whole queue. When nothing matches, say so instead of showing the empty-queue text.

For a save conflict between processes, preserve the draft and offer Reload or Save as new playlist. Do not silently overwrite another process's changes.

## Resume and feedback

After automatic resume, show `Resumed at 12:34` with a Start over action for 8 seconds. Keep the action reachable while focused. Errors remain visible until dismissed or superseded; informational messages can disappear after 3 seconds.

Useful messages include `This file could not be opened`, `The file has moved. Locate it to continue`, and `Your history could not be saved. Playback can continue`. Keep technical details in an expandable diagnostics view.

## Languages

The interface is available in English, German, Spanish, French and Hindi. Settings > Appearance > Language offers Same as Windows (the default) and each language by its own name; the choice applies at once and is saved. A Windows language without a translation gets English. Shortcut names follow the language, for example Strg+O in German. Names from files, technical values and the logs are not translated. Messages already on screen keep their language until they are replaced. To change or add text, write it in English inside `tr` or `tr!` and add it to every file in `locales/`; a test lists what is missing. See [ADR 0013](decisions/0013-interface-languages.md).

## Settings

M2 implements session-only decoding, speed, Reduced motion and Always show controls, plus diagnostics. M3 adds subtitle mode and preferred audio/subtitle languages. M4 saves these settings and adds the History section; Diagnostics log-level controls remain a target. Only one application panel is open at a time; Esc closes a popup, then that panel, then fullscreen.

Use a compact settings panel with clear section labels and immediate application of valid changes. Show persistence failure without discarding the current usable settings.

| Section | First-release controls |
| --- | --- |
| Playback | Auto/Software decoding, preferred speed, ordered audio languages |
| Subtitles | Auto/Off/Always mode and ordered subtitle languages |
| History | Record history, Resume videos, Clear history; explain that saved playlists and queue paths remain |
| Appearance | Reduced motion, Always show controls and Open files in the window that is already open; dark theme is the first-release theme |
| Diagnostics | App/engine versions, active decoder, log level, open local log folder, clear logs |

Disable Resume videos when history is off and explain why. Resume rules and retention belong to [playback](playback.md) and [data model](data-model.md). Changing a decoding setting may reinitialize playback; preserve position/pause when supported and show a recoverable error if the requested path is unavailable.

## Keyboard map

These are the defaults. View > Keyboard shortcuts lists every command: choose one, then press the new keys. Assigning a used shortcut moves it and says which command lost it. Keys that move focus, edit text, open menus or belong to Windows cannot be assigned, and Esc cancels. Menus and tooltips always show the current shortcuts. The same panel turns on media keys and global shortcuts for play, stop, next, previous, volume and mute; this is off by default because it takes those keys from other apps. Global shortcuts need Ctrl, Alt or a function key.

| Shortcut | Action |
| --- | --- |
| Ctrl+O | Open media files |
| Space | Play/pause |
| Left / Right | Seek -5 / +5 seconds |
| Shift+Left / Shift+Right | Seek -30 / +30 seconds |
| Up / Down | Volume +5 / -5 percentage points |
| M | Mute/unmute |
| F | Toggle fullscreen |
| Esc | Close the topmost popup/panel; otherwise leave fullscreen or the mini view |
| Ctrl+L | Show/hide queue |
| Ctrl+F | Search the queue |
| Ctrl+Shift+O | Load external subtitle |
| PageUp / PageDown | Previous / next queue item |
| [ / ] | Subtitle delay -0.1 / +0.1 seconds |
| Ctrl+T | Jump to time |
| , / . | Previous / next frame |
| L | Set loop start, then end, then clear |
| Shift+PageUp / Shift+PageDown | Previous / next chapter |
| J / K | Sound 0.05 seconds earlier / later |
| A / C / Z | Next aspect ratio / crop / zoom |
| Shift+S | Take a snapshot |
| V | Next visual for audio |
| T | Always on top |
| Ctrl+M | Mini view |
| Ctrl+I | Media information |
| Ctrl+, | Settings |
| Ctrl+Q | Close window |
| F10 | Move focus to the menu button |
| Alt+F / P / A / D / S / V | Open the File / Playback / Audio / Video / Subtitles / View menu |

Do not intercept character/arrow shortcuts while a text field, slider, menu, or native dialog owns the relevant input. Slider arrows adjust the focused slider. Space activates a focused button before acting as a global play shortcut. Do not process one action through both egui and mpv key bindings.

## Accessibility and motion

Enable eframe's supported accessibility integration and verify actual Windows screen-reader output. Keyboard access, focus order, readable labels, and high-DPI layout require manual checks. Use state text or icons alongside color. Avoid flashing, large backdrop blurs, live background video in menus, and endless idle animations. Reduced motion disables fades and loading rotation while keeping a static loading label.

## Verification

Capture empty, playing, paused, audio-only, queue, track menu, settings, and failure states at 100%, 150%, and 200% scaling. Inspect the minimum layout and fullscreen. Validate contrast numerically and keyboard/screen-reader behavior on the real desktop. Record results in the release evidence described in [testing](testing.md).
