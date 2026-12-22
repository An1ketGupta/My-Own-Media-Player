# M4 queue and persistence verification

Date: 2026-12-02. The queue, saved playlists, M3U/M3U8 import and M3U8 export, history, video
resume and saved settings are implemented. Native checks pass locally with generated fixtures and
isolated data directories. The complete M4 gate is **pending** three manual checks: pointer drag
reordering, two windows editing the same queue or playlist, and the native multi-select and save
dialogs. Automated checks are kept distinct from those observations.

## Desktop-controlled acceptance run

The [2026-12-02 run](../manual-run-2026-12-02.md) drove the native multi-select, add, import and
export dialogs (including overwrite and cancel), pointer drag reordering, and two app processes
sharing one data folder (queue and playlist conflicts with Reload). It also covered restore,
resume and Clear history. Input was OS-level rather than a physical device; dropping files from
Explorer was not exercised.
The [2026-12-22 run](../manual-run-2026-12-22.md) repeated the queue checks before launch and added
end-of-video checks to the automated suite.

## Implemented scope

Opening, dropping or passing several files replaces the queue and plays the first. Add to queue
appends without interrupting playback. The queue advances at natural end, skips an unplayable entry
once and stops with a message when none can play. Previous/Next (PageUp/PageDown) and Repeat
Off/One/All are available. The queue panel (Ctrl+L) supports select, remove, move up/down, drag
reorder and clear. It docks from 900 pixels wide and is an overlay below that. Saved playlists use
revision checks; a conflict offers Reload or Save as new. M3U/M3U8 import reports skipped lines, and
export writes M3U8 with relative paths where possible. Recent files appear on the empty screen.
Videos resume with `Resumed at …` and Start over. Settings has a History section (Record history,
Resume videos, Clear history), and all settings persist. Behavior is specified in
[playback](../../docs/playback.md#queue-and-saved-playlists), [data model](../../docs/data-model.md)
and [ADR 0008](../../docs/decisions/0008-m4-queue-persistence.md).

## Verification

Reproduce on Windows with the private runtime and FFmpeg on PATH:

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo test --workspace --locked
cargo build --release --locked
python scripts/verify_m4.py --output-dir .build/m4-evidence
python scripts/verify_m1.py --output-dir .build/m4-regress-playback
python scripts/verify_m2.py --fixtures .build/m4-regress-playback --output-dir .build/m4-regress-interface
python scripts/verify_m3.py --output-dir .build/m4-regress-tracks
python scripts/check_docs.py
```

| Check | Actual result |
| --- | --- |
| Formatting, Clippy with warnings denied, locked tests, release build, docs | Pass; [commands, exit codes and hashes](build-checks.json) |
| Rust tests | 70 library tests plus one UI contrast test pass; [output](tests.txt). They cover the queue policy, resume thresholds, playlist parsing/export, schema creation, future-schema and corrupt files, read-only storage, native paths, retention, conflicts, history clearing, preference validation/merge/atomic save, storage-worker coalescing and restart, multi-select parsing and resume/pause intent on open |
| Queue | Pass: three files queued, first played, natural end advanced, broken entry marked and skipped, last item entered Ended; select, PageDown past the failed entry, Repeat One replay, Repeat All wrap, removing an inactive entry without interruption, removing the playing entry continued with its neighbor, Add appended without interruption |
| Playlists | Pass: saved `Road trip` (3 entries); M3U8 export with header and relative Unicode path; import appended 2 items and reported 2 skipped lines (URL, nested playlist); mixed playlist+media drop refused; loading the saved playlist replaced the queue |
| Restore across restart | Pass: next launch restored the queue, Repeat All, queue visibility, saved volume, playlists and recent files in a stopped state without autoplay |
| Resume | Pass: paused at about 62 s and closed; the next launch resumed at about 62 s, before unpausing, with `Resumed at 1:01`; Start over returned to 0 and cleared the point, so the third launch started at 0 |
| History off | Pass: turning history off cleared recent files; the next launch had no resume and recorded nothing |
| Broken storage | Pass: a corrupt database and a schema-99 settings file produced a message, playback continued, and both files were byte-for-byte unchanged after close |
| Command line | Pass: two file arguments formed a two-item queue and played the first |
| Media files | Pass: fixture hashes unchanged after all sessions |
| Regressions | Pass: M1 playback (three sessions, five close cases), all four M2 interface sessions and all four M3 track sessions |

[Queue/persistence summary](queue/summary.json) holds fixture hashes and every session record.
Captures: [queue panel](queue/queue-panel.png), [restored stopped queue](queue/restored.png) and
[resume message](queue/resumed.png). Regression summaries: [playback](playback-regression.json),
[interface](interface-regression.json), [tracks](tracks-regression.json).

## Limits and observations

- Fixtures are generated locally. Timed natural ends use 3–8 second files, and resume uses a
  150-second video.
- The shared desktop minimized the test window during early attempts. A minimized window skips the
  UI pass, so a scripted PageDown was lost and that check failed. The probe now restores a minimized
  window before any step and counts the restores (0 in the recorded run). Earlier failed attempts
  are not counted.
- Drag reordering is implemented but only reordering by action was exercised. Two concurrent
  windows were exercised at the storage layer (unit test), not with two app processes.
- The native multi-select, playlist import and export dialogs were built but not driven
  automatically. File arguments and probe actions use the same routing as their results.
- Diagnostics log-level controls remain a target. The level is stored and preserved.

The current release binary is identified in `build-checks.json` and the summary. This is local
evidence, not hosted CI or release certification.
