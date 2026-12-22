//! Online lookups the person asks for: controls and replies. Requests run in `online`.
use super::*;
use media_player::controller::Generation;
use media_player::online::{Access, Job, Online, Reply, UPDATE_INTERVAL, Update};
use media_player::preferences::OnlinePreferences;
use std::collections::HashSet;
use std::time::SystemTime;

/// Text under an online control and whether it reports a problem.
pub(super) type Outcome = (String, bool);

pub(super) struct OnlineState {
    /// `None` in developer sessions without a local server: nothing is sent.
    access: Option<Access>,
    service: Option<Online>,
    pub check_updates: bool,
    pub find_art: bool,
    art_folder: Option<PathBuf>,
    /// The file whose cover is being looked up, and whether the person asked for it.
    art_wanted: Option<(Generation, bool)>,
    /// Albums already looked up on their own in this session.
    art_tried: HashSet<String>,
    /// When versions were last compared, in seconds since 1970; zero for never.
    last_check: i64,
    /// The automatic check of this session is decided.
    startup_done: bool,
    checking: bool,
    update: Option<Outcome>,
    newer: bool,
}
impl OnlineState {
    pub fn new(access: Option<Access>, art_folder: Option<PathBuf>) -> Self {
        Self {
            access,
            service: None,
            check_updates: false,
            find_art: false,
            art_folder,
            art_wanted: None,
            art_tried: HashSet::new(),
            last_check: 0,
            startup_done: false,
            checking: false,
            update: None,
            newer: false,
        }
    }
    /// Lookups are possible in this session.
    pub fn available(&self) -> bool {
        self.access.is_some()
    }
    /// This is a developer check: lookups are off or go to its own server.
    pub fn checking_app(&self) -> bool {
        self.access.is_none_or(|access| access.local_port.is_some())
    }
    pub fn preferences(&self) -> OnlinePreferences {
        OnlinePreferences {
            check_updates: self.check_updates,
            last_update_check: self.last_check,
            find_art: self.find_art,
        }
    }
    pub fn adopt(&mut self, preferences: &OnlinePreferences) {
        self.check_updates = preferences.check_updates;
        self.last_check = preferences.last_update_check;
        self.find_art = preferences.find_art;
    }
}
fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

