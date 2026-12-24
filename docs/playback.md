# Playback behavior

Status: first-release contract. This document owns playback semantics referenced by [product requirements](product.md).

M1 implements one active local file, autoplay, play/pause, stop, exact seek, accumulated five-second
keyboard seeks, replay and replacement with generation filtering. M2 adds the native single-file dialog, Shift seeks, volume/mute/speed, fullscreen and focus-aware shortcuts. Auto/Software applies on the next open. M3 adds audio/subtitle selection, explicit and sidecar subtitles, subtitle delay and session track preferences ([M3 evidence](../verification/m3/README.md)). M4 adds the multi-file queue, saved playlists, M3U/M3U8 import and M3U8 export, history, video resume and persisted settings ([M4 evidence](../verification/m4/README.md)); everything below is implemented unless marked otherwise. [M1 evidence](../verification/m1/README.md) records the verified subset.

## State model

Use a lifecycle phase with orthogonal pause, buffering and seek flags. A seek is an operation, not a replacement for the loaded media identity. `position` and `duration` are optional until the engine provides them; unknown values must never become NaN, a negative slider limit, or an invented zero-length file.

| Phase | Meaning | Principal transitions |
| --- | --- | --- |
| Unavailable | Engine initialization failed | Retry initialization -> Empty; close -> ShuttingDown |
| Empty | Engine ready; no active file | Open -> Loading |
| Loading | A generation has an active load request | Loaded -> Ready; failure -> Failed; newer open -> Loading |
| Ready | Media loaded; `paused` indicates playing/paused | EOF -> Ended; failure -> Failed; open -> Loading; stop -> Empty |
| Ended | Natural EOF reached; no automatic next item remains | Replay -> Loading; open/next -> Loading; stop -> Empty |
| Failed | Current load/play failed; engine remains usable | Retry/open/next -> Loading; stop -> Empty |
| ShuttingDown | No new playback intent is accepted | Orderly teardown -> process exit |

`buffering` can be true during Ready. Seeking remembers the prior requested pause state and resolves on the confirmed engine outcome. Only the active generation can change the view or persist progress.

```mermaid
stateDiagram-v2
    [*] --> Empty: engine initialized
    Empty --> Loading: open
    Loading --> Ready: loaded
    Loading --> Failed: load error
    Ready --> Ready: pause / seek / tracks
    Ready --> Loading: open or next
    Ready --> Ended: natural EOF, no next
    Ready --> Failed: playback error
    Ended --> Loading: replay or next
    Failed --> Loading: retry or another file
    Ready --> Empty: stop
    Failed --> Empty: stop
    Empty --> ShuttingDown: close
    Loading --> ShuttingDown: close
    Ready --> ShuttingDown: close
```

The table is authoritative; the diagram omits some transitions for readability.

## Opening and replacing media

- File dialog and command-line arguments may contain multiple file paths. A single path replaces the active queue with that item; multiple paths replace it and play the first. The explicit Add files action appends without interrupting playback.
- Dropping one recognized subtitle file during Ready attaches it to the current item. Dropping only subtitle files while no item is loaded explains that a video must be opened first. A media drop replaces the queue; accompanying subtitles attach to the first loaded media item. Do not attach a subtitle to a superseded generation.
- Preserve dialog/argument/drop order when the OS supplies one. If it does not, use natural filename order and document this in UI help.
- A dropped local M3U/M3U8 file imports as a playlist. Mixed media/playlist drops are rejected with an instruction to import the playlist separately.
- Open folder, a dropped folder or a folder argument replaces the queue with the audio and video files inside it, including subfolders, in natural name order (2 before 10). Files are recognized by extension. The scan runs off the UI thread, does not follow links, and stops at 12 levels, 200,000 directory entries or a full queue. A folder without media says so and leaves the queue alone.
- Files opened from another app go to the window that is already open and bring it to the front. Files that arrive within 1.5 seconds of each other are one request and share the queue, because Explorer starts one process per selected file. Settings can turn this off; `--software` always opens its own window.
- Validate local path type and length before dispatch. File extensions help route subtitles/playlists, but the engine determines whether a media file is decodable.
- A newer open supersedes an older request. Serialize native loads, ignore obsolete state, and preserve each outgoing file's last valid progress snapshot before replacement.
- The first picture appears before the sound device is ready. Picture and sound then start together ([ADR 0019](decisions/0019-faster-opening.md)).
- Initial playback is automatic after loading, except when a paused queue selection explicitly requests pause. Never resume the old item because a late event arrived.

