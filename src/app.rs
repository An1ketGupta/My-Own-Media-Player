use crate::host::{Created, Program};
use crate::ui::{self, Action, Icon};
use media_player::i18n::tr;
use media_player::interaction::{self, TransportSettings};
use media_player::tr;
use media_player::{
    controller::Phase,
    engine::{EngineStatus, EngineWorker, INTERRUPTED, PlaybackSnapshot, VideoSurface},
    persistence::{Locations, Persistence},
    platform::AppPaths,
    tracks::TrackPreferences,
};
use std::{
    path::PathBuf,
    sync::{Arc, atomic::Ordering},
    time::{Duration, Instant},
};

/// F10 focuses the menu button; Alt+letter opens one of its parts. Each step takes a frame:
/// focus the menu button, deliver Enter to it as a keyboard activation, then do the same with
/// the part once it is on screen.
#[derive(Clone, Copy, Debug, PartialEq)]
enum MenuAccess {
    Focus { part: Option<usize> },
    Open { part: usize },
    Part { part: usize, tries: u8 },
    Activate,
}

/// The part of the menu a key opens: F10 focuses the menu button (`None`); Alt+F/P/A/D/S/V open
/// File/Playback/Audio/Video/Subtitles/View.
fn menu_shortcut(key: egui::Key, modifiers: egui::Modifiers) -> Option<Option<usize>> {
    use egui::Key;
    if key == Key::F10 && modifiers.is_none() {
        return Some(None);
    }
    if !(modifiers.alt && !modifiers.ctrl && !modifiers.shift && !modifiers.command) {
        return None;
    }
    let part = match key {
        Key::F => 0,
        Key::P => 1,
        Key::A => 2,
        Key::D => 3,
        Key::S => 4,
        Key::V => 5,
        _ => return None,
    };
    Some(Some(part))
}

