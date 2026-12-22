//! The "Find subtitles online" panel. Requests run in `online`.
use super::*;
use media_player::found_subtitles::search_text;
use media_player::online::{Job, Reply};
use media_player::opensubtitles::{self, Account, Downloaded, Found};
use media_player::tracks;

#[derive(Default)]
pub(super) struct SubtitleSearch {
    pub open: bool,
    folder: Option<PathBuf>,
    /// `None` until the saved account was looked up; then its user name, if there is one.
    account: Option<Option<String>>,
    form: Account,
    signing_in: bool,
    text: String,
    languages: String,
    /// The video the text and results belong to.
    generation: Option<media_player::controller::Generation>,
    focus: bool,
    busy: bool,
    results: Option<Vec<Found>>,
    message: Option<(String, bool)>,
}
impl SubtitleSearch {
    pub fn new(folder: Option<PathBuf>) -> Self {
        Self {
            folder,
            ..Self::default()
        }
    }
}

impl FoundationApp {
    /// Whether subtitles can be looked up for the current file.
    pub(super) fn can_find_subtitles(&self) -> bool {
        self.snapshot.state.phase == Phase::Ready
            && self.snapshot.has_video
            && self.subtitle_search.folder.is_some()
            && self.online.available()
    }
    /// Builds without a key leave the lookup out. Developer checks see the same menu either way.
    pub(super) fn offers_subtitle_search(&self) -> bool {
        opensubtitles::available() || self.online.checking_app()
    }
    /// Prepare the panel for the current file when it opens.
    pub(super) fn open_subtitle_search(&mut self, ctx: &egui::Context) {
        let generation = self.snapshot.state.generation;
        let s = &mut self.subtitle_search;
        s.focus = true;
        if s.generation != Some(generation) {
            s.generation = Some(generation);
            s.results = None;
            s.message = None;
            s.text = self
                .snapshot
                .state
                .media
                .as_deref()
                .map(search_text)
                .unwrap_or_default();
        }
        if s.languages.is_empty() {
            s.languages = match self.preferences.subtitle_languages.as_slice() {
                [] => "en".into(),
                languages => languages.join(", "),
            };
        }
        if s.account.is_none() {
            self.subtitle_job(Job::SubtitleAccount, ctx);
        }
    }
    fn subtitle_job(&mut self, job: Job, ctx: &egui::Context) {
        let sent = self.look_up(job, ctx);
        let s = &mut self.subtitle_search;
        s.busy = sent;
        s.message = (!sent).then(|| {
            (
                tr("The lookup could not start. Try again in a moment.").into(),
                true,
            )
        });
    }
    fn search_subtitles(&mut self, ctx: &egui::Context) {
        let s = &mut self.subtitle_search;
        if s.busy || s.text.trim().is_empty() {
            return;
        }
        match tracks::parse_languages(&s.languages) {
            Ok(languages) => {
                s.results = None;
                let job = Job::FindSubtitles {
                    text: s.text.trim().chars().take(200).collect(),
                    languages,
                    video: self.snapshot.state.media.clone(),
                };
                self.subtitle_job(job, ctx);
            }
            Err(error) => s.message = Some((error, true)),
        }
    }
    fn download_subtitles(&mut self, found: Found, ctx: &egui::Context) {
        let (Some(folder), Some(video)) = (
            self.subtitle_search.folder.clone(),
            self.snapshot.state.media.clone(),
        ) else {
            return;
        };
        let job = Job::DownloadSubtitles {
            generation: self.snapshot.state.generation,
            found,
            video,
            folder,
            keep: self.library.history_enabled,
        };
        self.subtitle_job(job, ctx);
    }
    pub(super) fn subtitle_reply(&mut self, reply: Reply) {
        let current = self.snapshot.state.generation;
        let s = &mut self.subtitle_search;
        s.busy = false;
        s.message = match reply {
            Reply::SubtitleAccount { user, saved } => {
                s.signing_in &= user.is_none();
                s.account = Some(user);
                s.focus = true;
                (!saved).then(|| {
                    let text = tr("Windows could not store or remove the account. Your change lasts until you close Hushframe.");
                    (text.into(), true)
                })
            }
            Reply::Subtitles(Ok(found)) => {
                let none = found.is_empty().then(|| {
                    (
                        tr("No subtitles were found. Try a shorter title.").into(),
                        false,
                    )
                });
                s.results = Some(found);
                none
            }
            Reply::Downloaded {
                generation,
                result: Ok(Downloaded { path, remaining }),
            } => {
                if generation == current {
                    self.actions.push(Action::AddSubtitle(path));
                }
                let text = match remaining {
                    Some(left) => tr!("Subtitles added. Downloads left today: {}.", left),
                    None => tr("Subtitles added.").into(),
                };
                Some((text, false))
            }
            Reply::Subtitles(Err(error))
            | Reply::Downloaded {
                result: Err(error), ..
            } => {
                s.signing_in |= error == opensubtitles::LIMIT_WITHOUT_ACCOUNT;
                Some((error, true))
            }
            _ => None,
        };
    }

