//! M4 queue, history, resume and persisted-settings integration for the application shell.
//! All storage work goes through the bounded storage worker; this file only decides.
use super::*;
use media_player::controller::Generation;
use media_player::engine::OpenRequest;
use media_player::persistence::{self, Progress, Reply, Request};
use media_player::preferences::{Decoding, Preferences};
use media_player::queue::{Advance, EntryId, Removal, Repeat, SortBy};
use media_player::resume::{self, Decision, Sample, Stored};
use media_player::storage::{PlaylistSummary, QueueSnapshot, Recent};
use media_player::tracks;

/// Preference saves are throttled; the final state is always flushed on close.
const PREFERENCE_SAVE_INTERVAL: Duration = Duration::from_millis(750);
/// A resume lookup that takes longer than this opens from the start instead of waiting.
const PREPARE_TIMEOUT: Duration = Duration::from_millis(1500);
/// How long an open is tried again while the engine thread is busy.
const OPEN_PATIENCE: Duration = Duration::from_secs(1);
/// Lookup token of the file named at launch, sent before the window exists. Opens count from one.
pub(super) const EARLY_LOOKUP: u64 = 0;
/// Shown both as a notice and beside the Settings button that caused it.
pub(super) const HISTORY_CLEARED: &str = "History cleared.";

/// An open waiting for its resume lookup.
pub(super) struct Preparing {
    token: u64,
    entry: EntryId,
    path: PathBuf,
    subtitles: Vec<PathBuf>,
    paused: bool,
    since: Instant,
}

/// Everything M4 adds to the application state.
#[derive(Default)]
pub(super) struct Library {
    pub persistence: Option<persistence::Persistence>,
    pub started: bool,
    pub queue: media_player::queue::Queue,
    /// The engine generation that owns the active entry.
    pub playing: Option<(Generation, EntryId)>,
    /// Generation whose load, end or failure has been handled.
    pub loaded: Option<Generation>,
    pub finished: Option<Generation>,
    pub preparing: Option<Preparing>,
    /// An open the engine could not take yet, and when it was first tried.
    pub launching: Option<(Preparing, Option<Stored>, Instant)>,
    /// The file named at launch and, once it has arrived, the answer to its early lookup.
    /// Only the first open may use it: a later one needs the place saved since.
    pub early: Option<(PathBuf, Option<Option<Stored>>)>,
    /// Arguments of `open_active` asked for while the engine was still starting.
    pub waiting: Option<(Vec<PathBuf>, bool, bool)>,
    pub token: u64,
    pub queue_dirty: bool,
    pub queue_open: bool,
    /// The queue panel shows the saved playlists instead of the queue.
    pub playlists_open: bool,
    /// Text in the queue's search box; empty shows everything.
    pub search: String,
    pub focus_search: bool,
    /// Search results: the text and queue revision they belong to, and matching positions.
    pub matches: Option<(String, u64, Vec<usize>)>,
    pub history_enabled: bool,
    pub resume_video: bool,
    pub log_level: media_player::preferences::LogLevel,
    pub sent_preferences: Option<Preferences>,
    pub last_preference_save: Option<Instant>,
    pub last_capture: Option<Instant>,
    pub was_paused: bool,
    pub recent: Vec<Recent>,
    pub playlists: Vec<PlaylistSummary>,
    /// Saved playlist the queue was loaded from: (id, revision, name).
    pub source: Option<(i64, i64, String)>,
    pub playlist_name: String,
    pub resumed: Option<(Generation, f64, Instant)>,
    pub resume_shown: Option<Generation>,
    pub queue_conflict: Option<Option<QueueSnapshot>>,
    pub playlist_conflict: bool,
    pub storage_warning: Option<String>,
    /// A problem with saved data found at startup. Opening a file must not hide it.
    pub startup_warning: Option<String>,
    /// CLI --software forces software decoding regardless of the saved preference.
    pub forced_software: bool,
    /// Playlist import that should start playing when it arrives.
    pub play_import: bool,
    /// A destructive or overwriting action waiting for the person's confirmation.
    pub confirm: Option<Confirm>,
}

/// Actions that ask first because they cannot be undone.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum Confirm {
    DeletePlaylist {
        id: i64,
        name: String,
    },
    /// Saving would overwrite a different saved playlist with the same name.
    ReplacePlaylist {
        id: i64,
        revision: i64,
        name: String,
    },
    ClearHistory,
}

/// `name`, or `name (2)`, `name (3)`… — the first that no saved playlist uses (ignoring case).
pub(super) fn unique_playlist_name(name: &str, playlists: &[PlaylistSummary]) -> String {
    let taken = |candidate: &str| {
        playlists
            .iter()
            .any(|p| p.name.trim().to_lowercase() == candidate.to_lowercase())
    };
    let name = name.trim();
    if !taken(name) {
        return name.to_string();
    }
    (2..)
        .map(|n| format!("{name} ({n})"))
        .find(|candidate| !taken(candidate))
        .expect("an unused suffix exists")
}

impl FoundationApp {
    // ---------------------------------------------------------------- storage replies