Use typed/native command arguments; never interpolate a path into a command string interpreted by a shell. Reject network URLs and non-file playlist schemes in the first-release UI: a web address typed into Open path, dropped or passed by another launch is not queued, and a message says that web addresses are not supported. This UI restriction is not a native decoder sandbox; see [security and privacy](security-and-privacy.md).

## Transport

Play/pause sets the desired state once and confirms it through observations. Clicking play on Ended reloads the same item at zero, without applying an old resume point. Stop saves eligible progress, stops playback, and returns Empty while keeping the queue available.

Seek by slider release uses an absolute exact seek where the format supports it. Left/Right uses relative -5/+5 seconds; Shift changes this to -30/+30. Clamp to the known playable range. For unknown duration, disable absolute seeking; relative seek may remain available if the engine reports seekable. Nonseekable media must not issue unsupported seek operations.

During slider drag, show a preview timestamp without repeatedly seeking. On release dispatch one final target; rapid keyboard repeats coalesce to the latest accumulated target. Ignore obsolete seek completions. Preserve pause through seeks. Loading and seek actions must not block input or painting.

Speed is 0.25x to 4x, default 1x. Volume is 0-150, default 70; above 100 amplifies; mute preserves the previous volume. Persist volume/mute and the preferred speed, but initialize them before autoplay so a new file does not briefly play at a different volume.

Jump to time accepts seconds, `m:ss` or `h:mm:ss` with optional decimals, and explains a typo or a time past the end. Next and previous frame pause the video first; stepping onto the last frame stays there. Chapters inside a file can be listed and chosen; Previous chapter returns to the current chapter's start when more than three seconds into it. Disc titles are not supported.

The A–B loop key sets the start, then the end, then clears the loop. An end at or before the start moves the start. A start without an end does not repeat anything.

## Picture and sound adjustments

Aspect ratio, crop, zoom, audio delay and the A–B loop belong to the open file and return to normal for the next one. Crop cuts the picture evenly from two sides to the chosen shape and accounts for a forced aspect ratio. Zoom is 50% to 200%. Audio delay moves in 0.05-second steps within -60 to +60 seconds; positive plays sound later.

A snapshot saves the current picture with subtitles, at the video's own resolution, as a new PNG in the Pictures folder's `Velour` subfolder. It never overwrites a file.

Rotation, flips, colors, sharpening, noise reduction, smooth color bands and the deinterlacing choice also belong to the open file. Rotation adds quarter turns to the file's own rotation. Flips, aspect ratio and crop follow the picture as seen after rotation. A snapshot includes flips and noise reduction, but not rotation, color changes, sharpening or band smoothing.

Deinterlacing is Automatic for each file: only frames marked as interlaced are changed, and they are shown at the field rate. On treats every frame as interlaced, for recordings with missing marks; Off shows frames as stored.

Equalizer, Even out volume, compressor, space effects and surround passthrough are saved and apply to every file. Choosing an equalizer preset lowers the preamp by the preset's largest boost, and a limiter ends every effect chain, so boosts do not distort. Stereo mode and pitch (12 semitones either way, speed unchanged) belong to the open file.

Surround passthrough sends Dolby Digital and DTS, or all supported formats, to the output device without decoding. Sound sent this way cannot be changed here: effects are skipped and the receiver sets the volume. A stereo mode, pitch or speed change, or a visual, decodes the sound instead. After visuals are switched off, passthrough returns with the next file. When the device does not start encoded sound within two seconds, playback continues with decoded sound and a message; choosing another device or passthrough setting tries again.

## Bookmarks

A bookmark is a named position in one file, up to 200 per file. Adding one uses the current position and the name `Bookmark N`; a second one at the same position changes nothing. Choosing a bookmark seeks there without changing pause. Bookmarks are found by the file's path, do not depend on the history setting, and stay when history is cleared.

## Output device

The chosen output device is saved. When it is not connected, playback uses the Windows default without forgetting the choice; if it disappears during playback, sound moves to the default device with a message.

## Track and subtitle policy