    pub(super) fn subtitle_search_panel(&mut self, ctx: &egui::Context) {
        let mut open = self.subtitle_search.open;
        egui::Window::new(tr("Find subtitles online"))
            .open(&mut open)
            .default_width(460.0)
            .collapsible(false)
            .show(ctx, |ui| match self.subtitle_search.account.clone() {
                None => {
                    ui.label(tr("Checking your saved account…"));
                    if let Some((text, true)) = &self.subtitle_search.message {
                        ui.colored_label(ui::ERROR, tr(text.as_ref()));
                    }
                }
                Some(user) => self.search_form(ui, user.as_deref()),
            });
        self.subtitle_search.open &= open;
    }
    fn account_form(&mut self, ui: &mut egui::Ui) {
        let s = &mut self.subtitle_search;
        let mut entered = false;
        for (label, value, hidden) in [
            (tr("User name"), &mut s.form.user, false),
            (tr("Password"), &mut s.form.password, true),
        ] {
            let label = ui.label(label);
            let field = ui
                .add(
                    egui::TextEdit::singleline(value)
                        .password(hidden)
                        .desired_width(f32::INFINITY),
                )
                .labelled_by(label.id);
            entered |= field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        }
        ui.label(tr("Windows Credential Manager keeps them for you. They are only sent to OpenSubtitles.com."));
        let ready = s.form.complete() && !s.busy;
        let save = ui.add_enabled(ready, egui::Button::new(tr("Save account")));
        if save.clicked() || (entered && ready) {
            let account = std::mem::take(&mut s.form);
            self.subtitle_job(Job::SaveSubtitleAccount(account), &ui.ctx().clone());
        }
    }
    fn subtitle_message(&self, ui: &mut egui::Ui) {
        if self.subtitle_search.busy {
            ui.colored_label(ui::SECONDARY, tr("Working…"));
        } else if let Some((text, problem)) = &self.subtitle_search.message {
            ui.colored_label(if *problem { ui::ERROR } else { ui::TEXT }, tr(text));
        }
    }
    fn search_form(&mut self, ui: &mut egui::Ui, user: Option<&str>) {
        let ctx = ui.ctx().clone();
        let usable = self.can_find_subtitles();
        let s = &mut self.subtitle_search;
        let label = ui.label(tr("Title"));
        let field = ui
            .add(egui::TextEdit::singleline(&mut s.text).desired_width(f32::INFINITY))
            .labelled_by(label.id);
        if std::mem::take(&mut s.focus) {
            field.request_focus();
        }
        let label = ui.label(tr("Languages"));
        let codes = ui
            .add(
                egui::TextEdit::singleline(&mut s.languages)
                    .hint_text(tr!("e.g. {}", "en, fr"))
                    .desired_width(f32::INFINITY),
            )
            .labelled_by(label.id);
        let entered = (field.lost_focus() || codes.lost_focus())
            && ui.input(|i| i.key_pressed(egui::Key::Enter));
        let ready = usable && !s.busy && !s.text.trim().is_empty();
        if ui
            .add_enabled(ready, egui::Button::new(tr("Search")))
            .clicked()
            || (entered && ready)
        {
            self.search_subtitles(&ctx);
        }
        if !usable {
            ui.label(tr("Open a video to search for its subtitles."));
        }
        self.subtitle_message(ui);
        let mut chosen = None;
        let busy = self.subtitle_search.busy;
        if let Some(results) = self
            .subtitle_search
            .results
            .as_ref()
            .filter(|r| !r.is_empty())
        {
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height((ctx.content_rect().height() - 420.0).clamp(120.0, 320.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    for found in results {
                        ui.push_id(found.id, |ui| {
                            ui.horizontal(|ui| {
                                let button = egui::Button::new(tr("Download"));
                                let button = ui.add_enabled(usable && !busy, button);
                                button.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::Role::Button,
                                        usable && !busy,
                                        tr!("Download {}", found.release),
                                    )
                                });
                                if button.clicked() {
                                    chosen = Some(found.clone());
                                }
                                ui.vertical(|ui| {
                                    ui.add(egui::Label::new(&found.release).truncate())
                                        .on_hover_text(&found.release);
                                    ui.colored_label(ui::SECONDARY, details(found));
                                });
                            });
                        });
                    }
                });
        }
        if let Some(found) = chosen {
            self.download_subtitles(found, &ctx);
        }
        ui.separator();
        match user {
            Some(user) => {
                ui.horizontal_wrapped(|ui| {
                    ui.label(tr!("Account: {}", user));
                    if ui
                        .add_enabled(!busy, egui::Button::new(tr("Forget account")))
                        .clicked()
                    {
                        self.subtitle_job(Job::ForgetSubtitleAccount, &ctx);
                    }
                });
            }
            None => {
                ui.label(tr("A few downloads a day work without an account. Sign in with a free OpenSubtitles.com account for more."));
                if self.subtitle_search.signing_in {
                    self.account_form(ui);
                } else if ui.button(tr("Sign in…")).clicked() {
                    self.subtitle_search.signing_in = true;
                }
            }
        }
        // The service asks apps to show this credit with a link.
        if ui
            .link(tr("Subtitles provided by OpenSubtitles.com"))
            .clicked()
        {
            self.look_up(Job::OpenSubtitleSite, &ctx);
        }
        ui.label(tr("Searching sends the title, the languages and a fingerprint of the video file to OpenSubtitles.com."));
    }
    /// Values for developer verification records.
    pub(super) fn subtitle_search_record(&self) -> serde_json::Value {
        let s = &self.subtitle_search;
        serde_json::json!({
            "open": s.open,
            "account": s.account,
            "signing_in": s.signing_in,
            "text": s.text,
            "languages": s.languages,
            "busy": s.busy,
            "results": s.results.as_ref().map(|r| r.iter().map(|f| f.release.clone()).collect::<Vec<_>>()),
            "message": s.message.as_ref().map(|(text, _)| text),
        })
    }
    /// Developer verification: enter an account or use a result as a click would.
    pub(super) fn probe_subtitles(&mut self, step: &str, values: &[String], ctx: &egui::Context) {
        match (step, values) {
            ("account", [user, password]) => {
                let account = Account {
                    user: user.clone(),
                    password: password.clone(),
                };
                self.subtitle_job(Job::SaveSubtitleAccount(account), ctx);
            }
            ("search", [text, languages]) => {
                self.subtitle_search.text = text.clone();
                self.subtitle_search.languages = languages.clone();
                self.search_subtitles(ctx);
            }
            ("download", [release]) => {
                let mut results = self.subtitle_search.results.iter().flatten();
                if let Some(found) = results.find(|f| f.release == *release).cloned() {
                    self.download_subtitles(found, ctx);
                }
            }
            ("forget", []) => self.subtitle_job(Job::ForgetSubtitleAccount, ctx),
            _ => self.warning = Some(format!("Unknown subtitle step: {step}")),
        }
    }
}

fn details(found: &Found) -> String {
    let mut parts = vec![found.language.clone()];
    if found.exact {
        parts.push(tr("Matches this file").into());
    }
    if found.hearing_impaired {
        parts.push(tr("For hard of hearing").into());
    }
    if found.machine_translated {
        parts.push(tr("Machine translated").into());
    }
    parts.push(match found.downloads {
        1 => tr("1 download").into(),
        count => tr!("{} downloads", count),
    });
    parts.join(" · ")
}
