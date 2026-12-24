//! Storage worker: the single owner of the SQLite store and the preferences file. The UI sends
//! bounded, typed requests and polls typed replies; no database work, file metadata reads or
//! preference writes happen while painting. Queue, preference and progress saves coalesce so
//! only the newest state is written.
use crate::playlist::{self, Import, ImportError};
use crate::preferences::{self, Loaded, Preferences, PreferencesError};
use crate::queue::{EntryId, Repeat};
use crate::resume::Stored;
use crate::storage::{
    self, Bookmark, PlaylistSummary, QueueSnapshot, Recent, SavedPlaylist, Store,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::thread::JoinHandle;
use std::time::UNIX_EPOCH;

pub const REQUEST_CAPACITY: usize = 256;
pub const REPLY_CAPACITY: usize = 256;
pub const RECENT_SHOWN: i64 = 10;

/// Where state lives. `None` paths keep that part in memory only.
#[derive(Clone, Debug, Default)]
pub struct Locations {
    pub database: Option<PathBuf>,
    pub preferences: Option<PathBuf>,
}
impl Locations {
    /// Folder for cover pictures found online.
    pub fn artwork(&self) -> Option<PathBuf> {
        Some(self.database.as_deref()?.with_file_name("Artwork"))
    }
    /// Folder for the engine's compiled drawing programs. It can be deleted at any time.
    pub fn shaders(&self) -> Option<PathBuf> {
        Some(self.database.as_deref()?.with_file_name("Shaders"))
    }
    /// Folder for subtitles found online.
    pub fn subtitles(&self) -> Option<PathBuf> {
        Some(self.database.as_deref()?.with_file_name("Subtitles"))
    }
}

#[derive(Clone, Debug)]
pub enum Progress {
    Save { position_ms: i64, duration_ms: i64 },
    Clear,
}

#[derive(Clone, Debug, PartialEq)]
pub enum BookmarkChange {
    /// Only read the list.
    None,
    Add {
        position_ms: i64,
    },
    Rename {
        id: i64,
        name: String,
    },
    Delete(i64),
}

#[derive(Debug)]
pub enum Request {
    SavePreferences(Box<Preferences>),
    Opened(PathBuf),
    Progress(PathBuf, Progress),
    /// Look up a resume point whose recorded size/mtime still match the file.
    Prepare {
        token: u64,
        path: PathBuf,
    },
    /// Send the recent files again, with the progress saved since.
    Recent,
    ClearHistory,
    SaveQueue {
        entries: Vec<(EntryId, PathBuf)>,
        active: Option<EntryId>,
        repeat: Repeat,
    },
    /// Adopt the stored queue revision after the user chose to keep this window's draft.
    ReloadQueue,
    LoadPlaylist(i64),
    SavePlaylist {
        name: String,
        entries: Vec<(PathBuf, String)>,
        existing: Option<(i64, i64)>,
    },
    DeletePlaylist(i64),
    /// Change one file's bookmarks; every change answers with the resulting list.
    Bookmarks(PathBuf, BookmarkChange),
    Import(PathBuf),
    Export {
        path: PathBuf,
        entries: Vec<(PathBuf, String)>,
    },
    Shutdown,
}

#[derive(Debug)]
pub enum Reply {
    Started {
        preferences: Box<Loaded>,
        queue: Option<QueueSnapshot>,
        recent: Vec<Recent>,
        playlists: Vec<PlaylistSummary>,
        /// Storage problems found at startup, already phrased for people.
        warnings: Vec<String>,
        /// Preferences cannot be written (unsupported schema).
        preferences_locked: bool,
    },
    Prepared {
        token: u64,
        start: Option<Stored>,
    },
    Recent(Vec<Recent>),
    Playlists(Vec<PlaylistSummary>),
    Playlist(SavedPlaylist),
    PlaylistSaved {
        id: i64,
        revision: i64,
        name: String,
    },
    PlaylistConflict,
    /// The file's bookmarks after this change was saved.
    Bookmarks(PathBuf, Vec<Bookmark>, BookmarkChange),
    QueueConflict(Option<QueueSnapshot>),
    Imported {
        path: PathBuf,
        import: Import,
    },
    Exported(PathBuf),
    Failure(String),
    Notice(String),
}

pub struct Persistence {
    requests: SyncSender<Request>,
    replies: Receiver<Reply>,
    thread: Option<JoinHandle<()>>,
}

impl Persistence {
    pub fn start(
        locations: Locations,
        notify: impl Fn() + Send + 'static,
    ) -> std::io::Result<Self> {
        let (requests, inbox) = mpsc::sync_channel(REQUEST_CAPACITY);
        let (outbox, replies) = mpsc::sync_channel(REPLY_CAPACITY);
        let thread = std::thread::Builder::new()
            .name("storage".into())
            .spawn(move || Worker::new(locations, outbox, notify).run(inbox))?;
        Ok(Self {
            requests,
            replies,
            thread: Some(thread),
        })
    }

    /// Non-blocking send. Returns false when the worker is busy or gone; callers keep
    /// coalescable state and retry rather than block painting.
    pub fn send(&self, request: Request) -> bool {
        match self.requests.try_send(request) {
            Ok(()) => true,
            Err(TrySendError::Full(_)) => {
                tracing::warn!("storage_request_queue_full");
                false
            }
            Err(TrySendError::Disconnected(_)) => false,
        }
    }

    pub fn try_reply(&self) -> Option<Reply> {
        self.replies.try_recv().ok()
    }
}

impl Drop for Persistence {
    /// Orderly close: queued saves are written before the thread exits. Called from the
    /// application's drop, never while painting.
    fn drop(&mut self) {
        // A full queue still drains; block briefly for the final shutdown marker.
        let _ = self.requests.send(Request::Shutdown);
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            tracing::warn!("storage_worker_panicked");
        }
    }
}