- Observe track availability and selected IDs; do not equate list position with engine track ID.
- Prefer the user's ordered audio languages, then the engine default. For subtitles prefer configured languages and the configured mode: Auto, Off, or Always when available. Auto honors engine forced/default selection without overriding an explicit user choice for the current item.
- Explicit loading of an external subtitle selects it. Discover same-basename sidecars only in the media directory, with recognized language suffixes. Bound discovery to 200 directory entries; offer explicit selection when the directory is larger. Do not enumerate recursively or fetch online subtitles.
- Recognized sidecar names are `<name>.<ext>`, `<name>.<language>.<ext>`, `<name>.<flag>.<ext>` and `<name>.<language>.<flag>.<ext>`, where language is a 2-3 letter code with optional region and flag is forced, sdh, cc or default. Attach explicit subtitles and sidecars only after their own item loads. Explicit subtitles win. Otherwise, unless the mode is Off, select a sidecar in the first preferred language that has one; keep an engine-selected embedded subtitle already in an earlier preferred language; else select the plain sidecar (sorted first).
- Target SRT, ASS/SSA, WebVTT, and embedded text/image subtitle samples as described in [compatibility](compatibility.md). Let libmpv/libass perform composition and ASS styling.
- Delay increments are 0.1 seconds; positive delay displays subtitles later. Clamp user delay to -60 to +60 seconds and provide Reset. Reset to zero on each different media item; switching tracks within an item preserves the current delay.
- Subtitle size, font, color and text encoding are saved and apply to every file. Styled ASS and picture subtitles keep their own font and color. The encoding applies to text files that are not UTF-8; changing it reloads the current subtitle file.
- Persist preferred languages and subtitle mode. Session-specific numeric track IDs and subtitle delay do not become preferences for unrelated files.
- Missing saved language preferences fall back gracefully. A selected track disappearing updates the view and gives a concise message.

## Queue and saved playlists

The application owns queue order and next-item policy. Keep only the current item in the engine's internal playlist so two independent playlist systems cannot advance simultaneously.

Entries can repeat the same media. Each has its own entry ID. Selecting an entry opens it and plays; paused double-click behavior is the same as play. Next and Previous select adjacent entries. Previous always selects the previous entry, not a restart shortcut. At either boundary with no neighbor, keep the current selection and give a quiet boundary indication.

Natural EOF advances to the next entry. At the final entry, enter Ended and keep the last video frame on screen. Reaching the end while paused is not natural EOF: the item stays paused there until playback continues. A file that opens but decodes no audio or video is a failure, not EOF. Repeat Off/One/All is available; default Off. Repeat One replays natural EOF at zero; it does not loop a failed item. Explicit Next still moves to the neighbor. Repeat All wraps at natural EOF and explicit Next/Previous.

Shuffle plays every entry once in random order before Next stops or Repeat All draws a new order. The list itself never moves. Previous retraces the order; choosing an entry plays it now and continues from there; new entries join those still to come. The setting is saved, the order is not.

Search shows only the entries whose file names contain every typed word, in any order and ignoring case. It never changes the queue, what plays next or what is saved. Enter plays the first match. Reordering is unavailable while a search is active because neighbors may be hidden.

Sort rearranges the list once by name (2 before 10), by name in reverse, by folder or by file type; later additions still go to the end. Playback continues and the active entry stays active. Shuffle keeps its own order.

Close when the queue ends closes the window normally when the last item finishes, so progress is saved. It applies to this window only and is never saved. Repeat One and Repeat All never reach the end. If the queue ends because files couldn't be played, the window stays open with the message.

Remove a noncurrent entry without interrupting playback. Removing the active entry captures progress and selects its former next neighbor, otherwise its previous neighbor. Continue playing only if the removed item was playing; otherwise load the replacement paused. If the queue becomes empty, stop. Reordering preserves the active entry ID.

On a load failure, mark the entry and try the next candidate once. Maintain an attempt set for this advancement cycle; never loop failed entries indefinitely even with Repeat All/One. Successful playback clears that cycle. If no playable candidate remains, stop advancement and show a recoverable failure summary. Queue transport actions during replacement apply to the newest intended selection.

Saved playlists are explicit snapshots, separate from the current queue draft. Editing a queue loaded from a saved playlist does not modify the saved playlist until Save. Restore the last queue on launch in a stopped state; do not autoplay on application startup without a file argument or user action.

Subtitles found online are treated like subtitle files beside the video: every download is attached when a video with the same content opens again, and the saved track preferences decide which one is shown.

Cover art is not video: audio rules for resume, controls and snapshots apply to files that only have a cover. Visuals are drawn by an engine filter graph that reads the selected audio track. The graph is rebuilt when another audio track is chosen, replaced by a pass-through graph when visuals are turned off during playback, and cleared before each file opens. A file with real video never uses it.

