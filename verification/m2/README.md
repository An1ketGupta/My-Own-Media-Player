# M2 core interface verification

Date: 2026-12-02. Core implementation is present. The complete M2 acceptance gate is **pending**
physical keyboard/focus, Windows screen-reader and cross-monitor DPI checks. Automated native
input-path and framebuffer checks are distinct from those observations.

## Implemented scope

Native single-file picker, File/Playback/Audio/View menus, empty/loading/video/audio/error screens,
opaque overlay transport, vector icons and accessible names, volume/mute/speed, absolute and
5/30-second keyboard seeks, replay/stop, fullscreen, shortcut focus exclusions, session decoding/
appearance settings, help and diagnostics. Controls stay visible during pause/audio/focus/menus/
seeking/messages. Active video has a 2.5-second hide deadline and 150-ms fade; reduced motion
removes the fade. Source media is unchanged.

Tracks/subtitles remain M3. Multiple startup/drop files, queue, history/resume, saved playlists,
SQLite/TOML and persistent settings remain M4. P01/P02/P07 have an implemented M2 single-file
journey, not complete first-release acceptance of their M3/M4 dependencies.

## Verification

Build/native results are retained alongside this record. Reproduce with:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
python scripts/verify_m1.py --output-dir .build/m2-playback
python scripts/verify_m2.py --fixtures .build/m2-playback --output-dir .build/m2-interface
python scripts/check_docs.py
```

| Check | Actual result |
| --- | --- |
| Formatting, Clippy with warnings denied, locked tests and release build | Pass; [commands, exit codes and source/binary hashes](build-checks.json) |
| Rust tests | 24 library tests plus one UI contrast test pass; [output](tests.txt) |
| Native initialization and missing runtime | Expected success / exit 1; [success](native-init.txt), [missing runtime](native-missing.txt) |
| Software/Auto/recovery playback regression | Three sessions and five timed close cases pass; [summary](playback-regression/summary.json) |
| Native interface and transport | Four sessions pass; [summary](interface/summary.json) and [state observations](interface/interface-report.json) |
| Empty-window idle | Frame count 10 to 11 over seconds 5–8; the extra frame is the scheduled measurement, not a polling loop |
| Picker | Synthetic file selection and cancellation confirmed; close while picker open exits normally; Shell notices recorded in summary |
| Minimum layout and zoom | Captured at 640×400 logical pixels and zoom 1/1.5/2; [layout observations](interface/layout-report.json) |
| Visual review | App-owned paused, audio, error, fullscreen and settings captures inspected; a volume/speed-label overlap was corrected |

Selected captures: [paused video](interface/interface-paused.png),
[audio](interface/interface-audio.png), [failure](interface/interface-failed.png),
[fullscreen](interface/interface-fullscreen.png), [minimum window](interface/layout-minimum.png),
[settings at zoom 2](interface/layout-settings-200.png). All 12 M2 captures are retained.

The current release binary is identified by `build-checks.json` and the interface summary. The
playback regression summary identifies its earlier M2 binary separately; the later changes were
interface labels/panels/scrolling, with no engine changes. Baseline commands were rerun after the
final interface correction. The exact toolchain is Rust 1.99.1; the native runtime is the same
pinned v0.42.0/API 2.6 artifact as M1. This is local evidence, not a hosted CI or release result.

The M1 regression waits for confirmed progress before starting timed transport actions. A first
attempt paused before a slow initial frame advanced and failed its strict pause-position assertion;
that failed run is not counted as passing. The final native regression retains the original
assertions, all three playback sessions and five timed close cases.

M2's runner injects explicit raw egui key events and uses real libmpv/OpenGL. It captures only the
application framebuffer through eframe's explicit screenshot API; no desktop pixels or personal
media are captured. Native picker automation types the synthetic fixture's UTF-16 filename into
the app process's own dialog. The restricted Shell can show “Location is not available”; the test
acknowledges only that process's notice and records it separately. Local log writes are unavailable
under this session's filesystem restriction; playback continues with an actionable warning.

Zoom 1/1.5/2 captures exercise layout reflow; native pixels per point are recorded. These are
application zoom tests, not 100/150/200% Windows monitor certification. Settings scroll at minimum
height. Build/fixture hashes identify runs; this workspace has no Git metadata.
The observed base scale was 1.25 pixels per point; zoom 1.5 and 2 produced 1.875 and 2.5 pixels
per point. [Contrast measurements](contrast.json) record the text/focus/boundary token pairs
covered by the passing UI test. Disabled controls remain visibly distinct; a full accessibility
audit, including assistive technology and physical focus, remains manual.

## Desktop-controlled acceptance run

The [2026-12-02 run](../manual-run-2026-12-02.md) drove the release build with OS-level input,
native dialogs, UI Automation dumps and 100/150/175% scaling. It found and fixed the transport focus
order, missing accessible names, ignored same-frame seek clicks and a minimum window size that did
not follow scale changes. Physical devices, Narrator speech, 200% and two monitors are still
required below.

## Manual acceptance still required

- Physical mouse/keyboard journeys: menu navigation, Tab/Shift+Tab, focused-button Space, focused
  slider arrows, text-field shortcut exclusions, seek drag/release, double-click fullscreen and
  native picker focus/foreground behavior.
- Windows screen reader: actual control names, selected/disabled states and focus announcements.
- OS display scaling at 100/150/200%, work-area clamping, fullscreen and migration between monitors.
- Confirm sound and the visible moving picture in the updated interface. M1's earlier user
  confirmation remains valid historical evidence; no new audible observation is fabricated.

These checks cannot be inferred from unit tests or input injection. Keep M2's roadmap gate open
until the observations are recorded. Broader codec/device/performance/release gates stay M3–M6.