/// File identity used for resume validation.
pub fn identity(path: &Path) -> Option<(u64, i64)> {
    let metadata = std::fs::metadata(path).ok()?;
    if !metadata.is_file() {
        return None;
    }
    let modified = metadata
        .modified()
        .ok()?
        .duration_since(UNIX_EPOCH)
        .ok()?
        .as_millis();
    Some((metadata.len(), i64::try_from(modified).ok()?))
}

struct Worker<N: Fn()> {
    store: Option<Store>,
    artwork: Option<PathBuf>,
    subtitles: Option<PathBuf>,
    preferences_path: Option<PathBuf>,
    preferences_base: Preferences,
    preferences_locked: bool,
    queue_revision: Option<i64>,
    queue_conflict: bool,
    out: Out<N>,
    warnings: Vec<String>,
}

struct Out<N: Fn()> {
    outbox: SyncSender<Reply>,
    notify: N,
}

impl<N: Fn()> Out<N> {
    fn reply(&self, reply: Reply) {
        // Replies are informational; if the UI is not draining, drop rather than block.
        if self.outbox.try_send(reply).is_ok() {
            (self.notify)();
        }
    }

    fn fail(&self, error: &dyn std::fmt::Display, category: &'static str) {
        tracing::warn!(category, "storage_request_failed");
        self.reply(Reply::Failure(error.to_string()));
    }
}

impl<N: Fn()> Worker<N> {
    fn new(locations: Locations, outbox: SyncSender<Reply>, notify: N) -> Self {
        let mut warnings = Vec::new();
        let store = match &locations.database {
            Some(path) => match Store::open(path) {
                Ok(store) => Some(store),
                Err(error) => {
                    tracing::warn!(category = error.category(), "storage_unavailable");
                    warnings.push(error.to_string());
                    Store::open_in_memory().ok()
                }
            },
            None => Store::open_in_memory().ok(),
        };
        Self {
            store,
            artwork: locations.artwork(),
            subtitles: locations.subtitles(),
            preferences_path: locations.preferences,
            preferences_base: Preferences::default(),
            preferences_locked: false,
            queue_revision: None,
            queue_conflict: false,
            out: Out { outbox, notify },
            warnings,
        }
    }

    fn run(mut self, inbox: Receiver<Request>) {
        self.startup();
        loop {
            let Ok(first) = inbox.recv() else {
                return;
            };
            let mut batch = vec![first];
            // Bounded by the channel capacity: drain what is already queued, then coalesce.
            while let Ok(request) = inbox.try_recv() {
                batch.push(request);
            }
            let shutdown = batch.iter().any(|r| matches!(r, Request::Shutdown));
            for request in coalesce(batch) {
                self.handle(request);
            }
            if shutdown {
                return;
            }
        }
    }