Support UTF-8 M3U8 and UTF-8 M3U input initially. Skip blank lines and recognized comments/metadata, resolve relative paths against the playlist directory, and reject nested playlists, URL schemes and executable directives. Limits: 2 MiB per playlist, 10,000 entries, 32 KiB per line. Report skipped/invalid lines. Skip network and device paths (`\\server\share`, in any spelling) unless the playlist is on that same share, and say so: opening one makes Windows contact the server and can expose sign-in details. This applies to imported playlist files only; files the person opens, drops or saved in a Velour playlist may be on a network share. Drive letters are accepted, including mapped network drives. Export M3U8 with a header, readable display labels that fit the line limit, and relative paths for files under the export directory. Use absolute local paths for other files. Report unrepresentable paths or an export that exceeds the import limits before writing the destination. Internal playlists still preserve native paths.

## Resume playback

Default: resume videos automatically; audio-only items start at zero. A future setting may extend resume to audio, but it is outside this release.

The Resume videos preference controls both applying and recording resume points. When disabled, start videos at zero and stop new progress writes; existing resume points remain until history is cleared or disabled. Recent-history recording can remain enabled independently. Disabling history overrides Resume videos, deletes existing recent/progress records, and prevents new writes to either history table.

A resume point is eligible only when the current item is a seekable video, duration is known and at least 120 seconds, position is at least 10 seconds, and playback is not complete. Completion means natural EOF, position at least 95% of duration, or no more than 30 seconds remaining. Both eligibility and completion use confirmed engine values, not the seek-bar preview.

Capture eligible progress at most every 5 seconds while playing, and immediately on pause, stop, item replacement, active queue removal, and orderly close. Save nothing for a stale generation or failed load. A confirmed completion threshold clears an earlier resume point instead of leaving an older position behind; natural EOF also clears it even if Repeat One will replay. Recheck stored identity/size/mtime before applying resume. A changed file starts at zero and invalidates the old point; a timestamp-only change may lose resume rather than applying it to uncertain content.

After FILE_LOADED and duration/seekability validation, apply the saved position before unpausing. Display the start-over message from [design](design.md). Start over immediately seeks to zero and clears the stored resume point. Do not auto-seek if the user has already explicitly sought during this load. Unknown/invalid saved positions are discarded.

## Errors, buffering and devices

Use recoverable file, decode, subtitle, audio-device, graphics, and persistence error categories. A missing file supports Locate; relinking invalidates resume until identity is checked. Engine initialization failure supports Retry and diagnostics; do not pretend it is an ordinary invalid-file error.

Software fallback is allowed for unsupported hardware decode paths. Provide Auto and Software decoding settings. Record the actual active decoder and any fallback; do not label Auto as proof of hardware use. See the [mpv hardware decoding options](https://mpv.io/manual/stable/#options-hwdec).

Color planes are enlarged with the bilinear filter (`cscale`). The engine's default filter runs at the video's full size and, in 4K, kept an integrated graphics chip about 92% busy, so frames dropped whenever anything else drew.

While a video plays, Windows is asked to keep the screen and the computer on; for sound alone, only the computer. The request ends when playback pauses, stops or ends.

Videos with more than 2560×1600 pixels are drawn with Direct3D, and their decoded frames stay on the graphics chip. All others are drawn with OpenGL, and hardware decoders copy their frames through main memory. If Direct3D does not work, or with `--opengl`, OpenGL draws everything. See [ADR 0020](decisions/0020-direct3d-for-4k.md).

Only the Direct3D sharing method is allowed (`gpu-hwdec-interop=d3d11va`). Otherwise the engine loads every method at startup, including NVIDIA's, which wakes the second graphics chip of a laptop and makes the process wait for it when closing.

Buffered/stalled media keeps transport responsive and exposes a loading indicator only after 300 milliseconds to avoid flicker. After 10 seconds without progress, offer Stop/Open another file; do not repeatedly restart the engine. Device loss pauses or reports unavailable audio and offers retry; it must not discard the queue or repeatedly open dialogs.

## Required behavior checks

See [testing](testing.md) for the test IDs covering this contract. In particular, verify rapid A->B->C loads, seek then replace, close during load, EOF versus stop, current-entry removal, all-bad queues, disabled history, resume boundaries, and external subtitles arriving during replacement.
