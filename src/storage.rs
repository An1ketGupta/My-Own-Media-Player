//! SQLite repository for M4: media identity, history, resume points, saved playlists and the
//! queue draft. One owner per process (the storage worker); never used while painting.
//! Schema and rules are specified in docs/data-model.md.
use crate::queue::{EntryId, Repeat};
use crate::resume::Stored;
use rusqlite::{Connection, OpenFlags, OptionalExtension, Transaction, params};
use std::path::{Path, PathBuf};
use std::time::Duration;
use thiserror::Error;

pub const SCHEMA_VERSION: i64 = 2;
pub const RECENT_LIMIT: i64 = 100;
pub const PROGRESS_LIMIT: i64 = 1000;
/// Bookmarks kept for one file.
pub const BOOKMARK_LIMIT: i64 = 200;

/// Ordered, embedded migrations. Index N migrates from user_version N to N + 1.
const MIGRATIONS: &[&str] = &[
    r"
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
",
    r"
CREATE TABLE bookmark (
    id INTEGER PRIMARY KEY,
    media_id INTEGER NOT NULL REFERENCES media(id) ON DELETE CASCADE,
    position_ms INTEGER NOT NULL CHECK (position_ms >= 0),
    name TEXT NOT NULL CHECK (length(trim(name)) BETWEEN 1 AND 120),
    created_ms INTEGER NOT NULL,
    UNIQUE (media_id, position_ms)
);
",
];

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("Your saved playlists and history could not be opened. Playback can continue.")]
    Open(#[source] rusqlite::Error),
    #[error("Your saved data was created by a newer version (schema {0}). It was left unchanged.")]
    FutureSchema(i64),
    #[error("Your saved data could not be updated. Playback can continue.")]
    Sqlite(#[from] rusqlite::Error),
    #[error("This was changed by another Hushframe window. Reload it or save as a new playlist.")]
    Conflict { current: i64 },
    #[error("That saved playlist no longer exists.")]
    NotFound,
    #[error("Playlist names need 1 to 120 characters.")]
    InvalidName,
    #[error("Bookmark names need 1 to 120 characters.")]
    InvalidBookmark,
    #[error("This file already has 200 bookmarks. Delete one to add another.")]
    TooManyBookmarks,
}
impl StorageError {
    /// Stable, path-free category for logs.
    pub fn category(&self) -> &'static str {
        match self {
            Self::Open(_) => "storage_open",
            Self::FutureSchema(_) => "storage_future_schema",
            Self::Sqlite(_) => "storage_sqlite",
            Self::Conflict { .. } => "storage_conflict",
            Self::NotFound => "storage_not_found",
            Self::InvalidName => "storage_invalid_name",
            Self::InvalidBookmark => "storage_invalid_bookmark",
            Self::TooManyBookmarks => "storage_bookmark_limit",
        }
    }
}

/// Lossless platform path identity: UTF-16LE code units on Windows, raw bytes on Unix.
pub fn native_key(path: &Path) -> (&'static str, Vec<u8>) {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStrExt;
        (
            "windows",
            path.as_os_str()
                .encode_wide()
                .flat_map(u16::to_le_bytes)
                .collect(),
        )
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        ("unix", path.as_os_str().as_bytes().to_vec())
    }
}

/// Reconstruct a native path. Records from another platform are not usable here.
pub fn native_path(platform: &str, bytes: &[u8]) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        use std::os::windows::ffi::OsStringExt;
        let (pairs, rest) = bytes.as_chunks::<2>();
        if platform != "windows" || !rest.is_empty() {
            return None;
        }
        let units: Vec<u16> = pairs.iter().map(|pair| u16::from_le_bytes(*pair)).collect();
        Some(PathBuf::from(std::ffi::OsString::from_wide(&units)))
    }
    #[cfg(unix)]
    {
        use std::os::unix::ffi::OsStrExt;
        (platform == "unix").then(|| PathBuf::from(std::ffi::OsStr::from_bytes(bytes)))
    }
}