    fn startup(&mut self) {
        let mut preferences = Loaded::default();
        if let Some(path) = &self.preferences_path {
            match preferences::load(path) {
                Ok(loaded) => {
                    if !loaded.rejected.is_empty() {
                        tracing::warn!(
                            count = loaded.rejected.len(),
                            "preferences_values_rejected"
                        );
                        self.warnings.push(
                            "Some settings were not valid and use their defaults.".to_string(),
                        );
                    }
                    preferences = loaded;
                }
                Err(error) => {
                    tracing::warn!(category = error.category(), "preferences_unavailable");
                    self.preferences_locked = matches!(error, PreferencesError::FutureSchema(_));
                    self.warnings.push(error.to_string());
                }
            }
        }
        self.preferences_base = preferences.preferences.clone();
        let (queue, recent, playlists) = match &self.store {
            Some(store) => {
                let queue = store.queue().unwrap_or_else(|error| {
                    tracing::warn!(category = error.category(), "queue_restore_failed");
                    None
                });
                (
                    queue,
                    store.recent(RECENT_SHOWN).unwrap_or_default(),
                    store.playlists().unwrap_or_default(),
                )
            }
            None => (None, Vec::new(), Vec::new()),
        };
        self.queue_revision = queue.as_ref().map(|q| q.revision);
        self.out.reply(Reply::Started {
            preferences: Box::new(preferences),
            queue,
            recent,
            playlists,
            warnings: std::mem::take(&mut self.warnings),
            preferences_locked: self.preferences_locked,
        });
    }

