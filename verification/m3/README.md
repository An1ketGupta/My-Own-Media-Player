# M3 tracks and subtitles verification

Date: 2026-12-02. Track and subtitle support is implemented. Native checks pass locally with
generated SRT, ASS, WebVTT, embedded DVD bitmap and (since 2026-12-03) Blu-ray PGS fixtures.
Attached fonts and the audio-track difference were checked in the desktop-controlled run; a
person listening to the track difference and viewing a real Blu-ray PGS track remain manual.
Automated engine/framebuffer checks are kept distinct from those observations.

## Desktop-controlled acceptance run

The [2026-12-02 run](../manual-run-2026-12-02.md) measured the output device with loopback capture:
the Main track produced 440 Hz and Commentary 660 Hz. Attached-font rendering passes with a rebuilt
fixture (serif with the font attached, fallback without). Every other subtitle item on the manual
checklist was observed in the player. PGS was added afterwards as an automated check (below).

## Implemented scope

Audio track and Subtitles menus, a transport Tracks popup, labels combining name, language,
codec and forced/default/external flags with `Audio 1`/`Subtitle 1` fallbacks, and subtitles Off.
Explicit subtitle loading (Ctrl+Shift+O, Subtitles menu or drop) selects the file. Bounded
same-basename sidecars attach after load. Subtitle delay uses `[`/`]`, Earlier/Later/Reset,
0.1-second steps within ±60 seconds, and resets for each item. Session settings provide
Auto/Off/Always subtitle mode and preferred audio/subtitle languages. Behavior is specified in
[playback](../../docs/playback.md#track-and-subtitle-policy) and [ADR 0007](../../docs/decisions/0007-m3-tracks.md).

## Verification

Reproduce on Windows with the private runtime and FFmpeg on PATH:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
python scripts/verify_m3.py --output-dir .build/m3-evidence
python scripts/verify_m1.py --output-dir .build/m3-regress-playback
python scripts/verify_m2.py --fixtures .build/m3-regress-playback --output-dir .build/m3-regress-interface
python scripts/check_docs.py
```

| Check | Actual result |
| --- | --- |
| Formatting, Clippy with warnings denied, locked tests, release build, docs | Pass; [commands, exit codes and hashes](build-checks.json) |
| Rust tests | 36 library tests plus one UI contrast test pass; [output](tests.txt) |
| Embedded tracks (MKV: 2 AAC, SRT, ASS, DVD bitmap) | Pass: labels, Auto honors default flag, audio switch, Off, text/styled/bitmap rendering, unknown ID rejected without changing selection |
| External subtitles | Pass: two sidecars attached with names/language, unrelated file ignored, plain sidecar selected, explicit ASS and Unicode WebVTT selected, missing and corrupt files reported while playback continues |
| Delay | Pass: cue at 12 s hidden at about 4 s, shown after −8.0 s; `]` gives −7.9; reset 0; a different item starts at 0 |
| Replacement races | Pass: subtitle requested with a load superseded 50 ms later did not attach to the newer item; media plus subtitle drop selected that subtitle |
| Preferences | Pass: Off starts without subtitles; Always + `de` selects German bitmap; audio `ja` selects Japanese; invalid code rejected |
| Pointer path | Pass: Subtitles menu and Tracks popup opened by injected clicks; clicking an audio entry switched track |
| Blu-ray PGS (2026-12-03) | Pass: generated `.sup` (PCS/WDS/PDS/ODS/END) muxed into MKV; labelled `PGS image`, default selected, caption drawn (7401 bright pixels), Off hides it (0), reselect shows it again (7401). [Capture](tracks/pgs-on.png) |
| Regressions | Pass: M1 playback (three sessions, five close cases) and all four M2 interface sessions |

[Track summary](tracks/summary.json) holds fixture hashes, confirmed track state and measured
bright pixels. Captures: [subtitles off](tracks/embedded-sub-off.png),
[SRT](tracks/embedded-sub-text.png), [DVD bitmap](tracks/embedded-sub-bitmap.png),
[styled ASS](tracks/embedded-sub-styled.png), [before cue](tracks/external-before-cue.png),
[after −8 s delay](tracks/external-delay-earlier.png),
[Arabic/Japanese/Devanagari WebVTT](tracks/external-unicode-vtt.png),
[Subtitles menu](tracks/menus-subtitles-menu.png) and [Tracks popup](tracks/menus-tracks-menu.png).
Regression summaries: [playback](playback-regression.json), [interface](interface-regression.json).

## Limits and observations

- The PGS fixture comes from [pgs_fixture.py](../../scripts/pgs_fixture.py): one bordered
  "PGS OK" caption written segment by segment, because no common encoder writes PGS. It proves
  decoding, selection and composition, not coverage of real disc rips (multiple objects,
  cropping, palette updates).
- Fixtures are generated locally. The DVD subtitle is a hand-built VobSub rectangle muxed by
  FFmpeg; it proves bitmap selection and composition, not real-world DVD authoring coverage.
- WebVTT escapes positioning tags, so its cue stays at the bottom. That capture is measured below
  the hidden transport. The script reports it as inconclusive if the transport is visible.
- Complex-script output was inspected visually: right-to-left Arabic, Japanese and Devanagari
  rendered through system font fallback. Shaping quality across fonts is not certified.
- The shared desktop minimized the test window and stalled frames during some attempts. Those
  runs failed or crashed in egui screenshot readback and are not counted. The developer probe now
  restores the window before capturing and waits for injected input to be handled.
- Preferences are session-only until M4 persistence. Engine selection of the Japanese audio track
  is confirmed; whether the 660 Hz tone was heard was not observed.

The current release binary is identified in `build-checks.json` and the track summary. This is
local evidence, not hosted CI or release certification.