impl FoundationApp {
    /// Queue a lookup, starting the lookup thread the first time.
    pub(super) fn look_up(&mut self, job: Job, ctx: &egui::Context) -> bool {
        let Some(access) = self.online.access else {
            return false;
        };
        if self.online.service.is_none() {
            let repaint = ctx.clone();
            self.online.service = Online::start(access, move || repaint.request_repaint())
                .map_err(|_| tracing::warn!("online_start_failed"))
                .ok();
        }
        self.online
            .service
            .as_ref()
            .is_some_and(|service| service.send(job))
    }
    pub(super) fn check_for_updates(&mut self, automatic: bool, ctx: &egui::Context) {
        if self.online.checking {
            return;
        }
        self.online.checking = self.look_up(Job::CheckUpdates { automatic }, ctx);
        self.online.update = (!self.online.checking && !automatic)
            .then(|| (tr("Updates could not be checked right now.").into(), true));
    }
    pub(super) fn open_download_page(&mut self, ctx: &egui::Context) {
        self.look_up(Job::OpenDownloadPage, ctx);
    }
    pub(super) fn online_tick(&mut self, ctx: &egui::Context) {
        if self.library.started && !self.online.startup_done {
            self.online.startup_done = true;
            // A clock set back must not postpone checks.
            let waited = (unix_seconds() - self.online.last_check).unsigned_abs();
            if self.online.check_updates && waited >= UPDATE_INTERVAL as u64 {
                self.check_for_updates(true, ctx);
            }
        }
        if self.online.find_art
            && self.snapshot.state.phase == Phase::Ready
            && self.online.art_wanted.is_none()
            && let Some(query) = &self.snapshot.missing_art
            && !self.online.art_tried.contains(&query.key())
        {
            self.find_cover(false, ctx);
        }
        while let Some(reply) = self.online.service.as_ref().and_then(Online::reply) {
            match reply {
                Reply::Updates { automatic, result } => self.update_checked(automatic, result),
                Reply::Art { generation, result } => self.cover_found(generation, result),
                Reply::PageFailed => {
                    self.warning = Some(tr("The web page could not be opened.").into());
                }
                reply => self.subtitle_reply(reply),
            }
        }
    }
    /// Whether a cover can be looked up for the current file.
    pub(super) fn can_find_cover(&self) -> bool {
        self.snapshot.missing_art.is_some()
            && self.online.art_folder.is_some()
            && self.online.access.is_some()
            && self.online.art_wanted.is_none()
    }
    pub(super) fn find_cover(&mut self, asked: bool, ctx: &egui::Context) {
        if !self.can_find_cover() {
            return;
        }
        let (Some(query), Some(folder)) = (
            self.snapshot.missing_art.clone(),
            self.online.art_folder.clone(),
        ) else {
            return;
        };
        let generation = self.snapshot.state.generation;
        self.online.art_tried.insert(query.key());
        let job = Job::FindArt {
            generation,
            query,
            folder,
            keep: self.library.history_enabled,
        };
        if self.look_up(job, ctx) {
            self.online.art_wanted = Some((generation, asked));
        }
        if asked {
            self.notice = Some((tr("Looking for cover art…").into(), Instant::now()));
        }
    }
    fn cover_found(&mut self, generation: Generation, result: Result<Option<PathBuf>, String>) {
        let asked = self
            .online
            .art_wanted
            .take()
            .is_some_and(|(owner, asked)| asked && owner == generation);
        let text = match result {
            Ok(Some(path)) => {
                if let Some(worker) = &self.worker {
                    worker.show_artwork(generation, path);
                }
                tr("Cover art found").to_owned()
            }
            Ok(None) => tr("No cover art was found").to_owned(),
            Err(error) => error,
        };
        if asked && generation == self.snapshot.state.generation {
            self.notice = Some((text, Instant::now()));
        }
    }
    /// Cover lookup entry of the Audio menu.
    pub(super) fn cover_menu(&mut self, ui: &mut egui::Ui) {
        let button = egui::Button::new(tr("Find cover art online"));
        if ui
            .add_enabled(self.can_find_cover(), button)
            .on_hover_text(tr("Sends the artist and album name to MusicBrainz"))
            .on_disabled_hover_text(tr(
                "Open an audio file that names its artist and has no cover yet",
            ))
            .clicked()
        {
            self.find_cover(true, &ui.ctx().clone());
            ui.close();
        }
    }
    /// Automatic cover lookup on the settings page.
    pub(super) fn cover_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("Cover art"));
        ui.checkbox(
            &mut self.online.find_art,
            tr("Look for missing cover art online"),
        )
        .on_hover_text(tr("When you open an audio file without a cover"));
        ui.label(tr("Looking for a cover sends the artist and album name to MusicBrainz and the Cover Art Archive. Clearing history removes covers found this way."));
    }
    fn update_checked(&mut self, automatic: bool, result: Result<Update, String>) {
        self.online.checking = false;
        self.online.newer = false;
        if result.is_ok() {
            self.online.last_check = unix_seconds();
        }
        self.online.update = match result {
            Ok(Update::Available(version)) => {
                self.online.newer = true;
                let text = tr!("Hushframe {} is available.", version);
                if automatic {
                    self.notice = Some((
                        tr!("{} Open Settings to download it.", text),
                        Instant::now(),
                    ));
                }
                Some((text, false))
            }
            Ok(Update::Current) => Some((tr("You have the newest version.").into(), false)),
            Ok(Update::None) => Some((tr("No versions have been published yet.").into(), false)),
            Err(_) if automatic => None,
            Err(error) => Some((error, true)),
        };
    }
    /// Update controls of the settings page.
    pub(super) fn update_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr("Updates"));
        ui.checkbox(
            &mut self.online.check_updates,
            tr("Check for updates when Hushframe starts"),
        )
        .on_hover_text(tr(
            "At most once a day. Nothing is downloaded or installed.",
        ));
        ui.horizontal_wrapped(|ui| {
            let button = egui::Button::new(tr("Check for updates"));
            if ui.add_enabled(!self.online.checking, button).clicked() {
                self.check_for_updates(false, &ui.ctx().clone());
            }
            if self.online.newer && ui.button(tr("Open download page")).clicked() {
                self.open_download_page(&ui.ctx().clone());
            }
            if self.online.checking {
                ui.colored_label(ui::SECONDARY, tr("Checking…"));
            } else if let Some((text, problem)) = &self.online.update {
                ui.colored_label(if *problem { ui::ERROR } else { ui::TEXT }, tr(text));
            }
        });
        ui.label(tr(
            "Checking asks GitHub for the list of Hushframe versions.",
        ));
    }
    /// Values for developer verification records.
    pub(super) fn online_record(&self) -> serde_json::Value {
        let o = &self.online;
        serde_json::json!({
            "started": o.service.is_some(),
            "checking": o.checking,
            "update": o.update.as_ref().map(|(text, _)| text),
            "update_available": o.newer,
            "check_updates": o.check_updates,
            "last_check": o.last_check,
            "find_art": o.find_art,
            "can_find_cover": self.can_find_cover(),
        })
    }
}