    fn handle(&mut self, request: Request) {
        let now = storage::now_ms();
        match request {
            Request::Shutdown => {}
            Request::SavePreferences(current) => {
                let Some(path) = self.preferences_path.clone() else {
                    return;
                };
                if self.preferences_locked {
                    return;
                }
                match preferences::save(&path, &self.preferences_base, &current, now) {
                    Ok(written) => self.preferences_base = written,
                    Err(error) => {
                        self.preferences_locked =
                            matches!(error, PreferencesError::FutureSchema(_));
                        self.out.fail(&error, error.category());
                    }
                }
            }
            Request::Opened(path) => {
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                match store
                    .record_opened(&path, now)
                    .and_then(|()| store.recent(RECENT_SHOWN))
                {
                    Ok(recent) => self.out.reply(Reply::Recent(recent)),
                    Err(error) => self.out.fail(&error, error.category()),
                }
            }
            Request::Recent => {
                let recent = self.store.as_ref().map(|s| s.recent(RECENT_SHOWN));
                if let Some(Ok(recent)) = recent {
                    self.out.reply(Reply::Recent(recent));
                }
            }
            Request::Progress(path, progress) => {
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                let result = match progress {
                    Progress::Clear => store.clear_progress(&path),
                    Progress::Save {
                        position_ms,
                        duration_ms,
                    } => match identity(&path) {
                        Some((size, modified_ms)) => store.save_progress(
                            &path,
                            Stored {
                                position_ms,
                                duration_ms,
                                size,
                                modified_ms,
                            },
                            now,
                        ),
                        None => Ok(()),
                    },
                };
                if let Err(error) = result {
                    self.out.fail(&error, error.category());
                }
            }
            Request::Prepare { token, path } => {
                let start = self.store.as_ref().and_then(|store| {
                    let stored = store.progress(&path).ok().flatten()?;
                    let (size, modified_ms) = identity(&path)?;
                    (stored.size == size && stored.modified_ms == modified_ms).then_some(stored)
                });
                self.out.reply(Reply::Prepared { token, start });
            }
            Request::ClearHistory => {
                // Pictures tell which albums were played.
                if let Some(folder) = &self.artwork
                    && crate::artwork::clear(folder).is_err()
                {
                    tracing::warn!("artwork_clear_failed");
                }
                if let Some(folder) = &self.subtitles
                    && crate::found_subtitles::clear(folder).is_err()
                {
                    tracing::warn!("subtitles_clear_failed");
                }
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                match store.clear_history() {
                    Ok(()) => self.out.reply(Reply::Recent(Vec::new())),
                    Err(error) => self.out.fail(&error, error.category()),
                }
            }
            Request::SaveQueue {
                entries,
                active,
                repeat,
            } => {
                if self.queue_conflict {
                    return;
                }
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                match store.save_queue(&entries, active, repeat, self.queue_revision, now) {
                    Ok(revision) => self.queue_revision = Some(revision),
                    Err(storage::StorageError::Conflict { .. }) => {
                        // Another window saved its queue: keep this draft, stop writing, ask.
                        self.queue_conflict = true;
                        tracing::warn!("queue_save_conflict");
                        let latest = store.queue().ok().flatten();
                        self.out.reply(Reply::QueueConflict(latest));
                    }
                    Err(error) => self.out.fail(&error, error.category()),
                }
            }
            Request::ReloadQueue => {
                if let Some(store) = self.store.as_ref() {
                    self.queue_revision = store.queue().ok().flatten().map(|q| q.revision);
                }
                self.queue_conflict = false;
            }
            Request::LoadPlaylist(id) => {
                let Some(store) = self.store.as_ref() else {
                    return;
                };
                match store.playlist(id) {
                    Ok(playlist) => {
                        self.out.reply(Reply::Playlist(playlist));
                        // Another window may have changed it: refresh names and entry counts.
                        if let Ok(list) = store.playlists() {
                            self.out.reply(Reply::Playlists(list));
                        }
                    }
                    Err(error) => self.out.fail(&error, error.category()),
                }
            }
            Request::SavePlaylist {
                name,
                entries,
                existing,
            } => {
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                match store.save_playlist(&name, &entries, existing, now) {
                    Ok((id, revision)) => {
                        self.out.reply(Reply::PlaylistSaved {
                            id,
                            revision,
                            name: name.trim().to_string(),
                        });
                        if let Ok(list) = store.playlists() {
                            self.out.reply(Reply::Playlists(list));
                        }
                    }
                    Err(storage::StorageError::Conflict { .. }) => {
                        self.out.reply(Reply::PlaylistConflict)
                    }
                    Err(error) => self.out.fail(&error, error.category()),
                }
            }
            Request::DeletePlaylist(id) => {
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                match store.delete_playlist(id).and_then(|()| store.playlists()) {
                    Ok(list) => self.out.reply(Reply::Playlists(list)),
                    Err(error) => self.out.fail(&error, error.category()),
                }
            }
            Request::Bookmarks(path, change) => {
                let Some(store) = self.store.as_mut() else {
                    return;
                };
                let result = match &change {
                    BookmarkChange::None => Ok(()),
                    BookmarkChange::Add { position_ms } => {
                        store.add_bookmark(&path, *position_ms, now)
                    }
                    BookmarkChange::Rename { id, name } => store.rename_bookmark(*id, name),
                    BookmarkChange::Delete(id) => store.delete_bookmark(*id),
                };
                match result.and_then(|()| store.bookmarks(&path)) {
                    Ok(list) => self.out.reply(Reply::Bookmarks(path, list, change)),
                    Err(error) => self.out.fail(&error, error.category()),
                }
            }
            Request::Import(path) => match read_playlist(&path) {
                Ok(import) => self.out.reply(Reply::Imported { path, import }),
                Err(message) => self.out.reply(Reply::Failure(message)),
            },
            Request::Export { path, entries } => {
                let base = path.parent().unwrap_or(Path::new("")).to_path_buf();
                let result = playlist::export(&entries, &base)
                    .map_err(|error| match error {
                        playlist::ExportError::NotRepresentable(index) => crate::tr!(
                            "Item {} has a name that cannot be written to a playlist file. Nothing was exported.",
                            index + 1
                        ),
                        playlist::ExportError::TooLarge =>
                            "This playlist is too large to export. Remove some items and try again.".into(),
                    })
                    .and_then(|text| {
                        write_atomic(&path, text.as_bytes())
                            .map_err(|_| "The playlist file could not be saved.".to_string())
                    });
                match result {
                    Ok(()) => self.out.reply(Reply::Exported(path)),
                    Err(message) => self.out.reply(Reply::Failure(message)),
                }
            }
        }
    }
}