    pub(super) fn storage_tick(&mut self, ctx: &egui::Context) {
        let Some(storage) = &self.library.persistence else {
            return;
        };
        let mut replies = Vec::new();
        while let Some(reply) = storage.try_reply() {
            replies.push(reply);
        }
        for reply in replies {
            self.storage_reply(reply, ctx);
        }
        if let Some(preparing) = &self.library.preparing
            && preparing.since.elapsed() >= PREPARE_TIMEOUT
            && let Some(preparing) = self.library.preparing.take()
        {
            tracing::warn!("resume_lookup_timeout");
            self.launch(preparing, None);
        }
        if self.library.preparing.is_some() {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
        // Storage messages wait until any playback message is dismissed; neither is lost.
        if self.warning.is_none()
            && let Some(message) = self.library.storage_warning.take()
        {
            self.warning = Some(message);
        }
    }

    fn storage_reply(&mut self, reply: Reply, ctx: &egui::Context) {
        match reply {
            Reply::Started {
                preferences,
                queue,
                recent,
                playlists,
                warnings,
                preferences_locked: _,
            } => {
                self.library.started = true;
                self.adopt_preferences(&preferences.preferences);
                self.library.recent = recent;
                self.library.playlists = playlists;
                if let Some(warning) = warnings.into_iter().next() {
                    self.library.startup_warning = Some(warning.clone());
                    self.library.storage_warning = Some(warning);
                }
                if self.startup.is_none()
                    && self.library.queue.is_empty()
                    && let Some(snapshot) = queue
                {
                    // Restore stopped: never autoplay on launch without a file or action.
                    self.library
                        .queue
                        .restore(snapshot.entries, snapshot.active, snapshot.repeat);
                }
            }
            Reply::Prepared {
                token: EARLY_LOOKUP,
                start,
            } => {
                if let Some((_, answer)) = &mut self.library.early {
                    *answer = Some(start);
                }
            }
            Reply::Prepared { token, start } => {
                if let Some(preparing) = self.library.preparing.take() {
                    if preparing.token == token {
                        self.launch(preparing, start);
                    } else {
                        self.library.preparing = Some(preparing);
                    }
                }
            }
            Reply::Recent(recent) => self.library.recent = recent,
            Reply::Playlists(list) => self.library.playlists = list,
            Reply::Playlist(saved) => {
                let paths: Vec<PathBuf> = saved.entries.into_iter().map(|(path, _)| path).collect();
                self.library.source = Some((saved.id, saved.revision, saved.name.clone()));
                self.library.playlist_name = saved.name;
                self.play_paths(paths, Vec::new(), ctx);
            }
            Reply::PlaylistSaved { id, revision, name } => {
                self.library.source = Some((id, revision, name.clone()));
                self.library.playlist_conflict = false;
                self.notice = Some((tr!("Saved playlist “{}”", name), Instant::now()));
            }
            Reply::PlaylistConflict => self.library.playlist_conflict = true,
            Reply::Bookmarks(path, list, change) => self.bookmarks_changed(path, list, change),
            Reply::QueueConflict(latest) => self.library.queue_conflict = Some(latest),
            Reply::Imported { path, import } => {
                let skipped = import.skipped.len();
                let network = import
                    .skipped
                    .iter()
                    .filter(|(_, skip)| *skip == media_player::playlist::Skip::Network)
                    .count();
                let count = import.entries.len();
                let name = path
                    .file_stem()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if count == 0 {
                    self.warning = Some(tr("This playlist has no local files to play.").into());
                } else {
                    self.library.source = None;
                    self.library.playlist_name = name;
                    if std::mem::take(&mut self.library.play_import) {
                        self.play_paths(import.entries, Vec::new(), ctx);
                    } else {
                        self.add_paths(import.entries);
                    }
                    self.notice = Some((
                        if skipped == 0 {
                            tr!("Imported {}", ui::items(count))
                        } else {
                            tr!("Imported {}. Lines skipped: {}.", ui::items(count), skipped)
                        },
                        Instant::now(),
                    ));
                }
                // Last, so that opening the other entries does not clear it.
                if network > 0 {
                    self.warning = Some(tr!(
                        "Skipped {} on other computers. A playlist from someone else could use them to contact a server. If you trust them, open those files yourself.",
                        ui::items(network)
                    ));
                }
            }
            Reply::Exported(path) => {
                self.notice = Some((
                    tr!(
                        "Exported {}",
                        path.file_name().unwrap_or_default().to_string_lossy()
                    ),
                    Instant::now(),
                ));
            }
            Reply::Failure(message) => self.library.storage_warning = Some(message),
            Reply::Notice(message) => self.notice = Some((message, Instant::now())),
        }
    }

    pub(super) fn library_request(&mut self, request: Request) -> bool {
        let sent = self
            .library
            .persistence
            .as_ref()
            .is_some_and(|storage| storage.send(request));
        if !sent && self.library.persistence.is_some() {
            self.library.storage_warning =
                Some(tr("Your history could not be saved. Playback can continue.").into());
        }
        sent
    }

    // ---------------------------------------------------------------- preferences

    pub(super) fn current_preferences(&self) -> Preferences {
        Preferences {
            transport: self.transport,
            decoding: if self.software && !self.library.forced_software {
                Decoding::Software
            } else {
                Decoding::Auto
            },
            tracks: self.preferences.clone(),
            history_enabled: self.library.history_enabled,
            resume_video: self.library.resume_video,
            reduced_motion: self.reduced_motion,
            always_show_controls: self.always_controls,
            queue_visible: self.library.queue_open,
            log_level: self.library.log_level,
            shuffle: self.library.queue.shuffle(),
            audio_device: self.features.audio_device.clone(),
            subtitle_style: self.features.style.clone(),
            single_window: self.features.single_window,
            shortcuts: self.features.shortcuts.clone(),
            global_shortcuts: self.features.global_shortcuts,
            tray_icon: self.window.tray_icon,
            visual: self.features.visual,
            language: self.features.language,
            online: self.online.preferences(),
            sound: self.effects.sound,
        }
    }

    fn adopt_preferences(&mut self, preferences: &Preferences) {
        self.apply_transport(preferences.transport);
        self.software = self.library.forced_software || preferences.decoding == Decoding::Software;
        self.preferences = preferences.tracks.clone();
        self.audio_languages = preferences.tracks.audio_languages.join(", ");
        self.subtitle_languages = preferences.tracks.subtitle_languages.join(", ");
        if let Some(worker) = &self.worker {
            worker.set_preferences(self.preferences.clone());
        }
        self.library.history_enabled = preferences.history_enabled;
        self.library.resume_video = preferences.resume_video;
        self.reduced_motion = preferences.reduced_motion;
        self.always_controls = preferences.always_show_controls;
        self.library.queue_open = preferences.queue_visible;
        self.library.log_level = preferences.log_level;
        self.library.queue.set_shuffle(preferences.shuffle);
        self.features.audio_device = preferences.audio_device.clone();
        self.features.style = preferences.subtitle_style.clone();
        self.features.single_window = preferences.single_window;
        self.features.shortcuts = preferences.shortcuts.clone();
        self.features.global_shortcuts = preferences.global_shortcuts;
        self.window.tray_icon = preferences.tray_icon;
        self.features.visual = preferences.visual;
        self.set_language(preferences.language);
        self.online.adopt(&preferences.online);
        self.effects.sound = preferences.sound;
        self.library.sent_preferences = Some(self.current_preferences());
    }

    /// Send changed preferences, throttled; `force` flushes immediately (close).
    pub(super) fn save_preferences(&mut self, force: bool) {
        if !self.library.started {
            return;
        }
        let current = self.current_preferences();
        if self.library.sent_preferences.as_ref() == Some(&current) {
            return;
        }
        if !force
            && self
                .library
                .last_preference_save
                .is_some_and(|time| time.elapsed() < PREFERENCE_SAVE_INTERVAL)
        {
            return;
        }
        if self.library_request(Request::SavePreferences(Box::new(current.clone()))) {
            self.library.sent_preferences = Some(current);
            self.library.last_preference_save = Some(Instant::now());
        }
    }

    pub(super) fn set_history(&mut self, enabled: bool) {
        self.library.history_enabled = enabled;
        if !enabled {
            // Turning history off deletes recent and resume records; playlists and queue stay.
            self.library_request(Request::ClearHistory);
            self.library.recent.clear();
        }
    }

    pub(super) fn clear_history(&mut self) {
        self.library.confirm = None;
        if self.library_request(Request::ClearHistory) {
            self.library.recent.clear();
            self.notice = Some((HISTORY_CLEARED.into(), Instant::now()));
        }
    }

    // ---------------------------------------------------------------- opening

    /// Replace the queue and play the first item. Subtitles attach to that first item only.
    pub(super) fn play_paths(
        &mut self,
        paths: Vec<PathBuf>,
        subtitles: Vec<PathBuf>,
        _ctx: &egui::Context,
    ) {
        if paths.is_empty() {
            return;
        }
        self.capture(false);
        let accepted = self.library.queue.replace(paths.iter().cloned());
        if accepted < paths.len() {
            self.notice = Some((
                tr!(
                    "The queue holds up to {} items; the rest were not added.",
                    media_player::queue::MAX_ENTRIES
                ),
                Instant::now(),
            ));
        }
        self.library.queue_dirty = true;
        self.open_active(subtitles, false, true);
    }

    /// Append without interrupting playback.
    pub(super) fn add_paths(&mut self, paths: Vec<PathBuf>) {
        let wanted = paths.len();
        let accepted = self.library.queue.append(paths);
        self.library.queue_dirty = true;
        self.notice = Some((
            if accepted < wanted {
                tr!("Added {} items; the queue is full", accepted)
            } else if accepted == 1 {
                tr("Added 1 item to the queue").into()
            } else {
                tr!("Added {} items to the queue", accepted)
            },
            Instant::now(),
        ));
    }

    /// Open the active entry. `resume` looks up a saved point first (videos only apply it).
    pub(super) fn open_active(&mut self, subtitles: Vec<PathBuf>, paused: bool, resume: bool) {
        let Some(entry) = self.library.queue.active_entry().cloned() else {
            return;
        };
        if self.warning != self.library.startup_warning {
            self.warning = None;
        }
        self.requested_delay = None;
        self.keyboard_seek = None;
        self.seek_preview = None;
        self.requested_pause = None;
        self.library.resumed = None;
        self.last_interaction = Instant::now();
        self.library.waiting = None;
        if self.surface.is_none() && (self.initializing || self.engine_available) {
            // The engine can need seconds on a busy computer. Open the file once it is ready;
            // this newer request also replaces files named at launch.
            self.library.waiting = Some((subtitles, paused, resume));
            self.startup = None;
            return;
        }
        if self.surface.is_none() {
            self.warning =
                Some(tr("Playback components are unavailable. Retry setup first.").into());
            return;
        }
        self.library.token = self.library.token.wrapping_add(1);
        let preparing = Preparing {
            token: self.library.token,
            entry: entry.id,
            path: entry.path.clone(),
            subtitles,
            paused,
            since: Instant::now(),
        };
        // A newer open replaces one that is still tried.
        self.library.launching = None;
        let early = self.library.early.take();
        let lookup = resume
            && self.library.history_enabled
            && self.library.resume_video
            && self.library.persistence.is_some();
        if lookup
            && let Some((path, Some(start))) = early
            && path == preparing.path
        {
            self.library.preparing = None;
            self.launch(preparing, start);
        } else if lookup
            && self.library_request(Request::Prepare {
                token: preparing.token,
                path: preparing.path.clone(),
            })
        {
            self.library.preparing = Some(preparing);
        } else {
            self.library.preparing = None;
            self.launch(preparing, None);
        }
    }

    fn launch(&mut self, preparing: Preparing, start: Option<Stored>) {
        self.try_launch(preparing, start, Instant::now());
    }

    /// Hand over an open that found the engine thread busy in an earlier frame.
    pub(super) fn launch_again(&mut self, ctx: &egui::Context) {
        if let Some((preparing, start, since)) = self.library.launching.take() {
            self.try_launch(preparing, start, since);
        }
        if self.library.launching.is_some() {
            ctx.request_repaint_after(Duration::from_millis(5));
        }
    }

    fn try_launch(&mut self, preparing: Preparing, start: Option<Stored>, since: Instant) {
        let Some(worker) = &self.worker else {
            return;
        };
        let request = OpenRequest {
            path: preparing.path.clone(),
            software: self.software,
            subtitles: preparing.subtitles.clone(),
            start,
            paused: preparing.paused,
        };
        match worker.open_item(request) {
            Some(generation) => {
                self.library.playing = Some((generation, preparing.entry));
                self.library.last_capture = None;
                self.library.was_paused = preparing.paused;
                if self.verify.is_some() {
                    self.opened_seconds
                        .push(self.started.elapsed().as_secs_f64());
                }
            }
            // Dropping the request would leave a chosen file unopened.
            None if since.elapsed() < OPEN_PATIENCE => {
                self.library.launching = Some((preparing, start, since));
            }
            None => self.warning = Some(tr("Playback is busy. Try again.").into()),
        }
    }

    // ---------------------------------------------------------------- progress

    /// Capture the active item's progress now. `ended` marks natural EOF (clears the point).
    pub(super) fn capture(&mut self, ended: bool) {
        if !self.library.history_enabled || !self.library.resume_video {
            return;
        }
        let state = &self.snapshot.state;
        let Some((generation, _)) = self.library.playing else {
            return;
        };
        let live = state.generation == generation
            && (state.phase == Phase::Ready || (ended && state.phase == Phase::Ended));
        let Some(path) = state.media.clone().filter(|_| live) else {
            return;
        };
        self.library.last_capture = Some(Instant::now());
        let sample = Sample {
            has_video: self.snapshot.has_video,
            seekable: state.seekable,
            duration: state.duration,
            position: state.position,
            ended,
        };
        let progress = match resume::decide(sample) {
            Decision::Save {
                position_ms,
                duration_ms,
            } => Progress::Save {
                position_ms,
                duration_ms,
            },
            Decision::Clear => Progress::Clear,
            Decision::Ignore => return,
        };
        self.library_request(Request::Progress(path, progress));
    }

    // ---------------------------------------------------------------- per-frame policy

    pub(super) fn queue_tick(&mut self, ctx: &egui::Context) {
        let state = self.snapshot.state.clone();
        if let Some((generation, entry)) = self.library.playing
            && state.generation == generation
        {
            match state.phase {
                Phase::Ready => {
                    if self.library.loaded != Some(generation) {
                        self.library.loaded = Some(generation);
                        self.library.queue.loaded(entry);
                        self.request_bookmarks();
                        if self.library.history_enabled
                            && let Some(path) = state.media.clone()
                        {
                            self.library_request(Request::Opened(path));
                        }
                    }
                    let paused = state.paused;
                    // Immediately on pause; at most every 5 seconds while playing.
                    let just_paused = paused && !self.library.was_paused;
                    let periodic = !paused
                        && resume::periodic_due(self.library.last_capture.map(|t| t.elapsed()));
                    if just_paused || periodic {
                        self.capture(false);
                    }
                    self.library.was_paused = paused;
                    if !paused {
                        ctx.request_repaint_after(resume::CAPTURE_INTERVAL);
                    }
                }
                Phase::Ended if self.library.finished != Some(generation) => {
                    self.library.finished = Some(generation);
                    self.capture(true);
                    let advance = self.library.queue.natural_end();
                    self.library.queue_dirty = true;
                    if advance == Advance::Ended && self.features.quit_at_end {
                        self.actions.push(Action::Close);
                    }
                    self.follow(advance, false);
                }
                Phase::Failed if self.library.finished != Some(generation) => {
                    self.library.finished = Some(generation);
                    let name = display_name(&state.media.clone().unwrap_or_default());
                    let advance = self.library.queue.failed(entry);
                    self.library.queue_dirty = true;
                    match advance {
                        Advance::Play(_) => {
                            self.follow(advance, false);
                            self.notice = Some((
                                tr!("Skipped {}: it could not be played", name),
                                Instant::now(),
                            ));
                        }
                        Advance::Exhausted => {
                            self.warning = Some(
                                tr("None of the remaining queue items could be played. Check the files, then choose one in the queue.")
                                    .into(),
                            );
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        if let Some((generation, seconds)) = self.snapshot.resumed
            && generation == state.generation
            && self.library.resume_shown != Some(generation)
        {
            // Shown once per load; Start over or expiry never brings it back.
            self.library.resume_shown = Some(generation);
            self.library.resumed = Some((generation, seconds, Instant::now()));
        }
        if let Some((generation, _, shown)) = self.library.resumed {
            let remaining = resume::MESSAGE_TIME.saturating_sub(shown.elapsed());
            if generation != state.generation || remaining.is_zero() {
                self.library.resumed = None;
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        if self.library.queue_dirty && self.library.started && self.library.queue_conflict.is_none()
        {
            let entries = self
                .library
                .queue
                .entries()
                .iter()
                .map(|entry| (entry.id, entry.path.clone()))
                .collect();
            let request = Request::SaveQueue {
                entries,
                active: self.library.queue.active(),
                repeat: self.library.queue.repeat(),
            };
            if self.library_request(request) {
                self.library.queue_dirty = false;
            }
        }
        self.save_preferences(false);
    }

    /// Act on a queue decision. `explicit` is a user Next/Previous (boundary feedback).
    pub(super) fn follow(&mut self, advance: Advance, explicit: bool) {
        match advance {
            Advance::Play(_) => self.open_active(Vec::new(), false, true),
            Advance::Replay(_) => self.open_active(Vec::new(), false, false),
            Advance::Boundary if explicit => {
                self.notice = Some((tr("No more items in that direction").into(), Instant::now()));
            }
            Advance::Boundary | Advance::Ended => {}
            Advance::Exhausted => {
                self.warning = Some(tr("None of the queue items could be played.").into());
            }
        }
    }

    pub(super) fn step(&mut self, forward: bool) {
        if self.library.queue.is_empty() {
            return;
        }
        self.capture(false);
        let advance = if forward {
            self.library.queue.select_next()
        } else {
            self.library.queue.select_previous()
        };
        self.library.queue_dirty = true;
        self.follow(advance, true);
    }

    pub(super) fn select_entry(&mut self, id: EntryId) {
        self.capture(false);
        if self.library.queue.select(id) {
            self.library.queue_dirty = true;
            self.open_active(Vec::new(), false, true);
        }
    }

    pub(super) fn remove_entry(&mut self, id: EntryId) {
        let active = self.library.queue.active() == Some(id);
        if active {
            self.capture(false);
        }
        let paused = self.snapshot.state.phase != Phase::Ready || self.snapshot.state.paused;
        let removal = self.library.queue.remove(id);
        self.library.queue_dirty = true;
        match removal {
            Removal::Replaced(_) => {
                // Continue playing only if the removed item was playing.
                self.open_active(Vec::new(), paused, true);
            }
            Removal::Emptied => self.stop_playback(),
            Removal::Inactive | Removal::NotFound => {}
        }
    }

    pub(super) fn clear_queue(&mut self) {
        self.capture(false);
        self.library.queue.clear();
        self.library.source = None;
        self.library.queue_dirty = true;
        self.stop_playback();
    }

    pub(super) fn stop_playback(&mut self) {
        self.library.launching = None;
        self.library.preparing = None;
        self.library.waiting = None;
        if let Some(worker) = &self.worker {
            worker.stop();
        }
        self.seek_preview = None;
        self.keyboard_seek = None;
        self.requested_pause = None;
        self.library.resumed = None;
    }

    pub(super) fn start_over(&mut self) {
        if let Some(worker) = &self.worker {
            worker.seek(0.0);
        }
        if let Some(path) = self.snapshot.state.media.clone() {
            self.library_request(Request::Progress(path, Progress::Clear));
        }
        self.library.resumed = None;
    }

    /// Final flush before the storage worker drains and exits.
    pub(super) fn flush_on_close(&mut self) {
        self.capture(false);
        if self.library.started && self.library.queue_conflict.is_none() {
            self.library.queue_dirty = true;
            let entries = self
                .library
                .queue
                .entries()
                .iter()
                .map(|entry| (entry.id, entry.path.clone()))
                .collect();
            self.library_request(Request::SaveQueue {
                entries,
                active: self.library.queue.active(),
                repeat: self.library.queue.repeat(),
            });
        }
        self.save_preferences(true);
    }

    // ---------------------------------------------------------------- playlists

    pub(super) fn queue_labels(&self) -> Vec<(PathBuf, String)> {
        self.library
            .queue
            .entries()
            .iter()
            .map(|entry| (entry.path.clone(), display_name(&entry.path)))
            .collect()
    }

    pub(super) fn save_playlist(&mut self, as_new: bool) {
        let name = self.library.playlist_name.trim().to_string();
        if name.is_empty() {
            self.warning = Some(tr("Name the playlist first.").into());
            return;
        }
        let existing = self
            .library
            .source
            .as_ref()
            .filter(|(_, _, source)| !as_new && *source == name)
            .map(|(id, revision, _)| (*id, *revision));
        let name = if as_new {
            unique_playlist_name(&name, &self.library.playlists)
        } else {
            name
        };
        if existing.is_none()
            && let Some(other) = self
                .library
                .playlists
                .iter()
                .find(|p| p.name.trim().to_lowercase() == name.to_lowercase())
        {
            // Never silently create a second playlist with the same name; ask first.
            self.library.confirm = Some(Confirm::ReplacePlaylist {
                id: other.id,
                revision: other.revision,
                name: other.name.clone(),
            });
            return;
        }
        self.library.playlist_name = name.clone();
        let entries = self.queue_labels();
        self.library_request(Request::SavePlaylist {
            name,
            entries,
            existing,
        });
    }

    pub(super) fn replace_playlist(&mut self, id: i64, revision: i64) {
        let Some(Confirm::ReplacePlaylist { name, .. }) = self.library.confirm.take() else {
            return;
        };
        let entries = self.queue_labels();
        self.library.playlist_name = name.clone();
        self.library_request(Request::SavePlaylist {
            name,
            entries,
            existing: Some((id, revision)),
        });
    }

    /// Route opened/dropped paths. Anything that might be a folder is looked into first.
    pub(super) fn route_paths(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let paths = self.without_addresses(paths);
        if paths.is_empty() {
            return;
        }
        if paths
            .iter()
            .any(|path| media_player::media_files::needs_expansion(path))
        {
            self.start_scan(paths, ctx);
        } else {
            self.route_files(paths, ctx);
        }
    }
    /// Leave out web addresses, with a message when there were any.
    pub(super) fn without_addresses(&mut self, mut paths: Vec<PathBuf>) -> Vec<PathBuf> {
        let count = paths.len();
        paths.retain(|path| !media_player::playlist::is_url(&path.to_string_lossy()));
        if paths.len() < count {
            self.warning = Some(ui::ADDRESS_UNSUPPORTED.into());
        }
        paths
    }
    /// Media files replace the queue, a single playlist imports.
    pub(super) fn route_files(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let (playlists, rest): (Vec<_>, Vec<_>) = paths.into_iter().partition(|p| is_playlist(p));
        let (subtitles, media): (Vec<_>, Vec<_>) =
            rest.into_iter().partition(|p| tracks::is_subtitle_path(p));
        match (playlists.as_slice(), media.is_empty()) {
            ([], true) if self.snapshot.state.phase == Phase::Ready => {
                for path in subtitles {
                    self.actions.push(Action::AddSubtitle(path));
                }
            }
            ([], true) => self.warning = Some(tr("Open a video first, then add subtitles.").into()),
            ([], false) => self.play_paths(media, subtitles, ctx),
            ([playlist], true) if subtitles.is_empty() => {
                self.library.play_import = true;
                self.library_request(Request::Import(playlist.clone()));
            }
            _ => {
                self.warning =
                    Some(tr("Import one playlist at a time, separately from media files.").into());
            }
        }
    }

    // ---------------------------------------------------------------- queue panel

    /// Positions to list while searching; `None` lists the whole queue.
    fn search_results(&mut self) -> Option<Vec<usize>> {
        let library = &mut self.library;
        if library.search.trim().is_empty() {
            library.matches = None;
            return None;
        }
        let revision = library.queue.revision();
        if !library
            .matches
            .as_ref()
            .is_some_and(|(text, known, _)| *text == library.search && *known == revision)
        {
            let found = library.queue.matching(&library.search);
            library.matches = Some((library.search.clone(), revision, found));
        }
        library.matches.as_ref().map(|(_, _, found)| found.clone())
    }

    /// The queue, or the saved playlists, inside a rounded card.
    pub(super) fn queue_panel(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let count = self.library.queue.len();
        // A question about a saved playlist must not wait on the hidden page.
        if matches!(self.library.confirm, Some(Confirm::ReplacePlaylist { .. }))
            || self.library.playlist_conflict
        {
            self.library.playlists_open = true;
        }
        ui.horizontal(|ui| {
            let buttons = 3.0 * 40.0;
            ui.spacing_mut().item_spacing.x = 0.0;
            let width = (ui.available_width() - buttons).max(60.0);
            ui.allocate_ui_with_layout(
                egui::vec2(width, 44.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add(egui::Label::new(egui::RichText::new(tr("Queue")).heading()).truncate());
                    ui.label(
                        egui::RichText::new(ui::items(count))
                            .size(13.0)
                            .color(ui::SECONDARY),
                    );
                },
            );
            let shuffle = self.library.queue.shuffle();
            if ui::icon_toggle(ui, Icon::Shuffle, tr("Shuffle"), shuffle)
                .on_hover_text(tr(
                    "Play the queue in random order. The list stays as it is.",
                ))
                .clicked()
            {
                self.enqueue(Action::Feature(ui::Feature::Shuffle(!shuffle)), &ctx);
            }
            let (icon, label, next) = match self.library.queue.repeat() {
                Repeat::Off => (Icon::Repeat, tr("Repeat"), Repeat::All),
                Repeat::All => (Icon::Repeat, tr("Repeat all"), Repeat::One),
                Repeat::One => (Icon::RepeatOne, tr("Repeat one"), Repeat::Off),
            };
            let on = self.library.queue.repeat() != Repeat::Off;
            if ui::icon_toggle(ui, icon, label, on).clicked() {
                self.enqueue(Action::SetRepeat(next), &ctx);
            }
            ui::icon_menu(ui, Icon::More, tr("More"), |ui| {
                ui.add_enabled_ui(count > 1, |ui| {
                    ui.menu_button(tr("Sort"), |ui| {
                        for (by, label) in [
                            (SortBy::Name, tr("Name, A to Z")),
                            (SortBy::NameReversed, tr("Name, Z to A")),
                            (SortBy::Folder, tr("Folder")),
                            (SortBy::Type, tr("File type")),
                        ] {
                            if ui.button(label).clicked() {
                                self.enqueue(Action::Feature(ui::Feature::SortQueue(by)), &ctx);
                                ui.close();
                            }
                        }
                    });
                });
                if ui
                    .add_enabled(count > 0, egui::Button::new(tr("Clear queue")))
                    .on_hover_text(tr(
                        "Removes items from the queue only. Files are not deleted.",
                    ))
                    .clicked()
                {
                    self.enqueue(Action::ClearQueue, &ctx);
                    ui.close();
                }
            });
        });
        // The buttons below the page keep their place while the page changes.
        let footer = 48.0;
        let page = egui::vec2(
            ui.available_width(),
            (ui.available_height() - footer).max(60.0),
        );
        ui.allocate_ui_with_layout(page, egui::Layout::top_down(egui::Align::Min), |ui| {
            ui.set_min_size(page);
            if self.library.playlists_open {
                egui::ScrollArea::vertical()
                    .id_salt("playlists-page")
                    .auto_shrink(false)
                    .show(ui, |ui| self.playlists_page(ui));
            } else {
                self.queue_page(ui);
            }
        });
        ui.horizontal(|ui| {
            if ui
                .add_enabled(self.picker.is_none(), egui::Button::new(tr("Add files…")))
                .clicked()
            {
                self.enqueue(Action::AddDialog, &ctx);
            }
            let open = self.library.playlists_open;
            let button = egui::Button::selectable(open, tr("Saved playlists")).truncate();
            if ui.add(button).clicked() {
                self.library.playlists_open = !open;
            }
        });
    }

    fn queue_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let count = self.library.queue.len();
        ui.horizontal(|ui| {
            let clear = if self.library.search.is_empty() {
                0.0
            } else {
                48.0
            };
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.library.search)
                    .hint_text(tr("Find in queue"))
                    .char_limit(200)
                    .margin(egui::Margin::symmetric(14, 9))
                    .desired_width((ui.available_width() - clear).max(80.0)),
            );
            let value = self.library.search.clone();
            field.widget_info(|| egui::WidgetInfo {
                label: Some(tr("Find in queue").to_owned()),
                ..egui::WidgetInfo::text_edit(true, &value, &value, tr("Find in queue"))
            });
            if std::mem::take(&mut self.library.focus_search) {
                field.request_focus();
            }
            // Enter plays the first match.
            if field.lost_focus()
                && ui.input(|i| i.key_pressed(egui::Key::Enter))
                && let Some(id) = self
                    .search_results()
                    .and_then(|found| self.library.queue.entries().get(*found.first()?))
                    .map(|entry| entry.id)
            {
                self.enqueue(Action::SelectEntry(id), &ctx);
            }
            if clear > 0.0
                && ui::icon_button(ui, Icon::Close, tr("Clear search"), true)
                    .on_hover_text(tr("Show the whole queue"))
                    .clicked()
            {
                self.library.search.clear();
            }
        });
        if let Some(latest) = self.library.queue_conflict.clone() {
            egui::Frame::new()
                .fill(ui::RAISED)
                .inner_margin(8.0)
                .corner_radius(6)
                .show(ui, |ui| {
                    ui.colored_label(
                        ui::ERROR,
                        tr("Another Velour window changed the saved queue. This window's queue is kept but no longer saved."),
                    );
                    ui.horizontal_wrapped(|ui| {
                        if latest.is_some() && ui.button(tr("Load the other queue")).clicked() {
                            self.enqueue(Action::ResolveQueue(false), &ctx);
                        }
                        if ui.button(tr("Keep this queue")).clicked() {
                            self.enqueue(Action::ResolveQueue(true), &ctx);
                        }
                    });
                });
        }
        let active = self.library.queue.active();
        if count == 0 {
            ui.colored_label(ui::SECONDARY, tr("Open or drop files to build a queue."));
        }
        let results = self.search_results();
        let searching = results.is_some();
        let shown = results.as_ref().map_or(count, Vec::len);
        if searching && shown == 0 && count > 0 {
            ui.colored_label(ui::SECONDARY, tr("Nothing in the queue matches."));
        }
        // Rows are virtualized: only visible entries are named and laid out each frame, so a
        // 10,000-item queue costs the same per frame as a short one.
        const ROW: f32 = 56.0;
        let mut dropped: Option<(EntryId, usize)> = None;
        ui.spacing_mut().item_spacing.y = 4.0;
        egui::ScrollArea::vertical()
            .id_salt("queue-entries")
            .auto_shrink(false)
            .show_rows(ui, ROW, shown, |ui, rows| {
                let entries = self.library.queue.entries();
                let visible: Vec<(usize, EntryId, PathBuf, bool)> = rows
                    .map(|row| results.as_ref().map_or(row, |found| found[row]))
                    .map(|index| {
                        let entry = &entries[index];
                        (index, entry.id, entry.path.clone(), entry.failed)
                    })
                    .collect();
                for (index, id, path, failed) in visible {
                    let name = display_name(&path);
                    let current = active == Some(id);
                    let (rect, _) = ui.allocate_exact_size(
                        egui::vec2(ui.available_width(), ROW),
                        egui::Sense::hover(),
                    );
                    let row_id = ui.scope_id().with(("queue-row", id.0));
                    let row = ui.interact(rect, row_id, egui::Sense::click_and_drag());
                    row.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::accesskit::Role::Button,
                            true,
                            current,
                            if failed {
                                tr!("{}. {}, couldn't play", index + 1, name)
                            } else {
                                format!("{}. {}", index + 1, name)
                            },
                        )
                    });
                    // Controls follow the name in focus order; each carries an accessible name
                    // that says which entry it acts on. They are always there for the keyboard
                    // and screen readers, and painted while the row is in use.
                    let up = index > 0 && !searching;
                    let down = index + 1 < count && !searching;
                    let controls = [
                        (Icon::Up, tr!("Move {} up", name), up),
                        (Icon::Down, tr!("Move {} down", name), down),
                        (Icon::Close, tr!("Remove {} from queue", name), true),
                    ];
                    let slot = |n: usize| {
                        let center = rect.right() - 20.0 - 30.0 * (2 - n) as f32;
                        egui::Rect::from_center_size(
                            egui::pos2(center, rect.center().y),
                            egui::Vec2::splat(30.0),
                        )
                    };
                    let focused = |n: usize| ctx.memory(|m| m.has_focus(row_id.with(n)));
                    let used = ui.rect_contains_pointer(rect)
                        || row.has_focus()
                        || (0..controls.len()).any(focused);
                    let fill = if current {
                        ui::SELECTED
                    } else if used {
                        ui::RAISED
                    } else {
                        egui::Color32::TRANSPARENT
                    };
                    ui.painter().rect_filled(rect, 14.0, fill);
                    for (n, (icon, label, enabled)) in controls.into_iter().enumerate() {
                        let button = ui::row_button(
                            ui,
                            slot(n),
                            row_id.with(n),
                            icon,
                            &label,
                            enabled,
                            used,
                        );
                        if button.clicked() {
                            self.enqueue(
                                match n {
                                    0 => Action::MoveEntry(id, index - 1),
                                    1 => Action::MoveEntry(id, index + 1),
                                    _ => Action::RemoveEntry(id),
                                },
                                &ctx,
                            );
                        }
                    }
                    let picture = egui::Rect::from_min_size(
                        rect.min + egui::Vec2::splat(6.0),
                        egui::Vec2::splat(44.0),
                    );
                    self.paint_picture(ui, picture, 10, &path);
                    let left = picture.right() + 12.0;
                    let right = if used {
                        slot(0).left() - 4.0
                    } else {
                        rect.right() - 10.0
                    };
                    let (second, color) = if failed {
                        (tr("Couldn't play this file").to_owned(), ui::ERROR)
                    } else if current {
                        (super::home::folder_name(&path), ui::TEXT)
                    } else {
                        (super::home::folder_name(&path), ui::SECONDARY)
                    };
                    ui::text_line(
                        ui.painter(),
                        egui::pos2(left, rect.top() + 9.0),
                        right - left,
                        name,
                        ui::strong(14.0),
                        ui::TEXT,
                    );
                    ui::text_line(
                        ui.painter(),
                        egui::pos2(left, rect.top() + 30.0),
                        right - left,
                        second,
                        egui::FontId::proportional(12.5),
                        color,
                    );
                    // Neighbors are hidden while searching, so moving would be a guess.
                    if !searching {
                        row.dnd_set_drag_payload(id);
                    }
                    if let Some(payload) = row.dnd_release_payload::<EntryId>() {
                        dropped = Some((*payload, index));
                    }
                    if row.dnd_hover_payload::<EntryId>().is_some() {
                        ui.painter().rect_stroke(
                            rect,
                            14.0,
                            egui::Stroke::new(2.0, ui::ACCENT),
                            egui::StrokeKind::Inside,
                        );
                    }
                    if row.double_clicked()
                        || (row.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)))
                    {
                        self.enqueue(Action::SelectEntry(id), &ctx);
                    }
                    row.on_hover_text(if failed {
                        tr("Couldn't play this file. Double-click or press Enter to try again.")
                    } else if searching {
                        tr("Double-click or press Enter to play.")
                    } else {
                        tr("Double-click or press Enter to play. Drag to reorder.")
                    });
                }
            });
        if let Some((id, to)) = dropped {
            self.enqueue(Action::MoveEntry(id, to), &ctx);
        }
    }

