Velour {version}
====================

Velour is a focused media player for local video and audio files on Windows. It plays files
from your computer, keeps a queue and saved playlists, and remembers where you stopped. It works
offline: there is no account, no telemetry and no online lookup unless you ask for one or turn it
on.

This is a preview release. It is not code-signed, so Windows may show an "unknown publisher"
warning the first time you run it.

Requirements
------------
- Windows 11 x64 (Windows 10 x64 may work but is not tested).
- A graphics driver with Direct3D 11 support.
- Nothing else to install: the playback engine is included in the runtime folder.

Getting started
---------------
- Portable ZIP: extract the whole Velour folder anywhere and run velour.exe. Keep the
  runtime folder next to velour.exe.
- Installer: run Velour-{version}-x64-setup.exe. It installs for your account only, in
  %LOCALAPPDATA%\Programs\Velour, and does not need administrator rights.

Open a file with Open, by dropping files on the window, or from the command line:
  velour.exe "C:\Videos\My film.mkv"
Several files become a queue. A .m3u or .m3u8 playlist is imported as the queue.

Keyboard
--------
Ctrl+O open files          Space play/pause
Left/Right seek 5 s        Shift+Left/Right seek 30 s
Up/Down volume             M mute
F fullscreen               Esc close a panel, or leave fullscreen
Ctrl+L show/hide queue     PageUp/PageDown previous/next item
Ctrl+Shift+O load subtitle [ / ] subtitle delay -0.1/+0.1 s
B add a bookmark           Ctrl+B show bookmarks
Ctrl+E equalizer           R rotate, D deinterlacing
Ctrl+, settings            Ctrl+Q close
Tab moves between controls; Enter or Space activates the focused control.
F10 moves to the menu bar; Alt+F, P, A, S or V opens a menu; arrow keys move inside it.

Where your data is kept
-----------------------
- Settings: %APPDATA%\Velour\settings.toml
- History, resume points, bookmarks, queue and playlists: %LOCALAPPDATA%\Velour\player.sqlite3
- Local diagnostic logs (no file names or paths): %LOCALAPPDATA%\Velour\logs
Velour never changes your media files. Deleting the program folder does not delete this data.
Velour was called Hushframe before. It takes over the data of that app when it first starts.

Uninstall
---------
Installer: use Settings > Apps > Installed apps > Velour > Uninstall. Your settings and
playlists stay unless you tick "Also delete my settings, history and playlists".
Portable ZIP: delete the folder; delete the data folders above if you no longer want them.

File associations
-----------------
Velour does not make itself the default player. To use it for a file type, right-click a file,
choose Open with > Choose another app, and pick velour.exe.

License and source
------------------
Velour is free software under the GNU General Public License, version 3 or later
(licenses\Velour-GPL-3.0-or-later.txt). The included playback engine (libmpv with FFmpeg) is
LGPL-licensed; see THIRD_PARTY_NOTICES.txt and the licenses folder. BUILD_INFO.json names the exact
source commit and component checksums for this build.
Source: https://github.com/An1ketGupta/Velour-Open_Source_Media_Player