/// Smallest window size, in points, that keeps the transport and menus usable.
pub const MIN_WINDOW_SIZE: [f32; 2] = [640.0, 400.0];
pub struct FoundationApp {
    worker: Option<EngineWorker>,
    surface: Option<Arc<VideoSurface>>,
    /// Where the last picture of the interface left room for the video, in points.
    video_area: Option<egui::Rect>,
    /// Radius of the corners of a film.
    video_corners: Option<f32>,
    snapshot: PlaybackSnapshot,
    status: String,
    path: String,
    path_error: Option<&'static str>,
    /// Whether the control row fit in the window when last drawn, for the developer checks.
    controls_fit: bool,
    focus_path: bool,
    software: bool,
    seek_preview: Option<f64>,
    keyboard_seek: Option<f64>,
    runtime: PathBuf,
    paths: Option<AppPaths>,
    warning: Option<String>,
    startup: Option<Vec<PathBuf>>,
    verify: Option<PathBuf>,
    files: Vec<PathBuf>,
    started: Instant,
    step: usize,
    capture_requested: bool,
    exercise_start: Option<Instant>,
    opened_seconds: Vec<f64>,
    records: Vec<serde_json::Value>,
    last_record: Instant,
    close_after_ms: Option<u64>,
    close_started: Option<Instant>,
    recovery_attempted: bool,
    actions: Vec<Action>,
    transport: TransportSettings,
    requested_pause: Option<(media_player::controller::Generation, bool)>,
    settings_open: bool,
    diagnostics_open: bool,
    help_open: bool,
    path_open: bool,
    fullscreen: bool,
    reduced_motion: bool,
    always_controls: bool,
    last_interaction: Instant,
    controls_hovered: bool,
    /// The pointer is over the bar at the top.
    bar_hovered: bool,
    pictures: Pictures,
    /// The screen without an open file was shown in the last frame.
    at_home: bool,
    picker: Option<media_player::engine::MediaPicker>,
    engine_available: bool,
    initializing: bool,
    title: String,
    /// Scale factor the minimum window size was last applied at.
    window_scale: Option<f32>,
    /// Frames left in which to check that the whole window is on the usable desktop. Set at
    /// launch and after a display scale change, when Windows may leave it partly off-screen.
    fit_checks: u8,
    /// Re-checks still allowed in this round, so an uncooperative window cannot cause a
    /// repaint loop.
    fit_budget: u8,
    /// The menu button, or NULL while it is not drawn.
    menu_root: egui::Id,
    /// Parts of the menu (File, Playback, Audio, Video, Subtitles, View) on screen in this frame.
    menu_ids: [egui::Id; 6],
    /// The next step of opening the menu from the keyboard.
    menu_access: Option<MenuAccess>,
    /// Subtitle position last sent to the engine (100 = normal; lower while controls show).
    subtitle_position: u8,
    ui_frames: u64,
    probe: Option<InterfaceProbe>,
    minimized: bool,
    restored: bool,
    /// Informational message and when it appeared; it expires after a few seconds.
    notice: Option<(String, Instant)>,
    /// Accumulated delay request for the current item before the engine confirms it.
    requested_delay: Option<(media_player::controller::Generation, f64)>,
    preferences: TrackPreferences,
    audio_languages: String,
    subtitle_languages: String,
    preference_error: Option<String>,
    library: Library,
    features: Features,
    window: WindowState,
    online: OnlineState,
    subtitle_search: SubtitleSearch,
    effects: Effects,
    close_flushed: bool,
    /// Writes the last log lines and ends the process. Developer checks close step by step.
    finish: Option<Box<dyn FnOnce()>>,
}
/// The longest closing waits for snapshots that are not on disk yet.
const SNAPSHOT_WAIT: Duration = Duration::from_secs(2);
/// Engine and storage at work before the window exists. Both take about as long as the window.
pub struct Started {
    worker: EngineWorker,
    persistence: Option<Persistence>,
    first: Option<PathBuf>,
}
impl Started {
    /// `wake` asks for a picture of the interface, and `frame` says that a video frame is due. Before the window exists there is none to ask for: the first frame
    /// collects what arrived until then.
    pub fn begin(
        runtime: PathBuf,
        locations: Locations,
        first: Option<PathBuf>,
        wake: impl Fn() + Clone + Send + Sync + 'static,
        frame: impl Fn() + Send + Sync + 'static,
    ) -> Result<Self, std::io::Error> {
        let worker = EngineWorker::start(runtime, locations.shaders(), wake.clone(), frame)
            .map_err(std::io::Error::other)?;
        // Storage problems never block playback: without a worker the app runs in memory.
        let persistence = Persistence::start(locations, wake)
            .map_err(|_| tracing::warn!("storage_worker_start_failed"))
            .ok();
        // The saved place of the file named at launch, so that the first frame can open it.
        let first = first.filter(|path| {
            persistence.as_ref().is_some_and(|storage| {
                storage.send(Request::Prepare {
                    token: EARLY_LOOKUP,
                    path: path.clone(),
                })
            })
        });
        Ok(Self {
            worker,
            persistence,
            first,
        })
    }
}
impl FoundationApp {
    /// Move keyboard focus to the menu button or a part of the menu, once it is on screen.
    fn menu_steps(&mut self, ctx: &egui::Context) {
        match self.menu_access {
            Some(MenuAccess::Focus { part }) => {
                if self.menu_root == egui::Id::NULL {
                    // Hidden with the other controls; bring them back first.
                    self.last_interaction = Instant::now();
                } else {
                    egui::Popup::close_all(ctx);
                    ctx.memory_mut(|m| m.request_focus(self.menu_root));
                    self.menu_access = part.map(|part| MenuAccess::Open { part });
                }
                ctx.request_repaint();
            }
            Some(MenuAccess::Part { part, tries }) => {
                let id = self.menu_ids.get(part).copied().unwrap_or(egui::Id::NULL);
                if id != egui::Id::NULL {
                    ctx.memory_mut(|m| m.request_focus(id));
                    self.menu_access = Some(MenuAccess::Activate);
                } else {
                    // Closed again in the meantime: give up instead of waiting for ever.
                    self.menu_access = tries
                        .checked_sub(1)
                        .map(|tries| MenuAccess::Part { part, tries });
                }
                ctx.request_repaint();
            }
            _ => {}
        }
    }
    /// Move or shrink a restored window that extends past the monitor's usable area.
    fn keep_window_on_screen(&mut self, ctx: &egui::Context) {
        let (outer, inner, scale, unrestored) = ctx.input(|i| {
            let v = i.viewport();
            (
                v.outer_rect,
                v.inner_rect,
                v.native_pixels_per_point,
                v.maximized == Some(true)
                    || v.fullscreen == Some(true)
                    || v.minimized == Some(true),
            )
        });
        let (Some(outer), Some(inner), Some(scale)) = (outer, inner, scale) else {
            // Not known yet; try again next frame.
            self.recheck_window_fit(ctx);
            return;
        };
        if unrestored || scale <= 0.0 {
            return;
        }
        let center = outer.center() * scale;
        let Some(work) =
            media_player::engine::work_area_near(center.x.round() as i32, center.y.round() as i32)
        else {
            return;
        };
        let work = work.map(|v| v as f32 / scale);
        if let Some(fit) = interaction::fit_window(
            [outer.min.x, outer.min.y, outer.max.x, outer.max.y],
            [inner.width(), inner.height()],
            work,
            self.minimum_size(),
        ) {
            tracing::info!("window_moved_on_screen");
            if let Some(size) = fit.inner_size {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size.into()));
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(fit.position.into()));
            // Confirm on the next frame once Windows has applied the change.
            self.recheck_window_fit(ctx);
        }
    }
    fn recheck_window_fit(&mut self, ctx: &egui::Context) {
        if self.fit_budget > 0 {
            self.fit_budget -= 1;
            self.fit_checks = self.fit_checks.max(1);
            ctx.request_repaint();
        }
    }
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        window: &Created,
        runtime: PathBuf,
        paths: Option<AppPaths>,
        warning: Option<String>,
        files: Vec<PathBuf>,
        software: bool,
        verify: Option<PathBuf>,
        close_after_ms: Option<u64>,
        probe: Option<InterfaceProbe>,
        locations: Locations,
        server: Option<media_player::engine::InstanceServer>,
        snapshots: Option<PathBuf>,
        access: Option<media_player::online::Access>,
        started: Started,
        finish: Box<dyn FnOnce()>,
    ) -> Result<Self, std::io::Error> {
        ui::configure(&window.ctx);
        let Started {
            worker,
            persistence,
            first,
        } = started;
        let art_folder = locations.artwork();
        let subtitle_folder = locations.subtitles();
        worker.set_folders(art_folder.clone(), subtitle_folder.clone());
        let ordinary = verify.is_none() && probe.is_none();
        let startup = if verify.is_some() {
            files.first().cloned().map(|path| vec![path])
        } else {
            Some(files.clone()).filter(|files| !files.is_empty())
        };
        Ok(Self {
            worker: Some(worker),
            surface: None,
            video_area: None,
            video_corners: None,
            snapshot: PlaybackSnapshot::default(),
            status: tr("Checking playback components...").into(),
            path: String::new(),
            path_error: None,
            controls_fit: true,
            focus_path: false,
            software,
            seek_preview: None,
            keyboard_seek: None,
            runtime,
            paths,
            warning,
            startup,
            verify,
            files,
            started: Instant::now(),
            step: 0,
            capture_requested: false,
            exercise_start: None,
            opened_seconds: Vec::new(),
            records: Vec::new(),
            last_record: Instant::now(),
            close_after_ms,
            close_started: None,
            recovery_attempted: false,
            actions: Vec::new(),
            transport: TransportSettings::default(),
            requested_pause: None,
            settings_open: false,
            diagnostics_open: false,
            help_open: false,
            path_open: false,
            fullscreen: false,
            reduced_motion: false,
            always_controls: false,
            last_interaction: Instant::now(),
            controls_hovered: false,
            bar_hovered: false,
            pictures: Pictures::default(),
            at_home: false,
            picker: None,
            engine_available: false,
            initializing: true,
            title: String::new(),
            window_scale: None,
            fit_checks: 3,
            fit_budget: 20,
            menu_root: egui::Id::NULL,
            menu_ids: [egui::Id::NULL; 6],
            menu_access: None,
            subtitle_position: 100,
            ui_frames: 0,
            probe,
            minimized: false,
            restored: false,
            notice: None,
            requested_delay: None,
            preferences: TrackPreferences::default(),
            audio_languages: String::new(),
            subtitle_languages: String::new(),
            preference_error: None,
            library: Library {
                started: persistence.is_none(),
                persistence,
                history_enabled: true,
                resume_video: true,
                forced_software: software,
                early: first.map(|path| (path, None)),
                ..Library::default()
            },
            features: Features::new(server, snapshots),
            window: WindowState::new(window),
            online: OnlineState::new(access, art_folder),
            subtitle_search: SubtitleSearch::new(subtitle_folder),
            effects: Effects::default(),
            close_flushed: false,
            finish: ordinary.then_some(finish),
        })
    }
    /// Open one file as a new single-item queue.
    fn open(&mut self, path: PathBuf) {
        self.open_with(path, Vec::new());
    }
    fn open_with(&mut self, path: PathBuf, subtitles: Vec<PathBuf>) {
        self.capture(false);
        self.library.source = None;
        self.library.queue.replace([path]);
        self.library.queue_dirty = true;
        self.open_active(subtitles, false, true);
    }
    fn exercise(&mut self, ctx: &egui::Context) {
        ctx.request_repaint_after(Duration::from_millis(50));
        let elapsed = self.started.elapsed().as_secs_f64();
        if self
            .close_after_ms
            .is_some_and(|ms| self.started.elapsed().as_millis() >= ms as u128)
        {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }
        if elapsed >= 3.0
            && self.exercise_start.is_none()
            && !self.recovery_attempted
            && self.snapshot.state.phase == Phase::Failed
        {
            self.recovery_attempted = true;
            if let Some(path) = self.files.get(1).cloned() {
                self.open(path);
            }
        }
        if elapsed > 1.5
            && !self.capture_requested
            && self.snapshot.state.phase == Phase::Ready
            && self.snapshot.has_video
            && self
                .snapshot
                .state
                .position
                .is_some_and(|position| position >= 0.5)
            && let Some(surface) = &self.surface
        {
            surface.request_capture();
            self.capture_requested = true;
        }
        if self.last_record.elapsed() >= Duration::from_millis(200) && self.records.len() < 500 {
            self.records.push(serde_json::json!({"seconds":elapsed,"phase":format!("{:?}",self.snapshot.state.phase),"position":self.snapshot.state.position,"duration":self.snapshot.state.duration,"paused":self.snapshot.state.paused,"decoder":self.snapshot.decoder,"audio_output":self.snapshot.audio_output,"video":self.snapshot.has_video,"loads":self.snapshot.loads,"renders":self.surface.as_ref().map(|s|s.frames.load(Ordering::Relaxed)),"error":self.snapshot.error,"volume":self.snapshot.confirmed_transport.volume,"muted":self.snapshot.confirmed_transport.muted,"speed":self.snapshot.confirmed_transport.speed}));
            self.last_record = Instant::now();
        }
        if self.exercise_start.is_none()
            && self.snapshot.state.phase == Phase::Ready
            && self
                .snapshot
                .state
                .position
                .is_some_and(|position| position >= 0.4)
        {
            self.exercise_start = Some(Instant::now());
        }
        if elapsed > 45.0 {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let due = [1.0, 2.0, 3.0, 5.0, 7.0, 10.0, 13.0, 16.0, 19.0];
        if let Some(start) = self.exercise_start {
            let time = start.elapsed().as_secs_f64();
            if time > 5.5 && !self.minimized {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                self.minimized = true;
            }
            if time > 6.2 && self.minimized && !self.restored {
                ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                self.restored = true;
            }
        }
        if self.step < due.len()
            && self
                .exercise_start
                .is_some_and(|start| start.elapsed().as_secs_f64() >= due[self.step])
        {
            match self.step {
                0 => {
                    if let Some(worker) = &self.worker {
                        worker.pause(true);
                    }
                }
                1 => {
                    if let Some(worker) = &self.worker {
                        worker.seek(6.0);
                    }
                }
                2 => {
                    if let Some(worker) = &self.worker {
                        worker.pause(false);
                    }
                }
                3 => ctx
                    .send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(850.0, 600.0))),
                4 => {
                    if let Some(path) = self.files.get(1).cloned() {
                        self.open(path);
                    }
                }
                5 => {
                    if let Some(path) = self.files.first().cloned() {
                        self.open(path);
                    }
                }
                6 => {
                    for path in self.files.clone() {
                        self.open(path);
                    }
                }
                7 => {
                    if let Some(worker) = &self.worker {
                        worker.stop();
                    }
                }
                _ => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            }
            self.step += 1;
        }
    }
}
impl Program for FoundationApp {
    fn video(&self) -> Option<(&Arc<VideoSurface>, Option<egui::Rect>)> {
        Some((self.surface.as_ref()?, self.video_area))
    }
    fn surroundings(&self) -> Option<(egui::Color32, f32)> {
        self.video_corners.map(|radius| (ui::BACKGROUND, radius))
    }
    fn graphics_lost(&mut self) {
        self.pictures = Pictures::default();
    }
    fn raw_input_hook(&mut self, input: &mut egui::RawInput) {
        if let Some(probe) = &mut self.probe {
            input.events.append(&mut probe.input);
        }
        self.features.record_keys(input);
        let enter = match self.menu_access {
            Some(MenuAccess::Activate) => Some(None),
            Some(MenuAccess::Open { part }) => Some(Some(MenuAccess::Part { part, tries: 10 })),
            _ => None,
        };
        if let Some(next) = enter {
            self.menu_access = next;
            for pressed in [true, false] {
                input.events.push(egui::Event::Key {
                    key: egui::Key::Enter,
                    physical_key: None,
                    pressed,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                });
            }
        }
        // The mini view has no menu, and a native dialog owns the input while it is open.
        if self.mini() || self.picker.is_some() {
            return;
        }
        let mut access = None;
        input.events.retain(|event| match event {
            egui::Event::Key {
                key,
                pressed,
                modifiers,
                ..
            } => match menu_shortcut(*key, *modifiers) {
                Some(part) => {
                    if *pressed {
                        access = Some(MenuAccess::Focus { part });
                    }
                    false
                }
                None => true,
            },
            _ => true,
        });
        if access.is_some() {
            self.menu_access = access;
        }
    }
    fn logic(&mut self, ctx: &egui::Context) {
        if let Some(worker) = &self.worker {
            while let Some(status) = worker.try_status() {
                match status {
                    EngineStatus::Initializing => {
                        self.status = tr("Checking playback components...").into();
                        self.initializing = true;
                    }
                    EngineStatus::Ready(info) => {
                        self.status = info.version;
                        self.engine_available = true;
                        self.initializing = false;
                    }
                    EngineStatus::Surface(surface) => self.surface = Some(surface),
                    EngineStatus::Unavailable(error) => {
                        self.status = error.to_string();
                        self.engine_available = false;
                        self.initializing = false;
                        if self.library.waiting.take().is_some() {
                            self.warning = Some(
                                tr("Playback components are unavailable. Retry setup first.")
                                    .into(),
                            );
                        }
                    }
                    EngineStatus::Failure(error) => self.warning = Some(error),
                    EngineStatus::Notice(text) => self.notice = Some((text, Instant::now())),
                    EngineStatus::Stopped => {
                        self.status = tr("Playback components stopped.").into()
                    }
                }
            }
            if let Some(snapshot) = worker.snapshot() {
                self.snapshot = snapshot;
            }
            if worker.is_stopping() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        // Settings and the saved place first: a file named at launch can then open in this frame.
        self.storage_tick(ctx);
        if let Some(surface) = &self.surface {
            if let Some(error) = surface.error() {
                self.warning = Some(error);
            } else if self.warning.as_deref() == Some(INTERRUPTED) {
                self.warning = None;
            }
            // Startup files wait for saved settings so the first open uses them.
            // The engine holds a file back until its graphics are ready.
            if (surface.ready() || self.verify.is_none() && surface.error().is_none())
                && self.library.started
                && let Some(paths) = self.startup.take()
            {
                if self.verify.is_some() {
                    for path in paths {
                        self.open(path);
                    }
                } else {
                    self.note_external();
                    self.route_paths(paths, ctx);
                }
            }
        }
        // A file chosen while the engine was still starting.
        if self.library.started
            && self.surface.as_ref().is_some_and(|surface| surface.ready())
            && let Some((subtitles, paused, resume)) = self.library.waiting.take()
        {
            self.open_active(subtitles, paused, resume);
        }
        self.launch_again(ctx);
        self.online_tick(ctx);
        self.pictures_tick(ctx);
        self.queue_tick(ctx);
        if self.snapshot.state.phase != Phase::Ready
            || self.keyboard_seek.is_some_and(|target| {
                self.snapshot
                    .state
                    .position
                    .is_some_and(|position| (position - target).abs() < 0.3)
            })
        {
            self.keyboard_seek = None;
        }
        if let Some(mut probe) = self.probe.take() {
            probe.tick(self, ctx);
            self.probe = Some(probe);
        }
        self.handle_input(ctx);
        if let Some(picker) = &self.picker {
            match picker.try_recv() {
                Ok(result) => {
                    let kind = picker.kind();
                    self.picker = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                    use media_player::engine::PickerKind;
                    match result {
                        Ok(paths) if paths.is_empty() => {}
                        Ok(mut paths) => match kind {
                            PickerKind::Subtitle => {
                                self.actions.push(Action::AddSubtitle(paths.remove(0)))
                            }
                            PickerKind::Media => self.route_paths(paths, ctx),
                            PickerKind::Folder => self.start_scan(paths, ctx),
                            PickerKind::AddMedia => self.actions.push(Action::AddFiles(paths)),
                            PickerKind::ImportPlaylist => {
                                self.actions.push(Action::Import(paths.remove(0)))
                            }
                            PickerKind::ExportPlaylist => {
                                self.actions.push(Action::Export(paths.remove(0)))
                            }
                        },
                        Err(error) => self.warning = Some(error),
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.picker = None;
                    self.warning =
                        Some(tr("The file picker closed unexpectedly. Try Open path.").into());
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        self.window_tick(ctx);
        self.features_tick(ctx);
        self.effects_tick();
        let actions = std::mem::take(&mut self.actions);
        if !actions.is_empty() {
            // This frame read the playback state before the actions change it. Media keys and the
            // tray bring no input that would draw another one.
            ctx.request_repaint();
        }
        for action in actions {
            self.dispatch(action, ctx);
        }
        if self.requested_pause.is_some_and(|(generation, paused)| {
            generation != self.snapshot.state.generation || paused == self.snapshot.state.paused
        }) {
            self.requested_pause = None;
        }
        if self.requested_delay.is_some_and(|(generation, delay)| {
            generation != self.snapshot.state.generation
                || (delay - self.snapshot.subtitle_delay).abs() < 0.05
        }) {
            self.requested_delay = None;
        }
        if let Some((_, shown)) = &self.notice {
            let remaining = Duration::from_secs(3).saturating_sub(shown.elapsed());
            if remaining.is_zero() {
                self.notice = None;
            } else {
                ctx.request_repaint_after(remaining);
            }
        }
        let title = self
            .snapshot
            .state
            .media
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| format!("{} — Velour", name.to_string_lossy()))
            .unwrap_or_else(|| "Velour".into());
        if title != self.title {
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title.clone()));
            self.title = title;
        }
        // The windowing layer converts the minimum size to pixels once, at the launch scale.
        // Re-apply it in points whenever the display scale changes so the transport stays usable.
        if let Some(scale) = ctx.input(|i| i.viewport().native_pixels_per_point) {
            if self
                .window_scale
                .is_some_and(|applied| (applied - scale).abs() > 0.001)
            {
                ctx.send_viewport_cmd(egui::ViewportCommand::MinInnerSize(
                    self.minimum_size().into(),
                ));
                self.fit_checks = 3;
                self.fit_budget = 20;
            }
            self.window_scale = Some(scale);
        }
        if self.fit_checks > 0 && self.probe.is_none() {
            self.fit_checks -= 1;
            self.keep_window_on_screen(ctx);
        }
        if self.verify.is_some() {
            self.exercise(ctx);
        }
        if ctx.input(|i| i.viewport().close_requested()) {
            if !self.close_flushed {
                self.close_flushed = true;
                self.flush_on_close();
            }
            if let Some(worker) = &self.worker {
                self.close_started.get_or_insert(Instant::now());
                // An ordinary close still needs the worker in on_exit, to finish snapshots.
                if self.finish.is_none() {
                    worker.request_shutdown();
                }
            }
        }
    }
    fn ui(&mut self, root: &mut egui::Ui) {
        self.ui_frames += 1;
        self.draw_ui(root);
        let ctx = root.ctx().clone();
        self.menu_steps(&ctx);
        if self.library.launching.is_some() {
            ctx.request_repaint();
        }
        paint_focus_ring(&ctx);
        if let Some(mut probe) = self.probe.take() {
            probe.painted(self);
            self.probe = Some(probe);
        }
    }
    fn on_exit(&mut self) {
        if !self.close_flushed {
            self.close_flushed = true;
            self.flush_on_close();
        }
        // The engine writes snapshots itself. Step by step, closing would drop those not yet begun.
        let writing = || {
            self.worker
                .as_ref()
                .is_some_and(EngineWorker::writes_snapshot)
        };
        let since = Instant::now();
        while self.finish.is_some() && writing() && since.elapsed() < SNAPSHOT_WAIT {
            if let Some(surface) = &self.surface {
                surface.serve();
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        if !writing()
            && let Some(finish) = self.finish.take()
        {
            self.window.remove_tray();
            // Returns once every queued save is on disk.
            self.library.persistence.take();
            finish();
        }
        if let Some(worker) = &self.worker {
            worker.request_shutdown();
        }
        if let Some(surface) = &self.surface {
            surface.close();
        }
    }
}
impl Drop for FoundationApp {
    fn drop(&mut self) {
        // on_exit has freed the engine's render context. Join and report I/O happen outside painting.
        self.worker.take();
        self.picker.take();
        // Drains queued saves (bounded, small) and joins the storage thread after painting ended.
        self.library.persistence.take();
        if let Some(probe) = self.probe.take() {
            probe.finish(self.ui_frames);
        }
        if let Some(path) = &self.verify {
            let capture = self
                .surface
                .as_ref()
                .and_then(|surface| surface.take_capture());
            let capture_info=capture.as_ref().map(|frame|serde_json::json!({"width":frame.width,"height":frame.height,"rgba_bytes":frame.rgba.len()}));
            if let Some(frame) = capture
                && std::fs::write(path.with_extension("rgba"), frame.rgba).is_err()
            {
                tracing::warn!("verification_capture_write_failed");
            }
            let report = serde_json::json!({"schema_version":1,"mode":if self.software{"software"}else{"auto"},"elapsed_seconds":self.started.elapsed().as_secs_f64(),"shutdown_seconds":self.close_started.map(|time|time.elapsed().as_secs_f64()),"steps":self.step,"opened_seconds":self.opened_seconds,"minimized":self.minimized,"restored":self.restored,"records":self.records,"ui_frames":self.ui_frames,"capture":capture_info,"status":"session_exited","rendering_error":self.surface.as_ref().and_then(|s|s.error())});
            if serde_json::to_vec_pretty(&report)
                .map_err(std::io::Error::other)
                .and_then(|data| std::fs::write(path, data))
                .is_err()
            {
                tracing::warn!("verification_report_write_failed");
            }
        }
    }
}

/// Outline whatever has keyboard focus, including menu entries, whose built-in style shows
/// focus only as a faint fill.
fn paint_focus_ring(ctx: &egui::Context) {
    let Some(response) = ctx
        .memory(|m| m.focused())
        .and_then(|id| ctx.read_response(id))
    else {
        return;
    };
    let rect = response.interact_rect;
    if !rect.is_positive() {
        return;
    }
    // Round symbols get a round outline.
    let radius = if (rect.width() - rect.height()).abs() < 1.0 {
        rect.height() / 2.0 + 1.0
    } else {
        11.0
    };
    ctx.layer_painter(response.layer_id)
        .with_clip_rect(rect.expand(4.0))
        .rect_stroke(
            rect.expand(1.0),
            radius,
            egui::Stroke::new(2.0, ui::ACCENT),
            egui::StrokeKind::Outside,
        );
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn menu_keys_follow_windows_conventions_and_leave_other_keys_alone() {
        use egui::{Key, Modifiers};
        assert_eq!(menu_shortcut(Key::F10, Modifiers::NONE), Some(None));
        assert_eq!(menu_shortcut(Key::F, Modifiers::ALT), Some(Some(0)));
        assert_eq!(menu_shortcut(Key::V, Modifiers::ALT), Some(Some(5)));
        // Plain F is fullscreen, Ctrl+Alt is AltGr text entry, Shift+F10 is not menu access.
        assert_eq!(menu_shortcut(Key::F, Modifiers::NONE), None);
        assert_eq!(
            menu_shortcut(Key::F, Modifiers::ALT | Modifiers::CTRL),
            None
        );
        assert_eq!(menu_shortcut(Key::F10, Modifiers::SHIFT), None);
        assert_eq!(menu_shortcut(Key::Q, Modifiers::ALT), None);
    }
}

#[path = "app_ui.rs"]
mod view;

#[path = "app_queue.rs"]
mod library;
use library::{EARLY_LOOKUP, Library};
use media_player::persistence::Request;

#[path = "app_features.rs"]
mod features;
use features::Features;

#[path = "app_online.rs"]
mod online;
use online::OnlineState;

#[path = "app_subtitles.rs"]
mod subtitle_search;
use subtitle_search::SubtitleSearch;

#[path = "app_home.rs"]
mod home;
use home::Pictures;

#[path = "app_window.rs"]
mod window;
use window::WindowState;
#[path = "app_effects.rs"]
mod effects_view;
use effects_view::Effects;

#[path = "interface_probe.rs"]
mod probe;
pub use probe::InterfaceProbe;