    fn playlists_page(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let count = self.library.queue.len();
        ui.strong(tr("Saved playlists"));
        ui.horizontal(|ui| {
            let field = ui.add(
                egui::TextEdit::singleline(&mut self.library.playlist_name)
                    .hint_text(tr("Playlist name"))
                    .char_limit(120)
                    .desired_width(150.0),
            );
            // The hint is only a placeholder; screen readers need a name for the field.
            let value = self.library.playlist_name.clone();
            field.widget_info(|| egui::WidgetInfo {
                label: Some(tr("Playlist name").to_owned()),
                ..egui::WidgetInfo::text_edit(true, &value, &value, tr("Playlist name"))
            });
            let updates = self
                .library
                .source
                .as_ref()
                .is_some_and(|(_, _, name)| *name == self.library.playlist_name.trim());
            if ui
                .add_enabled(
                    count > 0,
                    egui::Button::new(if updates {
                        tr("Save")
                    } else {
                        tr("Save as playlist")
                    }),
                )
                .clicked()
            {
                self.enqueue(Action::SavePlaylist(false), &ctx);
            }
        });
        if let Some(Confirm::ReplacePlaylist { id, revision, name }) = self.library.confirm.clone()
        {
            ui.colored_label(
                ui::TEXT,
                tr!(
                    "A playlist named “{}” already exists. Replace its items with this queue?",
                    name
                ),
            );
            ui.horizontal(|ui| {
                if ui.button(tr("Replace")).clicked() {
                    self.enqueue(Action::ReplacePlaylist(id, revision), &ctx);
                }
                if ui
                    .button(tr("Save as new"))
                    .on_hover_text(tr("Keep both under different names"))
                    .clicked()
                {
                    self.library.confirm = None;
                    self.enqueue(Action::SavePlaylist(true), &ctx);
                }
                if ui.button(tr("Cancel")).clicked() {
                    self.library.confirm = None;
                }
            });
        }
        if self.library.playlist_conflict {
            ui.colored_label(
                ui::ERROR,
                tr("This playlist was changed in another window. Reload it or save this queue as a new playlist."),
            );
            ui.horizontal(|ui| {
                if let Some((id, ..)) = self.library.source
                    && ui.button(tr("Reload")).clicked()
                {
                    self.library.playlist_conflict = false;
                    self.enqueue(Action::LoadPlaylist(id), &ctx);
                }
                if ui.button(tr("Save as new")).clicked() {
                    self.library.playlist_conflict = false;
                    self.library.playlist_name =
                        tr!("{} (copy)", self.library.playlist_name.trim());
                    self.library.source = None;
                    self.enqueue(Action::SavePlaylist(true), &ctx);
                }
            });
        }
        ui.horizontal_wrapped(|ui| {
            if ui
                .add_enabled(self.picker.is_none(), egui::Button::new(tr("Import…")))
                .on_hover_text(tr("Add an M3U or M3U8 playlist to the queue"))
                .clicked()
            {
                self.enqueue(Action::ImportDialog, &ctx);
            }
            if ui
                .add_enabled(
                    self.picker.is_none() && count > 0,
                    egui::Button::new(tr("Export…")),
                )
                .on_hover_text(tr("Save the queue as an M3U8 playlist file"))
                .clicked()
            {
                self.enqueue(Action::ExportDialog, &ctx);
            }
        });
        let playlists = self.library.playlists.clone();
        egui::ScrollArea::vertical()
            .id_salt("saved-playlists")
            .show(ui, |ui| {
                if playlists.is_empty() {
                    ui.colored_label(ui::SECONDARY, tr("No saved playlists yet."));
                }
                for playlist in playlists {
                    ui.horizontal(|ui| {
                        if ui
                            .button(format!("{} ({})", playlist.name, playlist.entries))
                            .on_hover_text(tr("Replace the queue with this playlist and play"))
                            .clicked()
                        {
                            self.enqueue(Action::LoadPlaylist(playlist.id), &ctx);
                        }
                        let asking = matches!(
                            &self.library.confirm,
                            Some(Confirm::DeletePlaylist { id, .. }) if *id == playlist.id
                        );
                        if !asking
                            && ui
                                .small_button(tr("Delete"))
                                .on_hover_text(tr(
                                    "Delete this saved playlist. Media files are kept.",
                                ))
                                .clicked()
                        {
                            self.library.confirm = Some(Confirm::DeletePlaylist {
                                id: playlist.id,
                                name: playlist.name.clone(),
                            });
                        }
                    });
                    if matches!(
                        &self.library.confirm,
                        Some(Confirm::DeletePlaylist { id, .. }) if *id == playlist.id
                    ) {
                        ui.horizontal_wrapped(|ui| {
                            ui.label(tr!(
                                "Delete “{}”? This cannot be undone. Media files are kept.",
                                playlist.name
                            ));
                            let delete = ui.button(tr("Delete playlist"));
                            if delete.clicked() {
                                self.library.confirm = None;
                                self.enqueue(Action::DeletePlaylist(playlist.id), &ctx);
                            }
                            if ui.button(tr("Cancel")).clicked() {
                                self.library.confirm = None;
                            }
                        });
                    }
                }
            });
    }
}

pub(super) fn display_name(path: &std::path::Path) -> String {
    path.file_name()
        .unwrap_or(path.as_os_str())
        .to_string_lossy()
        .into_owned()
}

pub(super) fn is_playlist(path: &std::path::Path) -> bool {
    path.extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| e.eq_ignore_ascii_case("m3u") || e.eq_ignore_ascii_case("m3u8"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary(id: i64, name: &str) -> PlaylistSummary {
        PlaylistSummary {
            id,
            name: name.into(),
            revision: 1,
            entries: 0,
        }
    }

    #[test]
    fn new_playlist_names_never_collide_ignoring_case_and_spaces() {
        let saved = [summary(1, "Road trip"), summary(2, "road trip (2)")];
        assert_eq!(unique_playlist_name("  Evening ", &saved), "Evening");
        assert_eq!(unique_playlist_name("ROAD TRIP", &saved), "ROAD TRIP (3)");
        assert_eq!(unique_playlist_name("Road trip", &[]), "Road trip");
    }
}