pub fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |elapsed| {
            elapsed.as_millis().min(i64::MAX as u128) as i64
        })
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recent {
    pub path: PathBuf,
    pub display: String,
    pub opened_ms: i64,
    /// Saved position and duration in milliseconds, when playback stopped partway.
    pub progress: Option<(i64, i64)>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct PlaylistSummary {
    pub id: i64,
    pub name: String,
    pub revision: i64,
    pub entries: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct SavedPlaylist {
    pub id: i64,
    pub name: String,
    pub revision: i64,
    pub entries: Vec<(PathBuf, String)>,
}

/// A named position in one file.
#[derive(Clone, Debug, PartialEq)]
pub struct Bookmark {
    pub id: i64,
    pub position_ms: i64,
    pub name: String,
}

#[derive(Clone, Debug, PartialEq)]
pub struct QueueSnapshot {
    pub revision: i64,
    pub entries: Vec<(EntryId, PathBuf)>,
    pub active: Option<EntryId>,
    pub repeat: Repeat,
}

pub struct Store {
    connection: Connection,
}

impl Store {
    /// Open or create the database. A future schema, corruption or failed migration leaves the
    /// file unchanged and returns an error so the app can continue in memory.
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let connection = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_WRITE
                | OpenFlags::SQLITE_OPEN_CREATE
                | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )
        .map_err(StorageError::Open)?;
        Self::configure(connection)
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        Self::configure(Connection::open_in_memory().map_err(StorageError::Open)?)
    }

    fn configure(mut connection: Connection) -> Result<Self, StorageError> {
        connection
            .pragma_update(None, "foreign_keys", true)
            .map_err(StorageError::Open)?;
        connection
            .busy_timeout(Duration::from_secs(2))
            .map_err(StorageError::Open)?;
        // Reading the version also detects a non-database file before any write.
        let version: i64 = connection
            .pragma_query_value(None, "user_version", |row| row.get(0))
            .map_err(StorageError::Open)?;
        if version > SCHEMA_VERSION {
            return Err(StorageError::FutureSchema(version));
        }
        for (index, migration) in MIGRATIONS.iter().enumerate().skip(version as usize) {
            let transaction = connection.transaction().map_err(StorageError::Open)?;
            transaction
                .execute_batch(migration)
                .map_err(StorageError::Open)?;
            transaction
                .pragma_update(None, "user_version", index as i64 + 1)
                .map_err(StorageError::Open)?;
            transaction.commit().map_err(StorageError::Open)?;
        }
        Ok(Self { connection })
    }

    pub fn schema_version(&self) -> Result<i64, StorageError> {
        Ok(self
            .connection
            .pragma_query_value(None, "user_version", |row| row.get(0))?)
    }

    fn media_id(transaction: &Transaction<'_>, path: &Path, now: i64) -> Result<i64, StorageError> {
        let (platform, key) = native_key(path);
        Ok(transaction.query_row(
            "INSERT INTO media (platform, native_path, path_display, created_ms)
             VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT (platform, native_path) DO UPDATE SET path_display = excluded.path_display
             RETURNING id",
            params![platform, key, path.to_string_lossy(), now],
            |row| row.get(0),
        )?)
    }

    fn existing_media(&self, path: &Path) -> Result<Option<i64>, StorageError> {
        let (platform, key) = native_key(path);
        Ok(self
            .connection
            .query_row(
                "SELECT id FROM media WHERE platform = ?1 AND native_path = ?2",
                params![platform, key],
                |row| row.get(0),
            )
            .optional()?)
    }

    fn prune(transaction: &Transaction<'_>) -> Result<(), StorageError> {
        transaction.execute(
            "DELETE FROM media WHERE id NOT IN (
                SELECT media_id FROM recent_play UNION SELECT media_id FROM playback_progress
                UNION SELECT media_id FROM playlist_entry UNION SELECT media_id FROM queue_entry
                UNION SELECT media_id FROM bookmark)",
            [],
        )?;
        Ok(())
    }

    pub fn record_opened(&mut self, path: &Path, now: i64) -> Result<(), StorageError> {
        let transaction = self.connection.transaction()?;
        let id = Self::media_id(&transaction, path, now)?;
        transaction.execute(
            "INSERT INTO recent_play (media_id, opened_ms) VALUES (?1, ?2)
             ON CONFLICT (media_id) DO UPDATE SET opened_ms = excluded.opened_ms",
            params![id, now],
        )?;
        transaction.execute(
            "DELETE FROM recent_play WHERE media_id NOT IN
             (SELECT media_id FROM recent_play ORDER BY opened_ms DESC, media_id DESC LIMIT ?1)",
            [RECENT_LIMIT],
        )?;
        Self::prune(&transaction)?;
        Ok(transaction.commit()?)
    }

    pub fn recent(&self, limit: i64) -> Result<Vec<Recent>, StorageError> {
        let mut statement = self.connection.prepare(
            "SELECT m.platform, m.native_path, m.path_display, r.opened_ms,
                    p.position_ms, p.duration_ms
             FROM recent_play r JOIN media m ON m.id = r.media_id
             LEFT JOIN playback_progress p ON p.media_id = r.media_id
             ORDER BY r.opened_ms DESC, r.media_id DESC LIMIT ?1",
        )?;
        let rows = statement.query_map([limit], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Vec<u8>>(1)?,
                row.get::<_, String>(2)?,
                row.get::<_, i64>(3)?,
                row.get::<_, Option<i64>>(4)?.zip(row.get(5)?),
            ))
        })?;
        let mut result = Vec::new();
        for row in rows {
            let (platform, key, display, opened_ms, progress) = row?;
            if let Some(path) = native_path(&platform, &key) {
                result.push(Recent {
                    path,
                    display,
                    opened_ms,
                    progress,
                });
            }
        }
        Ok(result)
    }

    /// Upsert a resume point. An older `updated_ms` never overwrites newer progress.
    pub fn save_progress(
        &mut self,
        path: &Path,
        stored: Stored,
        now: i64,
    ) -> Result<(), StorageError> {
        let transaction = self.connection.transaction()?;
        let id = Self::media_id(&transaction, path, now)?;
        transaction.execute(
            "INSERT INTO playback_progress
             (media_id, position_ms, duration_ms, recorded_size, recorded_modified_ms, updated_ms)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (media_id) DO UPDATE SET
                position_ms = excluded.position_ms, duration_ms = excluded.duration_ms,
                recorded_size = excluded.recorded_size,
                recorded_modified_ms = excluded.recorded_modified_ms,
                updated_ms = excluded.updated_ms
             WHERE excluded.updated_ms >= playback_progress.updated_ms",
            params![
                id,
                stored.position_ms,
                stored.duration_ms,
                stored.size.min(i64::MAX as u64) as i64,
                stored.modified_ms,
                now
            ],
        )?;
        transaction.execute(
            "DELETE FROM playback_progress WHERE media_id NOT IN
             (SELECT media_id FROM playback_progress ORDER BY updated_ms DESC, media_id DESC LIMIT ?1)",
            [PROGRESS_LIMIT],
        )?;
        Self::prune(&transaction)?;
        Ok(transaction.commit()?)
    }

    pub fn progress(&self, path: &Path) -> Result<Option<Stored>, StorageError> {
        let Some(id) = self.existing_media(path)? else {
            return Ok(None);
        };
        Ok(self
            .connection
            .query_row(
                "SELECT position_ms, duration_ms, recorded_size, recorded_modified_ms
                 FROM playback_progress WHERE media_id = ?1",
                [id],
                |row| {
                    Ok(Stored {
                        position_ms: row.get(0)?,
                        duration_ms: row.get(1)?,
                        size: row.get::<_, i64>(2)?.max(0) as u64,
                        modified_ms: row.get(3)?,
                    })
                },
            )
            .optional()?)
    }

    pub fn clear_progress(&mut self, path: &Path) -> Result<(), StorageError> {
        let Some(id) = self.existing_media(path)? else {
            return Ok(());
        };
        let transaction = self.connection.transaction()?;
        transaction.execute("DELETE FROM playback_progress WHERE media_id = ?1", [id])?;
        Self::prune(&transaction)?;
        Ok(transaction.commit()?)
    }

    /// Bookmarks of one file in playing order.
    pub fn bookmarks(&self, path: &Path) -> Result<Vec<Bookmark>, StorageError> {
        let Some(id) = self.existing_media(path)? else {
            return Ok(Vec::new());
        };
        let mut statement = self.connection.prepare(
            "SELECT id, position_ms, name FROM bookmark WHERE media_id = ?1 ORDER BY position_ms",
        )?;
        let rows = statement.query_map([id], |row| {
            Ok(Bookmark {
                id: row.get(0)?,
                position_ms: row.get(1)?,
                name: row.get(2)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    /// Add "Bookmark N" at a position. A position that already has one keeps it.
    pub fn add_bookmark(
        &mut self,
        path: &Path,
        position_ms: i64,
        now: i64,
    ) -> Result<(), StorageError> {
        let existing = self.bookmarks(path)?;
        if existing.iter().any(|b| b.position_ms == position_ms) {
            return Ok(());
        }
        if existing.len() as i64 >= BOOKMARK_LIMIT {
            return Err(StorageError::TooManyBookmarks);
        }
        let name = (1..)
            .map(|n| crate::tr!("Bookmark {}", n))
            .find(|name| existing.iter().all(|b| b.name != *name))
            .expect("an unused number exists");
        let transaction = self.connection.transaction()?;
        let media = Self::media_id(&transaction, path, now)?;
        // Another window may have added the same position since the check above.
        transaction.execute(
            "INSERT INTO bookmark (media_id, position_ms, name, created_ms)
             VALUES (?1, ?2, ?3, ?4) ON CONFLICT (media_id, position_ms) DO NOTHING",
            params![media, position_ms, name, now],
        )?;
        Ok(transaction.commit()?)
    }

    pub fn rename_bookmark(&mut self, id: i64, name: &str) -> Result<(), StorageError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 120 {
            return Err(StorageError::InvalidBookmark);
        }
        // One deleted in another window is simply gone from the list sent back.
        self.connection.execute(
            "UPDATE bookmark SET name = ?1 WHERE id = ?2",
            params![name, id],
        )?;
        Ok(())
    }

    pub fn delete_bookmark(&mut self, id: i64) -> Result<(), StorageError> {
        let transaction = self.connection.transaction()?;
        transaction.execute("DELETE FROM bookmark WHERE id = ?1", [id])?;
        Self::prune(&transaction)?;
        Ok(transaction.commit()?)
    }

    /// Delete recent and resume records. Saved playlists, bookmarks and the queue keep their paths.
    pub fn clear_history(&mut self) -> Result<(), StorageError> {
        let transaction = self.connection.transaction()?;
        transaction.execute("DELETE FROM recent_play", [])?;
        transaction.execute("DELETE FROM playback_progress", [])?;
        Self::prune(&transaction)?;
        Ok(transaction.commit()?)
    }

    pub fn playlists(&self) -> Result<Vec<PlaylistSummary>, StorageError> {
        let mut statement = self.connection.prepare(
            "SELECT p.id, p.name, p.revision, COUNT(e.id) FROM playlist p
             LEFT JOIN playlist_entry e ON e.playlist_id = p.id
             GROUP BY p.id ORDER BY p.name COLLATE NOCASE, p.id",
        )?;
        let rows = statement.query_map([], |row| {
            Ok(PlaylistSummary {
                id: row.get(0)?,
                name: row.get(1)?,
                revision: row.get(2)?,
                entries: row.get(3)?,
            })
        })?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub fn playlist(&self, id: i64) -> Result<SavedPlaylist, StorageError> {
        let (name, revision) = self
            .connection
            .query_row(
                "SELECT name, revision FROM playlist WHERE id = ?1",
                [id],
                |row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)),
            )
            .optional()?
            .ok_or(StorageError::NotFound)?;
        let mut statement = self.connection.prepare(
            "SELECT m.platform, m.native_path, COALESCE(e.display_title, m.path_display)
             FROM playlist_entry e JOIN media m ON m.id = e.media_id
             WHERE e.playlist_id = ?1 ORDER BY e.ordinal",
        )?;
        let rows = statement.query_map([id], |row| {
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, Vec<u8>>(1)?,
                row.get::<_, String>(2)?,
            ))
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let (platform, key, label) = row?;
            if let Some(path) = native_path(&platform, &key) {
                entries.push((path, label));
            }
        }
        Ok(SavedPlaylist {
            id,
            name,
            revision,
            entries,
        })
    }

    /// Save a playlist snapshot in one transaction. `existing` is (id, revision read);
    /// a stale revision returns `Conflict` and changes nothing. Returns (id, new revision).
    pub fn save_playlist(
        &mut self,
        name: &str,
        entries: &[(PathBuf, String)],
        existing: Option<(i64, i64)>,
        now: i64,
    ) -> Result<(i64, i64), StorageError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 120 {
            return Err(StorageError::InvalidName);
        }
        let transaction = self.connection.transaction()?;
        let (id, revision) = match existing {
            Some((id, read)) => {
                let changed = transaction.execute(
                    "UPDATE playlist SET name = ?1, revision = revision + 1, updated_ms = ?2
                     WHERE id = ?3 AND revision = ?4",
                    params![name, now, id, read],
                )?;
                if changed == 0 {
                    let current: Option<i64> = transaction
                        .query_row("SELECT revision FROM playlist WHERE id = ?1", [id], |row| {
                            row.get(0)
                        })
                        .optional()?;
                    return Err(match current {
                        Some(current) => StorageError::Conflict { current },
                        None => StorageError::NotFound,
                    });
                }
                transaction.execute("DELETE FROM playlist_entry WHERE playlist_id = ?1", [id])?;
                (id, read + 1)
            }
            None => {
                transaction.execute(
                    "INSERT INTO playlist (name, revision, created_ms, updated_ms)
                     VALUES (?1, 1, ?2, ?2)",
                    params![name, now],
                )?;
                (transaction.last_insert_rowid(), 1)
            }
        };
        for (ordinal, (path, label)) in entries.iter().enumerate() {
            let media = Self::media_id(&transaction, path, now)?;
            transaction.execute(
                "INSERT INTO playlist_entry (playlist_id, media_id, ordinal, display_title)
                 VALUES (?1, ?2, ?3, ?4)",
                params![id, media, ordinal as i64, label],
            )?;
        }
        Self::prune(&transaction)?;
        transaction.commit()?;
        Ok((id, revision))
    }

    /// Delete a saved playlist. Never touches source media.
    pub fn delete_playlist(&mut self, id: i64) -> Result<(), StorageError> {
        let transaction = self.connection.transaction()?;
        if transaction.execute("DELETE FROM playlist WHERE id = ?1", [id])? == 0 {
            return Err(StorageError::NotFound);
        }
        Self::prune(&transaction)?;
        Ok(transaction.commit()?)
    }

    pub fn queue(&self) -> Result<Option<QueueSnapshot>, StorageError> {
        let Some((revision, active, repeat)) = self
            .connection
            .query_row(
                "SELECT revision, active_entry_id, repeat_mode FROM queue_state WHERE id = 1",
                [],
                |row| {
                    Ok((
                        row.get::<_, i64>(0)?,
                        row.get::<_, Option<i64>>(1)?,
                        row.get::<_, String>(2)?,
                    ))
                },
            )
            .optional()?
        else {
            return Ok(None);
        };
        let mut statement = self.connection.prepare(
            "SELECT e.id, m.platform, m.native_path FROM queue_entry e
             JOIN media m ON m.id = e.media_id WHERE e.queue_id = 1 ORDER BY e.ordinal",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((
                row.get::<_, i64>(0)?,
                row.get::<_, String>(1)?,
                row.get::<_, Vec<u8>>(2)?,
            ))
        })?;
        let mut entries = Vec::new();
        for row in rows {
            let (id, platform, key) = row?;
            if let (Ok(id), Some(path)) = (u64::try_from(id), native_path(&platform, &key)) {
                entries.push((EntryId(id), path));
            }
        }
        let active = active
            .and_then(|id| u64::try_from(id).ok())
            .map(EntryId)
            .filter(|id| entries.iter().any(|(entry, _)| entry == id));
        Ok(Some(QueueSnapshot {
            revision,
            entries,
            active,
            repeat: Repeat::parse(&repeat).unwrap_or_default(),
        }))
    }

    /// Replace the queue draft. `read` is the revision this process last loaded or saved
    /// (`None` if no draft existed). Returns the new revision.
    pub fn save_queue(
        &mut self,
        entries: &[(EntryId, PathBuf)],
        active: Option<EntryId>,
        repeat: Repeat,
        read: Option<i64>,
        now: i64,
    ) -> Result<i64, StorageError> {
        let transaction = self.connection.transaction()?;
        let current: Option<i64> = transaction
            .query_row("SELECT revision FROM queue_state WHERE id = 1", [], |row| {
                row.get(0)
            })
            .optional()?;
        if current != read {
            return Err(StorageError::Conflict {
                current: current.unwrap_or(0),
            });
        }
        let active = active
            .filter(|id| entries.iter().any(|(entry, _)| entry == id))
            .and_then(|id| i64::try_from(id.0).ok());
        let revision = current.map_or(1, |value| value + 1);
        transaction.execute(
            "INSERT INTO queue_state (id, revision, active_entry_id, repeat_mode, updated_ms)
             VALUES (1, ?1, ?2, ?3, ?4)
             ON CONFLICT (id) DO UPDATE SET revision = excluded.revision,
                active_entry_id = excluded.active_entry_id,
                repeat_mode = excluded.repeat_mode, updated_ms = excluded.updated_ms",
            params![revision, active, repeat.as_str(), now],
        )?;
        transaction.execute("DELETE FROM queue_entry WHERE queue_id = 1", [])?;
        for (ordinal, (id, path)) in entries.iter().enumerate() {
            let media = Self::media_id(&transaction, path, now)?;
            transaction.execute(
                "INSERT INTO queue_entry (id, queue_id, media_id, ordinal) VALUES (?1, 1, ?2, ?3)",
                params![
                    i64::try_from(id.0).unwrap_or(i64::MAX),
                    media,
                    ordinal as i64
                ],
            )?;
        }
        Self::prune(&transaction)?;
        transaction.commit()?;
        Ok(revision)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mediaplayer-storage-{}-{name}-{}",
            std::process::id(),
            now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("player.sqlite3")
    }
    fn point(position_ms: i64) -> Stored {
        Stored {
            position_ms,
            duration_ms: 600_000,
            size: 10,
            modified_ms: 5,
        }
    }

    #[test]
    fn fresh_creation_is_versioned_idempotent_and_enforces_foreign_keys() {
        let path = temp("fresh");
        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        drop(store);
        let store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        let error = store.connection.execute(
            "INSERT INTO playlist_entry (playlist_id, media_id, ordinal) VALUES (99, 99, 0)",
            [],
        );
        assert!(error.is_err(), "foreign keys must be enforced");
        let error = store.connection.execute(
            "INSERT INTO playback_progress VALUES (1, 5, 1000, 0, 0, 0)",
            [],
        );
        assert!(error.is_err(), "schema checks reject short durations");
    }

    #[test]
    fn future_schema_and_corrupt_files_are_preserved() {
        let path = temp("future");
        {
            let connection = Connection::open(&path).unwrap();
            connection.pragma_update(None, "user_version", 99).unwrap();
        }
        let before = std::fs::read(&path).unwrap();
        assert!(matches!(
            Store::open(&path),
            Err(StorageError::FutureSchema(99))
        ));
        assert_eq!(std::fs::read(&path).unwrap(), before);
        let corrupt = temp("corrupt");
        let garbage: Vec<u8> = (0..4096u32).map(|n| (n * 7 % 251) as u8).collect();
        std::fs::write(&corrupt, &garbage).unwrap();
        assert!(matches!(Store::open(&corrupt), Err(StorageError::Open(_))));
        assert_eq!(
            std::fs::read(&corrupt).unwrap(),
            garbage,
            "never auto-replaced"
        );
    }

    #[test]
    fn native_paths_round_trip_without_lossy_identity() {
        let mut store = Store::open_in_memory().unwrap();
        let mut paths = vec![PathBuf::from("C:/Media/हिन्दी 空間 😀.mp4")];
        #[cfg(windows)]
        {
            use std::os::windows::ffi::OsStringExt;
            paths.push(PathBuf::from(std::ffi::OsString::from_wide(&[
                b'C' as u16,
                b':' as u16,
                b'/' as u16,
                0xd800,
                b'.' as u16,
                b'm' as u16,
            ])));
        }
        for (index, path) in paths.iter().enumerate() {
            store.record_opened(path, 100 + index as i64).unwrap();
        }
        let recent = store.recent(10).unwrap();
        assert_eq!(recent.len(), paths.len());
        for path in &paths {
            assert!(recent.iter().any(|item| &item.path == path));
            let (platform, key) = native_key(path);
            assert_eq!(native_path(platform, &key).as_ref(), Some(path));
        }
        assert_eq!(
            native_path("unix-or-other", &[1, 2]),
            None.or(native_path("x", &[]))
        );
    }

    #[test]
    fn progress_newer_wins_clears_and_retention_is_bounded() {
        let mut store = Store::open_in_memory().unwrap();
        let film = Path::new("C:/film.mkv");
        store.save_progress(film, point(20_000), 200).unwrap();
        store.save_progress(film, point(10_000), 100).unwrap();
        assert_eq!(
            store.progress(film).unwrap(),
            Some(point(20_000)),
            "older write ignored"
        );
        store.save_progress(film, point(30_000), 200).unwrap();
        assert_eq!(
            store.progress(film).unwrap(),
            Some(point(30_000)),
            "equal time: last wins"
        );
        store.clear_progress(film).unwrap();
        assert_eq!(store.progress(film).unwrap(), None);
        for n in 0..(PROGRESS_LIMIT + 5) {
            store
                .save_progress(&PathBuf::from(format!("C:/v{n}.mkv")), point(20_000), n)
                .unwrap();
        }
        let count: i64 = store
            .connection
            .query_row("SELECT COUNT(*) FROM playback_progress", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, PROGRESS_LIMIT);
        assert_eq!(
            store.progress(Path::new("C:/v0.mkv")).unwrap(),
            None,
            "oldest trimmed"
        );
        for n in 0..(RECENT_LIMIT + 3) {
            store
                .record_opened(&PathBuf::from(format!("C:/r{n}.mp3")), n)
                .unwrap();
        }
        let recent = store.recent(1000).unwrap();
        assert_eq!(recent.len() as i64, RECENT_LIMIT);
        assert_eq!(
            recent[0].path,
            PathBuf::from(format!("C:/r{}.mp3", RECENT_LIMIT + 2))
        );
    }

    #[test]
    fn clearing_history_keeps_playlists_and_queue() {
        let mut store = Store::open_in_memory().unwrap();
        let a = PathBuf::from("C:/a.mkv");
        let b = PathBuf::from("C:/b.mkv");
        store.record_opened(&a, 1).unwrap();
        store.save_progress(&a, point(20_000), 1).unwrap();
        store.record_opened(&b, 2).unwrap();
        store
            .save_playlist("Mine", &[(a.clone(), "A".into())], None, 3)
            .unwrap();
        store
            .save_queue(
                &[(EntryId(1), b.clone())],
                Some(EntryId(1)),
                Repeat::Off,
                None,
                3,
            )
            .unwrap();
        store
            .record_opened(Path::new("C:/only-history.mp4"), 4)
            .unwrap();
        store.record_opened(&a, 5).unwrap();
        let recent = store.recent(10).unwrap();
        assert_eq!(
            recent[0].progress.map(|(position, _)| position),
            Some(20_000)
        );
        assert_eq!(recent[1].progress, None);
        store.clear_history().unwrap();
        assert!(store.recent(10).unwrap().is_empty());
        assert_eq!(store.progress(&a).unwrap(), None);
        assert_eq!(store.playlists().unwrap()[0].entries, 1);
        assert_eq!(
            store.queue().unwrap().unwrap().entries,
            vec![(EntryId(1), b)]
        );
        let media: i64 = store
            .connection
            .query_row("SELECT COUNT(*) FROM media", [], |r| r.get(0))
            .unwrap();
        assert_eq!(media, 2, "history-only media pruned; referenced media kept");
    }

    #[test]
    fn version_1_data_survives_the_upgrade() {
        let path = temp("upgrade");
        {
            let connection = Connection::open(&path).unwrap();
            connection.execute_batch(MIGRATIONS[0]).unwrap();
            connection.pragma_update(None, "user_version", 1).unwrap();
            let mut store = Store { connection };
            let transaction = store.connection.transaction().unwrap();
            let media = Store::media_id(&transaction, Path::new("C:/a.mkv"), 1).unwrap();
            transaction
                .execute("INSERT INTO recent_play VALUES (?1, 5)", [media])
                .unwrap();
            transaction.commit().unwrap();
        }
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.schema_version().unwrap(), SCHEMA_VERSION);
        assert_eq!(store.recent(10).unwrap()[0].path, Path::new("C:/a.mkv"));
        store.add_bookmark(Path::new("C:/a.mkv"), 1, 6).unwrap();
        assert_eq!(store.bookmarks(Path::new("C:/a.mkv")).unwrap().len(), 1);
    }

    #[test]
    fn bookmarks_are_ordered_named_limited_and_kept_when_history_is_cleared() {
        let mut store = Store::open_in_memory().unwrap();
        let (a, b) = (Path::new("C:/a.mkv"), Path::new("C:/b.mkv"));
        for position in [9000, 3000, 9000] {
            store.add_bookmark(a, position, 1).unwrap();
        }
        let names = |store: &Store| -> Vec<(i64, String)> {
            let list = store.bookmarks(a).unwrap();
            list.into_iter().map(|b| (b.position_ms, b.name)).collect()
        };
        assert_eq!(
            names(&store),
            [(3000, "Bookmark 2".into()), (9000, "Bookmark 1".into())]
        );
        let id = store.bookmarks(a).unwrap()[0].id;
        store.rename_bookmark(id, "  Göl  ").unwrap();
        assert!(matches!(
            store.rename_bookmark(id, "  "),
            Err(StorageError::InvalidBookmark)
        ));
        store.clear_history().unwrap();
        assert_eq!(names(&store)[0], (3000, "Göl".into()));
        assert!(store.bookmarks(b).unwrap().is_empty());
        for bookmark in store.bookmarks(a).unwrap() {
            store.delete_bookmark(bookmark.id).unwrap();
        }
        let media: i64 = store
            .connection
            .query_row("SELECT COUNT(*) FROM media", [], |r| r.get(0))
            .unwrap();
        assert_eq!(media, 0, "a file without bookmarks is forgotten");
        for position in 0..BOOKMARK_LIMIT {
            store.add_bookmark(b, position, 1).unwrap();
        }
        assert!(matches!(
            store.add_bookmark(b, BOOKMARK_LIMIT, 1),
            Err(StorageError::TooManyBookmarks)
        ));
    }

    #[test]
    fn playlists_keep_duplicates_order_and_detect_conflicts() {
        let mut store = Store::open_in_memory().unwrap();
        let entries = vec![
            (PathBuf::from("C:/x.mp3"), "X".to_string()),
            (PathBuf::from("C:/y.mp3"), "Y".to_string()),
            (PathBuf::from("C:/x.mp3"), "X again".to_string()),
        ];
        let (id, revision) = store
            .save_playlist(" Road trip ", &entries, None, 1)
            .unwrap();
        assert_eq!(revision, 1);
        let loaded = store.playlist(id).unwrap();
        assert_eq!(loaded.name, "Road trip");
        assert_eq!(loaded.entries, entries);
        let reordered = vec![entries[2].clone(), entries[0].clone()];
        let (_, revision) = store
            .save_playlist("Road trip", &reordered, Some((id, 1)), 2)
            .unwrap();
        assert_eq!(revision, 2);
        // Another process still holding revision 1 must not overwrite revision 2.
        assert!(matches!(
            store.save_playlist("Stale", &entries, Some((id, 1)), 3),
            Err(StorageError::Conflict { current: 2 })
        ));
        assert_eq!(store.playlist(id).unwrap().entries, reordered);
        assert!(matches!(
            store.save_playlist("   ", &entries, None, 4),
            Err(StorageError::InvalidName)
        ));
        store.delete_playlist(id).unwrap();
        assert!(matches!(store.playlist(id), Err(StorageError::NotFound)));
        assert!(matches!(
            store.delete_playlist(id),
            Err(StorageError::NotFound)
        ));
        assert!(matches!(
            store.save_playlist("Gone", &entries, Some((id, 2)), 5),
            Err(StorageError::NotFound)
        ));
    }

    #[test]
    fn queue_draft_round_trips_validates_active_and_detects_conflicts() {
        let path = temp("queue");
        let mut store = Store::open(&path).unwrap();
        assert_eq!(store.queue().unwrap(), None);
        let entries = vec![
            (EntryId(3), PathBuf::from("C:/a.mp4")),
            (EntryId(7), PathBuf::from("C:/a.mp4")),
        ];
        let revision = store
            .save_queue(&entries, Some(EntryId(7)), Repeat::All, None, 1)
            .unwrap();
        assert_eq!(revision, 1);
        drop(store);
        let mut store = Store::open(&path).unwrap();
        let loaded = store.queue().unwrap().unwrap();
        assert_eq!(loaded.entries, entries);
        assert_eq!(loaded.active, Some(EntryId(7)));
        assert_eq!(loaded.repeat, Repeat::All);
        assert!(matches!(
            store.save_queue(&entries, None, Repeat::Off, None, 2),
            Err(StorageError::Conflict { current: 1 })
        ));
        let revision = store
            .save_queue(&entries[..1], Some(EntryId(7)), Repeat::Off, Some(1), 2)
            .unwrap();
        assert_eq!(revision, 2);
        assert_eq!(
            store.queue().unwrap().unwrap().active,
            None,
            "stale active dropped"
        );
    }

    #[test]
    fn read_only_storage_reports_errors_without_panicking() {
        let path = temp("readonly");
        Store::open(&path).unwrap();
        let mut permissions = std::fs::metadata(&path).unwrap().permissions();
        permissions.set_readonly(true);
        std::fs::set_permissions(&path, permissions.clone()).unwrap();
        let result = Store::open(&path).and_then(|mut store| {
            store.record_opened(Path::new("C:/a.mp4"), 1)?;
            Ok(())
        });
        assert!(result.is_err());
        #[allow(clippy::permissions_set_readonly_false)]
        permissions.set_readonly(false);
        std::fs::set_permissions(&path, permissions).unwrap();
    }
}