/// Keep only the newest queue/preferences save and the newest progress per path; everything
/// else (lifecycle and user actions) is preserved in order.
fn coalesce(batch: Vec<Request>) -> Vec<Request> {
    let last_queue = batch
        .iter()
        .rposition(|r| matches!(r, Request::SaveQueue { .. }));
    let last_preferences = batch
        .iter()
        .rposition(|r| matches!(r, Request::SavePreferences(_)));
    let mut last_progress: HashMap<PathBuf, usize> = HashMap::new();
    for (index, request) in batch.iter().enumerate() {
        if let Request::Progress(path, _) = request {
            last_progress.insert(path.clone(), index);
        }
    }
    batch
        .into_iter()
        .enumerate()
        .filter(|(index, request)| match request {
            Request::SaveQueue { .. } => Some(*index) == last_queue,
            Request::SavePreferences(_) => Some(*index) == last_preferences,
            Request::Progress(path, _) => last_progress.get(path) == Some(index),
            _ => true,
        })
        .map(|(_, request)| request)
        .collect()
}

fn read_playlist(path: &Path) -> Result<Import, String> {
    use std::io::Read;

    let too_large = "This playlist is larger than 2 MB and was not imported.";
    let file = std::fs::File::open(path)
        .map_err(|_| "The playlist file could not be opened.".to_string())?;
    let mut bytes = Vec::new();
    file.take(playlist::MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "The playlist file could not be read.".to_string())?;
    let base = path.parent().unwrap_or(Path::new(""));
    playlist::parse(&bytes, base).map_err(|error| match error {
        ImportError::TooLarge => too_large.into(),
        ImportError::NotUtf8 => "This playlist is not UTF-8 text and was not imported.".into(),
    })
}

fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".tmp-{}", std::process::id()));
    let temp = path.with_file_name(name);
    let result = (|| {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        drop(file);
        std::fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temp);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    fn wait(persistence: &Persistence, accept: impl Fn(&Reply) -> bool) -> Reply {
        let deadline = Instant::now() + Duration::from_secs(10);
        while Instant::now() < deadline {
            if let Some(reply) = persistence.try_reply() {
                if accept(&reply) {
                    return reply;
                }
            } else {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        panic!("no matching reply");
    }

    fn temp_dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mediaplayer-persist-{}-{name}-{}",
            std::process::id(),
            storage::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn coalescing_keeps_latest_saves_and_all_lifecycle_requests() {
        let p = |s: &str| PathBuf::from(s);
        let queue = |n: u64| Request::SaveQueue {
            entries: vec![(EntryId(n), p("a"))],
            active: None,
            repeat: Repeat::Off,
        };
        let batch = vec![
            queue(1),
            Request::Opened(p("a")),
            Request::Progress(p("a"), Progress::Clear),
            queue(2),
            Request::Progress(p("b"), Progress::Clear),
            Request::Progress(
                p("a"),
                Progress::Save {
                    position_ms: 1,
                    duration_ms: 2,
                },
            ),
            Request::ClearHistory,
        ];
        let kept = coalesce(batch);
        assert_eq!(kept.len(), 5);
        assert!(matches!(&kept[0], Request::Opened(_)));
        assert!(
            matches!(&kept[1], Request::SaveQueue { entries, .. } if entries[0].0 == EntryId(2))
        );
        assert!(matches!(
            &kept[3],
            Request::Progress(_, Progress::Save { .. })
        ));
        assert!(matches!(&kept[4], Request::ClearHistory));
    }

    #[test]
    fn worker_restores_saves_and_validates_resume_identity() {
        let dir = temp_dir("worker");
        let media = dir.join("film.mkv");
        std::fs::write(&media, b"0123456789").unwrap();
        let locations = Locations {
            database: Some(dir.join("player.sqlite3")),
            preferences: Some(dir.join("settings.toml")),
        };
        {
            let persistence = Persistence::start(locations.clone(), || {}).unwrap();
            assert!(matches!(
                wait(&persistence, |r| matches!(r, Reply::Started { .. })),
                Reply::Started { queue: None, .. }
            ));
            let mut preferences = Preferences::default();
            preferences.transport.volume = 33.0;
            assert!(persistence.send(Request::SavePreferences(Box::new(preferences))));
            assert!(persistence.send(Request::Opened(media.clone())));
            assert!(persistence.send(Request::Progress(
                media.clone(),
                Progress::Save {
                    position_ms: 50_000,
                    duration_ms: 600_000
                }
            )));
            assert!(persistence.send(Request::SaveQueue {
                entries: vec![(EntryId(4), media.clone())],
                active: Some(EntryId(4)),
                repeat: Repeat::One,
            }));
            assert!(persistence.send(Request::Prepare {
                token: 9,
                path: media.clone()
            }));
            match wait(&persistence, |r| matches!(r, Reply::Prepared { .. })) {
                Reply::Prepared { token, start } => {
                    assert_eq!(token, 9);
                    assert_eq!(start.map(|s| s.position_ms), Some(50_000));
                }
                _ => unreachable!(),
            }
        }
        // A changed file never resumes.
        std::fs::write(&media, b"changed content that is longer").unwrap();
        let persistence = Persistence::start(locations, || {}).unwrap();
        match wait(&persistence, |r| matches!(r, Reply::Started { .. })) {
            Reply::Started {
                preferences,
                queue,
                recent,
                warnings,
                ..
            } => {
                assert_eq!(preferences.preferences.transport.volume, 33.0);
                let queue = queue.unwrap();
                assert_eq!(queue.entries, vec![(EntryId(4), media.clone())]);
                assert_eq!(queue.repeat, Repeat::One);
                assert_eq!(recent.len(), 1);
                assert!(warnings.is_empty());
            }
            _ => unreachable!(),
        }
        persistence.send(Request::Prepare {
            token: 1,
            path: media.clone(),
        });
        assert!(matches!(
            wait(&persistence, |r| matches!(r, Reply::Prepared { .. })),
            Reply::Prepared { start: None, .. }
        ));
    }

    #[test]
    fn second_window_queue_conflict_is_reported_not_overwritten() {
        let dir = temp_dir("conflict");
        let locations = Locations {
            database: Some(dir.join("player.sqlite3")),
            preferences: None,
        };
        let first = Persistence::start(locations.clone(), || {}).unwrap();
        wait(&first, |r| matches!(r, Reply::Started { .. }));
        let second = Persistence::start(locations, || {}).unwrap();
        wait(&second, |r| matches!(r, Reply::Started { .. }));
        let save = |n: u64| Request::SaveQueue {
            entries: vec![(EntryId(n), PathBuf::from(format!("C:/{n}.mp4")))],
            active: None,
            repeat: Repeat::Off,
        };
        first.send(save(1));
        // Barrier: requests are handled in order, so this reply means the save is written.
        first.send(Request::Prepare {
            token: 0,
            path: PathBuf::from("C:/1.mp4"),
        });
        wait(&first, |r| matches!(r, Reply::Prepared { .. }));
        second.send(save(2));
        assert!(matches!(
            wait(&second, |r| matches!(r, Reply::QueueConflict(_))),
            Reply::QueueConflict(Some(QueueSnapshot { ref entries, .. })) if entries[0].0 == EntryId(1)
        ));
    }

    #[test]
    fn import_and_export_report_people_facing_failures() {
        let dir = temp_dir("io");
        let persistence = Persistence::start(Locations::default(), || {}).unwrap();
        wait(&persistence, |r| matches!(r, Reply::Started { .. }));
        let list = dir.join("list.m3u8");
        persistence.send(Request::Export {
            path: list.clone(),
            entries: vec![(dir.join("a.mp3"), "A".into())],
        });
        wait(&persistence, |r| matches!(r, Reply::Exported(_)));
        persistence.send(Request::Import(list));
        match wait(&persistence, |r| matches!(r, Reply::Imported { .. })) {
            Reply::Imported { import, .. } => assert_eq!(import.entries, vec![dir.join("a.mp3")]),
            _ => unreachable!(),
        }
        persistence.send(Request::Import(dir.join("missing.m3u")));
        assert!(matches!(
            wait(&persistence, |r| matches!(r, Reply::Failure(_))),
            Reply::Failure(_)
        ));
    }
}
