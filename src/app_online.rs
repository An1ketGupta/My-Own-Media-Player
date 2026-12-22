//! Online lookups the person asks for: controls and replies. Requests run in `online`.
use super::*;
use media_player::online::{Access, Job, Online, Reply, UPDATE_INTERVAL, Update};
use media_player::preferences::OnlinePreferences;
use std::time::SystemTime;

/// Text under an online control and whether it reports a problem.
pub(super) type Outcome = (String, bool);

pub(super) struct OnlineState {
    /// `None` in developer sessions without a local server: nothing is sent.
    access: Option<Access>,
    service: Option<Online>,
    pub check_updates: bool,
    /// When versions were last compared, in seconds since 1970; zero for never.
    last_check: i64,
    /// The automatic check of this session is decided.
    startup_done: bool,
    checking: bool,
    update: Option<Outcome>,
    available: bool,
}
impl OnlineState {
    pub fn new(access: Option<Access>) -> Self {
        Self {
            access,
            service: None,
            check_updates: false,
            last_check: 0,
            startup_done: false,
            checking: false,
            update: None,
            available: false,
        }
    }
    pub fn preferences(&self) -> OnlinePreferences {
        OnlinePreferences {
            check_updates: self.check_updates,
            last_update_check: self.last_check,
        }
    }
    pub fn adopt(&mut self, preferences: &OnlinePreferences) {
        self.check_updates = preferences.check_updates;
        self.last_check = preferences.last_update_check;
    }
}
fn unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_secs() as i64)
}

impl FoundationApp {
    /// Queue a lookup, starting the lookup thread the first time.
    fn look_up(&mut self, job: Job, ctx: &egui::Context) -> bool {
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
            .then(|| ("Updates could not be checked right now.".into(), true));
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
        while let Some(reply) = self.online.service.as_ref().and_then(Online::reply) {
            match reply {
                Reply::Updates { automatic, result } => self.update_checked(automatic, result),
                Reply::PageFailed => {
                    self.warning = Some("The download page could not be opened.".into());
                }
            }
        }
    }
    fn update_checked(&mut self, automatic: bool, result: Result<Update, String>) {
        self.online.checking = false;
        self.online.available = false;
        if result.is_ok() {
            self.online.last_check = unix_seconds();
        }
        self.online.update = match result {
            Ok(Update::Available(version)) => {
                self.online.available = true;
                let text = format!("Hushframe {version} is available.");
                if automatic {
                    self.notice = Some((
                        format!("{text} Open Settings to download it."),
                        Instant::now(),
                    ));
                }
                Some((text, false))
            }
            Ok(Update::Current) => Some(("You have the newest version.".into(), false)),
            Ok(Update::None) => Some(("No versions have been published yet.".into(), false)),
            Err(_) if automatic => None,
            Err(error) => Some((error, true)),
        };
    }
    /// Update controls of the settings page.
    pub(super) fn update_settings(&mut self, ui: &mut egui::Ui) {
        ui.heading("Updates");
        ui.checkbox(
            &mut self.online.check_updates,
            "Check for updates when Hushframe starts",
        )
        .on_hover_text("At most once a day. Nothing is downloaded or installed.");
        ui.horizontal_wrapped(|ui| {
            let button = egui::Button::new("Check for updates");
            if ui.add_enabled(!self.online.checking, button).clicked() {
                self.check_for_updates(false, &ui.ctx().clone());
            }
            if self.online.available && ui.button("Open download page").clicked() {
                self.open_download_page(&ui.ctx().clone());
            }
            if self.online.checking {
                ui.colored_label(ui::SECONDARY, "Checking…");
            } else if let Some((text, problem)) = &self.online.update {
                ui.colored_label(if *problem { ui::ERROR } else { ui::TEXT }, text);
            }
        });
        ui.label("Checking asks GitHub for the list of Hushframe versions.");
    }
    /// Values for developer verification records.
    pub(super) fn online_record(&self) -> serde_json::Value {
        let o = &self.online;
        serde_json::json!({
            "started": o.service.is_some(),
            "checking": o.checking,
            "update": o.update.as_ref().map(|(text, _)| text),
            "update_available": o.available,
            "check_updates": o.check_updates,
            "last_check": o.last_check,
        })
    }
}
