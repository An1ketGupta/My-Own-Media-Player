# Local data model

Status: schema version 2 is implemented by `src/storage.rs` (embedded migrations 1 and 2) and preferences by `src/preferences.rs`. Unit tests and [M4 evidence](../verification/m4/README.md) cover creation, constraints, future-schema refusal, corrupt/read-only files, conflicts, native paths, retention and history deletion. A version 1 upgrade is tested; version 2 only adds the `bookmark` table.

## Storage boundaries

SQLite stores media identities, recent-history entries, resume positions, bookmarks, named playlists and the queue draft. TOML stores user preferences. Media bytes remain in their original files. No online database or account is required.

One storage worker owns a connection per process. Enable foreign keys on every connection before transactions; SQLite documents that enforcement needs explicit configuration in [foreign-key support](https://www.sqlite.org/foreignkeys.html). Use a finite busy timeout, initially 2 seconds, off the UI thread. Start with the default journal mode; introduce WAL only after measured concurrency needs and updated backup rules justify it.

## Identity and native paths

Each known file has a stable database ID. Store a platform discriminator and the native absolute path representation: UTF-16LE code units on Windows, raw path bytes on Unix. `path_display` is presentation only. Never reconstruct an identity from a lossy display string.

For an existing path, normalize absolute components through platform file APIs where possible. Do not blindly lowercase paths; Windows can expose case-sensitive directories. Resolve equivalent existing files using OS file identity when available, and treat failure to establish identity conservatively. Do not scan a whole disk or hash a movie on open. Size and modification time are change detectors, not cryptographic content identity.

The application adapter must define its lossless native-to-engine path representation during M0. If a native path cannot be represented by the selected libmpv API, show an actionable unsupported-path error; never pass a silently altered path. Such a failure does not authorize changing or renaming the user's file.

Relink is an explicit operation. Validate the selected new path, merge known duplicate identity records transactionally when appropriate, preserve playlist entries, and invalidate resume until the new content is confirmed.

## Proposed schema

Timestamps are signed Unix milliseconds in UTC. Durations and positions are integer milliseconds. Booleans use 0/1 integers. IDs are database-assigned integers and are distinct from native engine track IDs or controller generations.

```sql
PRAGMA foreign_keys = ON;
BEGIN;

CREATE TABLE media (
    id INTEGER PRIMARY KEY,
    platform TEXT NOT NULL CHECK (platform IN ('windows', 'unix')),
    native_path BLOB NOT NULL,
    path_display TEXT NOT NULL,
    file_size INTEGER CHECK (file_size IS NULL OR file_size >= 0),
    modified_ms INTEGER,
    duration_ms INTEGER CHECK (duration_ms IS NULL OR duration_ms >= 0),
    title TEXT,
    created_ms INTEGER NOT NULL,
    UNIQUE (platform, native_path)
);

CREATE TABLE recent_play (
    media_id INTEGER PRIMARY KEY REFERENCES media(id) ON DELETE CASCADE,
    opened_ms INTEGER NOT NULL
);

CREATE TABLE playback_progress (
    media_id INTEGER PRIMARY KEY REFERENCES media(id) ON DELETE CASCADE,
    position_ms INTEGER NOT NULL CHECK (position_ms >= 0),
    duration_ms INTEGER NOT NULL CHECK (duration_ms >= 120000),
    recorded_size INTEGER NOT NULL CHECK (recorded_size >= 0),
    recorded_modified_ms INTEGER NOT NULL,
    updated_ms INTEGER NOT NULL,
    CHECK (position_ms < duration_ms)
);

CREATE TABLE playlist (
    id INTEGER PRIMARY KEY,
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 120),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
    created_ms INTEGER NOT NULL,
    updated_ms INTEGER NOT NULL
);

CREATE TABLE playlist_entry (
    id INTEGER PRIMARY KEY,
    playlist_id INTEGER NOT NULL REFERENCES playlist(id) ON DELETE CASCADE,
    media_id INTEGER NOT NULL REFERENCES media(id),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    display_title TEXT,
    UNIQUE (playlist_id, ordinal)
);

CREATE TABLE queue_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    revision INTEGER NOT NULL DEFAULT 1 CHECK (revision >= 1),
    active_entry_id INTEGER,
    repeat_mode TEXT NOT NULL DEFAULT 'off'
        CHECK (repeat_mode IN ('off', 'one', 'all')),
    updated_ms INTEGER NOT NULL
);

CREATE TABLE queue_entry (
    id INTEGER PRIMARY KEY,
    queue_id INTEGER NOT NULL REFERENCES queue_state(id) ON DELETE CASCADE
        CHECK (queue_id = 1),
    media_id INTEGER NOT NULL REFERENCES media(id),
    ordinal INTEGER NOT NULL CHECK (ordinal >= 0),
    UNIQUE (queue_id, ordinal)
);

CREATE INDEX recent_play_opened ON recent_play(opened_ms DESC);
CREATE INDEX progress_updated ON playback_progress(updated_ms DESC);
CREATE INDEX playlist_entry_media ON playlist_entry(media_id);
CREATE INDEX queue_entry_media ON queue_entry(media_id);

PRAGMA user_version = 1;
COMMIT;
```

Migration 2:

```sql
CREATE TABLE bookmark (
    id INTEGER PRIMARY KEY,
    media_id INTEGER NOT NULL REFERENCES media(id) ON DELETE CASCADE,
    position_ms INTEGER NOT NULL CHECK (position_ms >= 0),
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 120),
    created_ms INTEGER NOT NULL,
    UNIQUE (media_id, position_ms)
);
```

An app version that only knows schema 1 refuses to open an upgraded database and keeps the file.

`queue_state.active_entry_id` is an application-validated reference to a current `queue_entry` in the same transaction. Clear or replace it whenever entries are deleted. It intentionally has no foreign key to avoid circular insertion/deletion ordering; validate it on every load and save.

The database enforces structural invariants; [resume eligibility](playback.md#resume-playback) and filesystem validity are enforced by the controller/repository. Invalid/infinite engine timestamps are rejected before integer conversion. Missing file metadata means no persistent resume point for that session.

## Transactions and concurrent processes

- Save a named playlist and all its entries in one transaction. Duplicate media references are valid; duplicate ordinals are not.
- Reorder using transactional delete/reinsert or another constraint-safe method; direct ordinal swaps can violate unique constraints mid-update.
- Increment `revision` on queue/playlist changes. An update must compare the revision read by that process. A conflict returns a typed result; offer reload or save-as rather than silent overwrite.
- A queue draft has one singleton row created on first persistence, not on every startup. A launch may restore it, but restores stopped state.
- Resume upserts accept only active-generation snapshots. Across processes, reject an older `updated_ms` record from overwriting newer progress. Wall-clock comparisons cannot resolve every simultaneous-play ambiguity; last valid write wins for equal timestamps and this limitation is documented.
- Event generations are transient application state and are never compared as global identities across processes.

## Retention and privacy

Keep up to 100 recent records and 1,000 resume records, trimming oldest timestamps after writes. Separate these limits so a less-recent long video may still have resume state. Prune unreferenced media rows after trimming when they belong to no recent/progress record, bookmark or saved/current queue. Bookmarks are limited to 200 per file and are never trimmed.

History enabled defaults true. Turning it off deletes recent and resume records and stops new history/progress writes. Named playlists, bookmarks and the persisted queue still contain their required paths; the UI explains this distinction. Clear history removes recent/progress records and prunes unused media rows. Clear queue and Delete saved playlist are separate actions and never delete source files. Delete saved playlist and Clear history ask for confirmation first because they cannot be undone. Saving a new playlist under a name already used (ignoring case) asks whether to replace that playlist or save under a new name such as `Name (2)`; names are not unique in storage, but the interface does not create duplicates silently. Logs are independently clearable.

## Preferences

Proposed initial TOML representation:

```toml
schema_version = 1

[playback]
volume = 70.0
muted = false
speed = 1.0
hardware_decoding = "auto"
preferred_audio_languages = []
preferred_subtitle_languages = []
subtitle_mode = "auto"
shuffle = false
audio_device = "auto"
visual = "off"

[subtitles]
scale = 1.0
font = ""
color = "white"
encoding = "auto"

[sound]
equalizer = false
preamp = 0.0
bands = [0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0, 0.0]
even_volume = false
compressor = "off"
spatial = "off"
passthrough = "off"

[history]
enabled = true
resume_video = true

[ui]
theme = "dark"
reduced_motion = false
always_show_controls = false
queue_visible = false
single_window = true
global_shortcuts = false
tray_icon = false
language = "system"          # or en, de, es, fr, hi

[online]
check_updates = false
last_update_check = 0        # seconds since 1970; 0 = never
find_art = false

# Only shortcuts that differ from the defaults; "" means none.
[shortcuts]
mute = "Ctrl+M"

[global_shortcuts]
play_pause = "Ctrl+Alt+P"

[diagnostics]
level = "info"
```

Covers found online are kept in `Artwork` beside the database, at most 500 of them, under names derived from artist and album. Clearing or turning off history deletes them; with history off a cover is only kept until the next one is saved.

Subtitles found online are kept in `Subtitles` beside the database, named after a fingerprint of the video's content, the service's number and the language. Clearing or turning off history deletes them too, and the same rule applies with history off. The account for the service is not application data; see [security and privacy](security-and-privacy.md#online-lookups).

Drawing programs compiled by the engine are kept in `Shaders` beside the database, named by a fingerprint of their source. They hold nothing about the media. The folder can be deleted at any time, and is emptied at a start that finds more than 400 of them.

Validate enum values, ranges and finite floats. Shortcut entries accept only known commands and allowed key combinations; a rejected entry keeps its default. Unknown optional keys can be ignored for forward compatibility; an unsupported schema version must be reported and preserved rather than overwritten. Do not deserialize arbitrary mpv options or executable commands from the preferences file. Window geometry can be added as a versioned optional structure when implemented and must be clamped to the current work area.

Write settings to a sibling temporary file, flush, and atomically replace using platform-appropriate APIs. Serialize updates on the storage worker, preserve a last-known-good backup, and merge dirty preference keys against the latest compatible file when another process modified it. Detect unrecoverable conflict or invalid data; do not silently reset the user's entire configuration.

## Migration and recovery

Use ordered, embedded migrations and SQLite `user_version`. Test fresh creation and every supported old-version upgrade. Snapshot the database using SQLite's backup mechanism or a closed-connection copy before a destructive migration; copying a live database file is not a backup strategy. Run each migration transactionally.

On future schema versions, migration failure, read-only storage or corruption: preserve the existing file, show a recoverable message, and continue with in-memory queue/preferences as appropriate. Do not auto-delete or auto-replace a broken database. Recovery/reset must be an explicit user action and should retain a backup. Source media is always outside the recovery operation.
