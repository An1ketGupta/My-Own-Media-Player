# M6 Windows release verification

Date: 2026-12-02. M6 is **complete locally**:

- Identity and license are decided.
- One bundle produces both the portable ZIP and a per-user NSIS installer, with notices, license
  texts and build provenance.
- The package checks pass on the development machine.

Nothing is signed. The 0.1.0-alpha.1 preview was published on 2026-12-22 ([below](#published-preview-2026-12-22)); it is
a later build than the one recorded under Artifacts. A run on a separate clean Windows machine, the
installer's interactive pages, and a real version-to-version upgrade are still open; they are listed
below.

## Decisions

[ADR 0009](../../docs/decisions/0009-m6-release-identity.md) records:

- **License:** GPL-3.0-or-later, chosen by the owner; canonical text in [LICENSE](../../LICENSE).
- **Name:** Hushframe, with executable `hushframe.exe`.
- **Icon and version information:** an application-owned icon and a version resource.
- **Installer policy:** per user, no administrator rights, no file associations, user state kept
  on uninstall unless the person ticks removal.

## Artifacts (version 0.1.0-alpha.1)

Built by [package_windows.py](../../scripts/package_windows.py) from clean commit `6110ecf` (`dirty:
false` in [BUILD_INFO.json](BUILD_INFO.json)) with Rust 1.99.1 and NSIS 3.13.

| File | SHA-256 |
| --- | --- |
| Hushframe-0.1.0-alpha.1-x64.zip (60 MB) | `293fb7e8…5f81` |
| Hushframe-0.1.0-alpha.1-x64-setup.exe (60 MB) | `5d51583d…c638` |

[SHA256SUMS.txt](SHA256SUMS.txt) has the full hashes. The artifacts stay in the ignored `.build`
directory and are not committed.

**Bundle contents:**

- `hushframe.exe`.
- `runtime/mpv/libmpv-2.dll` and its acquisition receipt. The packaging script refuses to copy an
  engine file that does not match the receipt.
- `licenses/`:
  - The project GPL text and the engine's LGPL text.
  - The FFmpeg configure line embedded in the DLL.
  - Font notices.
  - License texts for all 188 shipped Rust crates, taken from the resolved normal dependency graph.
    16 crates were published without license files; for those the standard texts named by their
    SPDX metadata are written, with a note ([rust-crates.json](rust-crates.json)).
- [THIRD_PARTY_NOTICES.txt](THIRD_PARTY_NOTICES.txt), `BUILD_INFO.json` (commit, toolchain,
  Cargo.lock hash, engine checksums) and a user `README.txt` ([source](../../packaging/README.txt)).

## Package checks ([package-checks.json](package-checks.json))

[verify_m6_package.py](../../scripts/verify_m6_package.py) ran against the artifacts above.

| Check | Result |
| --- | --- |
| ZIP extracted under `Portable Ünïcode 日本 test`, run from an unrelated folder with PATH reduced to System32 | Pass: the engine resolves beside the executable; `--check-engine` succeeds |
| Packaged playback of `clip ü.mp4` with `clip ü.srt` | Pass: Ready, playing (position 3.4 s), `d3d11va-copy`, external SRT selected |
| Engine folder removed | Pass: exit 1, "The playback components are missing. Reinstall Hushframe, or extract the complete download again, then retry." |
| Engine DLL corrupted (64 bytes overwritten) | Pass: exit 1, integrity message; nothing loaded |
| Future-schema database (`user_version` 999) | Pass: file byte-for-byte unchanged, newer-version warning shown, app ran and closed normally |
| Normal launch, closed with the window's close message | Pass: exit 0; state only in `%LOCALAPPDATA%\Hushframe`; bundle and working folder unchanged |
| Silent per-user install | Pass: 573 files in `%LOCALAPPDATA%\Programs\Hushframe`, Start menu shortcut, uninstall entry (HKCU), engine check and normal launch pass |
| Reinstall over an existing installation | Pass: saved state preserved byte-for-byte; engine check passes |
| Silent uninstall | Pass: executable, folder, shortcut and uninstall entry removed; user state kept |
| Privacy with the packaged executable ([privacy-packaged.json](privacy-packaged.json)) | Pass: no sockets, no listener contact, redacted log |

The privacy run passed the development runtime folder explicitly; the packaged runtime has the same
DLL hash.

## Install destination regression (2026-12-07)

On the development machine the earlier preview installer accepted a folder with an unrelated
generated file under `runtime` and removed the file. The repaired installer refused the same
destination with exit code 2, preserved the file, and created no uninstall entry. A silent
reinstall from the previous installer to the repaired installer of the same preview version
preserved a populated test database byte-for-byte. The test playlist survived application startup
and the database survived silent uninstall. [Results](destination-check.json)

## Published preview (2026-12-22)

[0.1.0-alpha.1](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.1) was built from clean commit `154bbc9` and published as an unsigned GitHub
pre-release. Format, Clippy, tests and CI passed on that commit.

| File | SHA-256 |
| --- | --- |
| Hushframe-0.1.0-alpha.1-x64.zip | `f9347dde4f4890661e66424842ef236f7cd4fda88bebec6c55c37fa7964f6da7` |
| Hushframe-0.1.0-alpha.1-x64-setup.exe | `4cd0028affc0989918d0c2bc72807dd367e3bcee1953eb870a107dbb89d7a77c` |

The package checks ran twice on these files. The second run passed every check. In the first, the
newer-database warning was not recorded, although the database was unchanged; it appeared in three
targeted repeats and in the second run. Reading the code later showed that opening a file at startup
cleared the warning if saved data had loaded first. That is fixed for 0.1.0-alpha.2, and the package
check now fails without the warning. The published files were downloaded again without an account and match these hashes.

The installer and ZIP were deleted from the release on 2026-12-22, at the owner's request, because the engine contains
zvbi ([ADR 0015](../../docs/decisions/0015-engine-without-zvbi.md)). The release page and checksums remain.

## Renamed to Velour (2026-12-24)

The product name changed after the candidates below ([ADR 0017](../../docs/decisions/0017-velour-name.md)). Checked on the
development machine, on the release build before packaging (`velour.exe` SHA-256 `ecddc5d7…4dcb`):

| Check | Result |
| --- | --- |
| Formatting, Clippy with warnings denied, 146 unit tests | Pass; 3 tests that use the internet were not run |
| Moving saved data, in unit tests with generated folders | Pass: both folders move once; an open database or log keeps everything in the old place until the next start; data saved by the old app afterwards is ignored |
| Native suites: M1, M2, M3, M4, everyday features, effects, extras, privacy | Pass; extras ran on its own |
| Setup removing the earlier app | Pass, with throwaway product names and dummy programs: it stays whole while its program runs, is removed on the next silent install, and its saved data stays |
| New icon, on a development build | Pass: Windows reads the generated pictures from the program, setup, uninstaller and installed program (16 to 256 pixels), and the shortcut uses the program's icon; the window and taskbar pictures were compared by eye. The icon beside the clock uses the program's small sizes and was not looked at live |
| Setting personal data aside in the package and upgrade scripts | Pass on generated folders ([test](../../scripts/test_verify_upgrade.py)) |

### Velour 0.1.0-alpha.4, published 2026-12-25

[Release](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.4). Clean commit `1757ebb`: 0.1.0-alpha.3 plus the fix for
[lost clicks](../../docs/decisions/0022-input-before-frames.md). Apart from the program and its version texts, the package has the same files.

| File | SHA-256 |
| --- | --- |
| Velour-0.1.0-alpha.4-x64.zip | `4dfa1d9c64f64b319c384465917bd21363ab7acb9bc6fdc3dbcf5f40e6d29dc8` |
| Velour-0.1.0-alpha.4-x64-setup.exe | `ca6490a5d9ec73251e3fb7f4954138ca1398a9fadb10e45a99d09ac9db519908` |

- Pass, on the same program file: 157 unit tests, M1, M2, M3, M4, everyday features, effects, extras, privacy, opening (twice),
  closing, drawing, and all 49 clicks with the real mouse.
- Pass: package checks on the ZIP without a normal start; silent upgrade from 0.1.0-alpha.3 and uninstall with installers built under
  another product name, because Velour was in use on the machine. The owner then installed it over 0.1.0-alpha.3 and
  reported that everything works.
- Pass: 15 minutes of playback with 68 actions, no errors and level memory; 20 starts with p95 launch 0.18 s, open 0.20 s and seek
  0.10 s ([measurements](alpha4-measurements-1757ebb.json)).
- All 34 format, 4K, subtitle and audio sessions played. **Seven dropped 1 to 11 frames** and none did in a first repeat of five of these videos. In a second
  repeat two sessions lost 38 and 40 while another program on the same desktop registered app bars, which freezes every window for a
  moment. Both versions lose the same number of frames then. On a quiet desktop neither lost any in 12 runs each. The cause of the
  first few drops was not recorded.
- **Open:** the same as for 0.1.0-alpha.3, and displays above 60 Hz and real touchpads.

### Velour 0.1.0-alpha.3, published 2026-12-25

[Release](https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/releases/tag/v0.1.0-alpha.3). Clean commit `9a7a880`: the candidate below with the whole window [drawn by Direct3D](../../docs/decisions/0021-one-direct3d-window.md).
It also fixes a fault of the candidate below, which squeezed 4K HEVC and 3840×1608 H.264 by 0.5 to 0.7%.

| File | SHA-256 |
| --- | --- |
| Velour-0.1.0-alpha.3-x64.zip | `e60f07b96f1a43f75e8647b85e3de7a7c1a33ed96a19541330730b19b1f8417a` |
| Velour-0.1.0-alpha.3-x64-setup.exe | `da8fb9648bd7b44d93ad542e8b58819dfdc38fbd0bcc20c85d13269cacb646de` |

- Pass, on the same program file: 152 unit tests, M1, M2, M3, M4, everyday features, effects, extras, privacy, opening, closing,
  and drawing.
- Pass, from an ordinary terminal: package checks with silent install, reinstall and uninstall, and the silent upgrades from
  Hushframe 0.1.0-alpha.1 and from Velour 0.1.0-alpha.2 ([results](alpha3-install-checks-9a7a880.json)). The owner's own copy was then
  replaced by this build; their data did not change.
- Pass, by the owner on that installed copy: moving, snapping and resizing the window with a real mouse.
- M3, M4 and opening failed when two suites ran at the same time. Alone, M3 and M4 passed, and opening passed twice of three times. The
  opening failures came from the check's own timing: one pause was pressed just as the file became ready, and once no pause
  fell into the short moment it aims at. Every pause pressed once the file was ready worked.
- Pass: all 34 format, 4K, subtitle and audio sessions with no dropped frames; a 60-minute playback with 226 actions and no
  errors, private memory growing by 1.5 MiB; 20 starts with p95 launch 0.22 s, open 0.22 s and seek 0.12 s; idle 75 MiB; and
  three 5-minute 1080p runs with 0 dropped frames ([measurements](alpha3-measurements-9a7a880.json)).
- [Comparison with VLC](../../benchmarks/results/2026-12-25-vlc-comparison-3/README.md): less memory while playing, less power, faster closing.
- **Open:** a clean PC, Windows 10, AMD and NVIDIA graphics, the interactive installer
  pages, and taking over a real saved OpenSubtitles account.

### Earlier Velour candidate, not published (0.1.0-alpha.2, 2026-12-24, evening)

Clean commit `f6db2ee`: the candidate below plus faster [closing](../../docs/decisions/0018-closing-without-teardown.md),
faster [opening](../../docs/decisions/0019-faster-opening.md) and [4K drawing](../../docs/decisions/0020-direct3d-for-4k.md).
It replaces every candidate below.

| File | SHA-256 |
| --- | --- |
| Velour-0.1.0-alpha.2-x64.zip | `aee13e539df94d0838bec6d497bcf3f629854771323e3876299c65fdfb6f7cba` |
| Velour-0.1.0-alpha.2-x64-setup.exe | `815d30b54a6ec6e8f4f83c0defc9bf1a1e4938a937ff0c4d305a057f4761873a` |

- Pass, on the same program file: 148 unit tests, M1, M2, M3, M4, everyday features, effects, extras, privacy, damaged files,
  opening, closing and drawing. M3 and M4 failed once while four suites ran at the same time and passed on their own: M3
  needs an undisturbed pointer, and M4 recorded one of the 0.1 s loading moments of a repeating song.
- Pass, from an ordinary terminal: package checks, and the silent upgrade from Hushframe 0.1.0-alpha.1
  ([results](alpha2-install-checks-f6db2ee.json)). The owner's own copy was then replaced by this build; their data did not change.
- Pass: all 34 format, 4K, subtitle and audio sessions with no dropped frames; a 60-minute playback with 226 actions and no
  errors, private memory growing by 3 MiB; 20 starts with p95 launch 0.20 s, open 0.17 s and seek 0.13 s; idle 124 MiB; and
  three 5-minute 1080p runs with 0 dropped frames ([measurements](alpha2-measurements-f6db2ee.json)).
- [Comparison with VLC](../../benchmarks/results/2026-12-24-vlc-comparison-2/README.md): better in five of nine measures.
- **Open:** a clean PC, AMD and NVIDIA graphics, the interactive installer pages, moving and snapping with a real mouse, and
  taking over a real saved OpenSubtitles account.

### Earlier Velour candidate, not published (0.1.0-alpha.2, 2026-12-24, morning)

Clean commit `880d26c`, with the new interface, name, icon and rose accent, and the project's OpenSubtitles key
(`online_subtitles: true`). It replaces every candidate below.

| File | SHA-256 |
| --- | --- |
| Velour-0.1.0-alpha.2-x64.zip | `94bbd55a2326c1eaebface3aa8b6100001171aa224b971ea11f9a6cb94cf8fe4` |
| Velour-0.1.0-alpha.2-x64-setup.exe | `d01b942350392c75b9705e8b249da6d15a09790856cd95874af5df05e4a0f93b` |

- Pass, on the package: M2, M3, M4, everyday features, effects, extras, privacy, damaged files and early open. M2 includes
  the idle repaint check that failed once on a build of the same source; it did not fail here.
- Pass, from an ordinary terminal: ZIP checks, silent install, reinstall and uninstall, refusal of an occupied folder, and the
  silent upgrade from the Hushframe 0.1.0-alpha.1 installer. Setup removed Hushframe, and Velour took over its data with a
  saved playlist ([results](alpha2-install-checks-880d26c.json)).
- Pass: all 34 format, 4K, subtitle and audio sessions, with no dropped frames, and a 60-minute playback with 200 actions
  and no errors. Private memory went from 240 to 251 MiB and handles stayed level ([measurements](alpha2-measurements-880d26c.json)).
- Pass on the repeat: the full benchmark at 04:49. p95 launch 0.29 s, open 0.42 s, seek 0.11 s, close 0.48 s; idle 122 MiB;
  1080p 282 MiB, with 0 dropped frames in three 5-minute runs.
- **Failed once, cause unknown:** the same benchmark at 02:50 dropped 431, 637 and 262 frames (3.0 to 7.6%, limit 0.1%) in its
  three 5-minute runs. The drops came in bursts, with minutes of none between them. No activity log was running, and the
  mouse or keyboard was used during part of it. Since then this build dropped none in six 5-minute runs and `ccf7202`, tried
  for comparison, none in two. Playback code is the same in both.
- **Open:** taking over a real saved OpenSubtitles account, and OpenSubtitles accepting the new client name.

**Fault in the check script:** on 2026-12-24 `verify_m6_package.py`, started from inside a packaged app, deleted the owner's
saved Hushframe data. Windows gave the script a private copy of the data folders, so only that copy was set aside. Velour then
took over the real folders and the cleanup removed them. They were restored from a backup made three hours earlier. The script
now refuses to run there. The app itself was not at fault.

## Next version, not published (0.1.0-alpha.2, 2026-12-23)

Last candidate named Hushframe with the old interface: clean commit `f4eb6d9`, with the [new playback engine](../engine-0.42.0-dev.md) and
the project's OpenSubtitles key (`online_subtitles: true`).

| File | SHA-256 |
| --- | --- |
| Hushframe-0.1.0-alpha.2-x64.zip | `00f25aca3ab376bb1f9302d65ab6919e6a6f31f5c3e73a3a2c21f1b9b368d4e9` |
| Hushframe-0.1.0-alpha.2-x64-setup.exe | `345a2e945aa6c20014244d30efbd9acd33aadbc4871cfc6a37e9169120fd67f4` |

It replaces the candidate from `28d9b9b` and fixes four playback faults ([results](alpha2-playback-fixes.json)):

| Fault | Cause | Before | After |
| --- | --- | --- | --- |
| 4K dropped frames | Enlarging color with a wide filter kept the Intel chip 92-99% busy | 40 and 68 dropped in 5 s of fullscreen H.264 | 0 in 3 runs, 56-60% busy |
| Going fullscreen froze the picture | A window exactly as large as the screen; one pixel taller avoids it | About 2 s, sometimes repeatedly | Not seen in later runs; the extras suite now checks it |
| Slow close | The engine loaded NVIDIA's sharing library, and closing waited for the sleeping chip | 1.8-2.0 s with no file open | 0.25 s |
| The screen could turn off during a video | The app never asked Windows to keep it on | No request | Request made while video plays, checked from the app's side; nobody has watched a screen past its timeout |

**Checked on `f4eb6d9`** (2026-12-23):

- Pass: package checks on the ZIP, all seven native suites, early open, damaged files.
- All 34 matrix sessions played and none dropped a frame, 4K included.
- Launch, open and close p95: 0.58 s, 0.72 s and 0.60 s. A first benchmark run measured 0.93 s, 1.26 s and 0.56 s; its open
  time was over the 1 s target. The previous package opened files equally fast in alternating runs (0.65 s for both).
- The scripted install, reinstall and uninstall, the refusal to install into an occupied folder, and the silent upgrade from the
  0.1.0-alpha.1 installer with a saved playlist kept ([results](alpha2-install-checks-f4eb6d9.json)).
- **Not run on this build:** the 60-minute playback and the resource benchmark.

The tray menu fault below could not be reproduced: 8 of 8 repeats passed, as did two runs with another window opening over the menu.

**Earlier candidate `28d9b9b`:** ZIP `418d57da…`, setup `d1dd57d7…`. It replaced the candidate from `bae78da`, which opened a command window beside the player: the program was built for
the console, and the check scripts hide that window. The package check now reads the program type and fails on it.
An ordinary start was compared on both: the old one opened a terminal window, the new one only the player. Startup
errors appear in a message box, or as text when started from a terminal.

**Checked on `28d9b9b`** (2026-12-23):

- Pass: package checks on the ZIP, all seven native suites, early open, damaged files, launch, open and seek
  (p95 0.76 s, 0.61 s, 0.13 s).
- All 34 matrix sessions played. 4K dropped more than before while the laptop ran on battery with other programs busy:
  HEVC 12% in Software and 50% in Auto, H.264 in Auto more than half. Repeated soon after: 0% in Software for both, 0.3% for HEVC in
  Auto and 15% for H.264 in Auto.
- Pass: silent install, reinstall and uninstall, refusal of an occupied folder, and silent upgrade from the published
  0.1.0-alpha.1 installer with a saved playlist kept ([results](alpha2-install-checks.json)). They ran from an
  ordinary user terminal. The owner's copy was uninstalled first with their agreement; their data was moved aside, put back
  byte-for-byte identical, and this build was installed afterwards.
- **Not run on this build:** the 60-minute playback. The change affects only startup and startup messages.

**Checked by the owner** on the `bae78da` candidate: installing by hand, and signing in to OpenSubtitles. Both worked.
It was this development machine, not a clean one.

**Checked on `bae78da`** on the development machine ([results](alpha2-checks.json); setup `bd05a213…`, ZIP `773dace1…`):

| Check | Result |
| --- | --- |
| Package checks on the ZIP and installer | Pass, including the newer-database warning |
| Silent upgrade from the published 0.1.0-alpha.1 installer | Pass: a saved playlist was kept |
| Native suites: M2, M3, M4, everyday features, effects, extras, privacy | Pass |
| Opening a file before the engine is ready | Pass 3 of 3; a missing engine still shows its message |
| 30 generated damaged files (MP4, MKV, WebM, MP3, FLAC) | Pass: no crash or hang, and a normal file played afterwards |
| Format matrix, 34 sessions | Every file played. No session dropped more than 0.2% of frames except 4K H.264 in Auto: 14% |
| Launch, open, seek (p95, 20 runs) | Pass: 0.82 s, 0.95 s, 0.12 s |
| Working set, idle and 1080p (1 run, not the 3 the method asks for) | 97 MiB and 328 MiB, within budget |
| 60-minute playback | No errors. Private memory stepped from 278 to 374 MiB at minute 10, then stayed at 374-382 |
| Orderly close | 1.13 s p95 after opening one file. **Over the 2 s target** after switching between files: 3.4 and 4.1 s |

- **Memory step:** a short session with the same actions moved between about 340 and 400 MiB depending on the
  last seek, and fell to about 200 MiB on audio files, so the step is not steady growth.
- **Slow close:** the app logs its own exit within about a second; the process then lingers. 0.1.0-alpha.1 does the
  same (4.2 and 4.6 s), so it is not new. Fixed in `f033cf8`.
- **An earlier build with the key, `1659c46`, was rejected.** 6 of its 34 matrix sessions never played: a file opened
  while the engine was starting was refused. That is fixed, and the matrix now fails if a file does not play.
  Its 4K H.264 session in Auto dropped 62% of frames.
- **One unexplained failure:** on a local build of the fix, Pause from the tray menu did nothing once. It passed in
  five repeats and in the full suite on this package. Lost window focus during the test is likely but not proven.

An earlier alpha.2 test build without the key passed a fresh-user run:

| Check | Result |
| --- | --- |
| Fresh user on this machine ([results](fresh-user-alpha2.json)) | Pass: no earlier Hushframe data, silent install, a video loaded on two launches, both closed normally, uninstall removed the program and kept the data |

The fresh-user run used an ordinary user terminal and moved existing data aside. This machine still has
developer tools, so it does not replace the clean-machine run. The interactive installer pages were
not exercised.

## Open

- **Clean machine:** run the [clean-machine acceptance](../../docs/releasing.md#clean-machine-acceptance)
  on a separate Windows 11 x64 install. This machine has developer tools, and Windows 11 Home has
  no Windows Sandbox.
- **Installer and package UI:**
  - The installer's interactive pages (license, components, directory, finish).
  - The uninstaller's "Also delete my settings…" option.
  - 100/150/200% DPI, fullscreen, native dialogs and file drop from the package.
- **Version-to-version upgrade:** silent upgrade passes on this machine (2026-12-03,
  [upgrade-check.json](upgrade-check.json), [verify_upgrade.py](../../scripts/verify_upgrade.py)):
  the 0.1.0-alpha.1 installer from this milestone, then a test-only 0.1.0-alpha.2 installer built
  from the current code with the version raised temporarily (not committed). The uninstall entry
  and executable report the new version, the engine initializes, the installer leaves the state
  files byte-for-byte unchanged, a playlist saved under the old version survives the new version's
  startup, and uninstall keeps user state. The script moves the person's own state aside and
  restores it. Still open: the same with the interactive installer pages, and on a clean machine.
- **Native SBOM:** partly addressed 2026-12-03. [native-inventory.json](native-inventory.json),
  generated by [native_inventory.py](../../scripts/native_inventory.py), records the DLL hash, the
  embedded mpv and FFmpeg build configurations, 17 components with versions taken from the
  strings they embed (for example mpv 0.42.0, FFmpeg git-2026-11-04-baa68e6, OpenSSL 3.6.5,
  libbluray 1.5.1, zlib 1.3.2.1) and 58 enabled components whose version is not embedded (for
  example libass, dav1d, HarfBuzz, FreeType, libplacebo). An authoritative list needs the
  upstream build's pinned dependency manifest.
- **Signing:** no signing identity exists. Each publication requires the owner's authorization.
