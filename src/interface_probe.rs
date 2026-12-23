//! Explicit developer-only interface exercises. Normal sessions schedule no probe timers/readback.
use super::FoundationApp;
use crate::ui::Action;
use eframe::egui;
use media_player::adjust;
use media_player::effects;
use media_player::persistence::BookmarkChange;
use media_player::queue::{EntryId, Repeat, SortBy};
use media_player::shortcuts::Command;
use media_player::tracks::{SubtitleMode, TrackKind};
use serde::Deserialize;
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

#[derive(Deserialize)]
struct Script {
    output: PathBuf,
    steps: Vec<Step>,
}
#[derive(Deserialize)]
struct Step {
    at: f64,
    /// M5 timing: what completes this step's latency sample (see `Measure`).
    #[serde(default)]
    measure: Option<Measure>,
    #[serde(default)]
    label: Option<String>,
    #[serde(flatten)]
    action: Operation,
}
#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
enum Operation {
    Key {
        key: String,
        #[serde(default)]
        ctrl: bool,
        #[serde(default)]
        shift: bool,
        #[serde(default)]
        alt: bool,
        /// Send the press without its release, as while a key is held.
        #[serde(default)]
        held: bool,
    },
    /// Run a shortcut command by its settings name.
    Command {
        id: String,
    },
    /// Open the jump panel, type this time and confirm.
    Jump {
        text: String,
    },
    SubtitleStyle {
        scale: f64,
        font: String,
        color: String,
        encoding: String,
    },
    AudioDevice {
        name: String,
    },
    /// Start recording a shortcut; the next `key` step supplies it.
    RecordShortcut {
        id: String,
        #[serde(default)]
        global: bool,
    },
    GlobalShortcuts {
        enabled: bool,
    },
    Language {
        code: String,
    },
    CheckUpdates,
    OpenDownloadPage,
    /// One step of the subtitle search panel with its typed values.
    FindSubtitles {
        step: String,
        #[serde(default)]
        values: Vec<String>,
    },
    FindCover,
    /// Set the saved choices for automatic lookups.
    Automatic {
        #[serde(default)]
        updates: bool,
        #[serde(default)]
        covers: bool,
    },
    Information,
    /// Picture values not covered by commands. Missing ones return to normal.
    Picture {
        #[serde(default)]
        colors: [i32; 5],
        #[serde(default)]
        turns: u8,
        #[serde(default)]
        flip: [bool; 2],
        #[serde(default)]
        sharpen: u8,
        #[serde(default)]
        denoise: u8,
        #[serde(default)]
        smooth: bool,
    },
    /// Sound settings written as the `[sound]` section of the settings file.
    Sound {
        settings: String,
    },
    FileSound {
        stereo: String,
        #[serde(default)]
        semitones: i32,
    },
    /// Rename the n-th bookmark (1-based), or delete it without a name.
    Bookmark {
        index: usize,
        #[serde(default)]
        name: Option<String>,
    },
    ShortcutsPanel,
    Sort {
        by: String,
    },
    Search {
        text: String,
    },
    /// Text typed into whatever has keyboard focus.
    Type {
        text: String,
    },
    Open {
        path: PathBuf,
    },
    Capture {
        name: String,
    },
    Record {
        name: String,
    },
    Size {
        width: f32,
        height: f32,
    },
    Scale {
        value: f32,
    },
    Settings,
    Path,
    Speed {
        value: f64,
    },
    /// Open media with explicit subtitles, as a drop of both would.
    OpenWith {
        path: PathBuf,
        subtitles: Vec<PathBuf>,
    },
    Subtitle {
        path: PathBuf,
    },
    /// Relative subtitle delay in seconds, or a reset with `reset: true`.
    Delay {
        #[serde(default)]
        delta: f64,
        #[serde(default)]
        reset: bool,
    },
    /// Select the n-th observed track of a kind (1-based), or subtitles off with 0.
    Track {
        kind: String,
        index: usize,
    },
    Preferences {
        mode: String,
        #[serde(default)]
        subtitle_languages: String,
        #[serde(default)]
        audio_languages: String,
    },
    /// Move the pointer to logical coordinates; `click` also presses and releases there.
    Pointer {
        x: f32,
        y: f32,
        #[serde(default)]
        click: bool,
        /// Press without releasing, to start a drag with the next `pointer` step.
        #[serde(default)]
        hold: bool,
    },
    TrayIcon {
        enabled: bool,
    },
    Maximize {
        on: bool,
    },
    Stop,
    Close,
    /// M4: replace the queue with these files and play the first.
    PlayFiles {
        paths: Vec<PathBuf>,
    },
    AddFiles {
        paths: Vec<PathBuf>,
    },
    /// Route paths exactly as a file drop would.
    Drop {
        paths: Vec<PathBuf>,
    },
    Seek {
        seconds: f64,
    },
    Repeat {
        mode: String,
    },
    /// 1-based queue position.
    Select {
        index: usize,
    },
    Remove {
        index: usize,
    },
    Move {
        index: usize,
        to: usize,
    },
    Import {
        path: PathBuf,
    },
    Export {
        path: PathBuf,
    },
    SavePlaylist {
        name: String,
    },
    LoadPlaylist {
        name: String,
    },
    History {
        enabled: bool,
        #[serde(default = "enabled")]
        resume: bool,
    },
    ClearHistory,
    StartOver,
    PlayQueue,
}
/// Completion conditions for a timed step. `Frame` uses the render-submission time of the first
/// new video frame after the step; the others use the end of the first UI pass that painted the
/// observed state. Neither includes compositor or display latency.
#[derive(Clone, Copy, Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Measure {
    Frame,
    Paused,
    Volume,
    Ready,
    Painted,
}
struct Pending {
    step: usize,
    label: Option<String>,
    measure: Measure,
    issued: Instant,
    paused: bool,
    volume: f64,
    loads: u64,
    met: bool,
}
const MEASURE_TIMEOUT: Duration = Duration::from_secs(10);
fn unix_ms() -> Option<u128> {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .ok()
        .map(|d| d.as_millis())
}
fn enabled() -> bool {
    true
}
type Captures = Arc<Mutex<Vec<(String, Arc<egui::ColorImage>)>>>;
pub struct InterfaceProbe {
    pub(super) input: Vec<egui::Event>,
    pub(super) viewport_size: egui::Vec2,
    script: Script,
    started: Instant,
    index: usize,
    records: Vec<serde_json::Value>,
    captures: Captures,
    /// Frames to wait after injected input so the next step observes its handling.
    settle: u8,
    restoring_since: Option<f64>,
    /// Times the window was found minimized before a step and restored.
    restores: u32,
    pending: Vec<Pending>,
    timings: Vec<serde_json::Value>,
    created_unix_ms: Option<u128>,
    /// Wall clock at the end of the first painted UI pass with the engine ready.
    ready_unix_ms: Option<u128>,
}
impl InterfaceProbe {
    pub fn read(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let script: Script = serde_json::from_slice(&std::fs::read(path)?)?;
        let mut previous = 0.0;
        if script.steps.len() > 256 {
            return Err("Too many interface steps".into());
        }
        for step in &script.steps {
            if !step.at.is_finite() || step.at < previous || step.at > 3900.0 {
                return Err("Invalid step time".into());
            }
            previous = step.at;
            match &step.action {
                Operation::Key { key, .. } if key_value(key).is_none() => {
                    return Err("Unknown probe key".into());
                }
                Operation::Command { id } | Operation::RecordShortcut { id, .. }
                    if Command::parse(id).is_none() =>
                {
                    return Err("Unknown probe command".into());
                }
                Operation::Capture { name }
                    if name.is_empty()
                        || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') =>
                {
                    return Err("Invalid capture name".into());
                }
                Operation::Scale { value }
                    if !value.is_finite() || !(1.0..=2.0).contains(value) =>
                {
                    return Err("Invalid scale".into());
                }
                Operation::Size { width, height }
                    if !width.is_finite()
                        || !height.is_finite()
                        || !(640.0..=1920.0).contains(width)
                        || !(400.0..=1080.0).contains(height) =>
                {
                    return Err("Invalid size".into());
                }
                _ => {}
            }
        }
        std::fs::create_dir(&script.output)?;
        Ok(Self {
            input: Vec::new(),
            viewport_size: egui::Vec2::ZERO,
            script,
            started: Instant::now(),
            index: 0,
            settle: 0,
            restoring_since: None,
            restores: 0,
            pending: Vec::new(),
            timings: Vec::new(),
            created_unix_ms: unix_ms(),
            ready_unix_ms: None,
            records: Vec::new(),
            captures: Arc::new(Mutex::new(Vec::new())),
        })
    }
    pub fn tick(&mut self, app: &mut FoundationApp, ctx: &egui::Context) {
        self.observe(app, ctx);
        let elapsed = self.started.elapsed().as_secs_f64();
        // Injected events reach egui in the next frame and are handled after this tick. When
        // frames stall, delayed steps would otherwise run before the earlier input is handled.
        if !self.input.is_empty() || self.settle > 0 {
            self.settle = self.settle.saturating_sub(u8::from(self.input.is_empty()));
            ctx.request_repaint();
            return;
        }
        // A minimized window skips the UI pass and every video frame, so injected input would be
        // lost and the engine counts the frames as dropped. The shared desktop can minimize this
        // developer window; restore it as soon as that is seen, not only when the next step is
        // due (steps can be a minute apart). Each attempt is bounded to 3 s.
        if ctx.input(|i| i.viewport().minimized == Some(true))
            && self
                .restoring_since
                .is_none_or(|since| elapsed - since < 3.0)
        {
            if self.restoring_since.is_none() {
                self.restoring_since = Some(elapsed);
                self.restores += 1;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        if ctx.input(|i| i.viewport().minimized != Some(true)) {
            self.restoring_since = None;
        }
        if let Some(step) = self.script.steps.get(self.index)
            && elapsed >= step.at
        {
            if matches!(
                step.action,
                Operation::Key { .. } | Operation::Pointer { .. } | Operation::Type { .. }
            ) {
                self.settle = 1;
            }
            if let Some(measure) = step.measure {
                self.pending.push(Pending {
                    step: self.index,
                    label: step.label.clone(),
                    measure,
                    issued: Instant::now(),
                    paused: app.snapshot.state.paused,
                    volume: app.transport.volume,
                    loads: app.snapshot.loads,
                    met: false,
                });
                ctx.request_repaint();
            }
            match &step.action {
                Operation::Key {
                    key,
                    ctrl,
                    shift,
                    alt,
                    held,
                } => {
                    let modifiers = egui::Modifiers {
                        ctrl: *ctrl,
                        command: *ctrl,
                        shift: *shift,
                        alt: *alt,
                        ..Default::default()
                    };
                    let key = key_value(key).expect("validated probe key");
                    self.input.push(egui::Event::ModifiersChanged(modifiers));
                    for pressed in [true, false].into_iter().take(2 - usize::from(*held)) {
                        self.input.push(egui::Event::Key {
                            key,
                            physical_key: Some(key),
                            pressed,
                            repeat: false,
                            modifiers,
                        });
                    }
                }
                Operation::Type { text } => self.input.push(egui::Event::Text(text.clone())),
                Operation::Command { id } => {
                    let command = Command::parse(id).expect("validated command");
                    let action = app.command_action(command);
                    app.actions.push(action);
                }
                Operation::Jump { text } => {
                    if !app.features.jump_open {
                        app.toggle_panel(crate::ui::Panel::Jump);
                    }
                    app.type_jump(text);
                    app.jump(ctx);
                }
                Operation::SubtitleStyle {
                    scale,
                    font,
                    color,
                    encoding,
                } => {
                    let named = |list: Vec<&'static str>, name: &str| {
                        list.into_iter().find(|n| *n == name).unwrap_or_default()
                    };
                    app.features.style = adjust::SubtitleStyle {
                        scale: *scale,
                        font: Some(font.clone()).filter(|font| !font.is_empty()),
                        color: named(adjust::SUBTITLE_COLORS.iter().map(|c| c.0).collect(), color),
                        encoding: named(
                            adjust::SUBTITLE_ENCODINGS.iter().map(|e| e.0).collect(),
                            encoding,
                        ),
                    };
                }
                Operation::AudioDevice { name } => app.features.audio_device = name.clone(),
                Operation::RecordShortcut { id, global } => {
                    app.features.recording =
                        Some((Command::parse(id).expect("validated command"), *global));
                }
                Operation::GlobalShortcuts { enabled } => app.features.global_shortcuts = *enabled,
                Operation::Sort { by } => {
                    app.actions
                        .push(Action::Feature(crate::ui::Feature::SortQueue(
                            match by.as_str() {
                                "name" => SortBy::Name,
                                "reversed" => SortBy::NameReversed,
                                "folder" => SortBy::Folder,
                                _ => SortBy::Type,
                            },
                        )))
                }
                Operation::Search { text } => app.library.search = text.clone(),
                Operation::Language { code } => {
                    app.set_language(media_player::i18n::Language::parse(code));
                }
                Operation::CheckUpdates => app.check_for_updates(false, ctx),
                Operation::OpenDownloadPage => app.open_download_page(ctx),
                Operation::FindSubtitles { step, values } => app.probe_subtitles(step, values, ctx),
                Operation::FindCover => app.find_cover(true, ctx),
                Operation::Automatic { updates, covers } => {
                    app.online.check_updates = *updates;
                    app.online.find_art = *covers;
                }
                Operation::Information => app.toggle_panel(crate::ui::Panel::Information),
                Operation::Picture {
                    colors: [brightness, contrast, saturation, hue, gamma],
                    turns,
                    flip,
                    sharpen,
                    denoise,
                    smooth,
                } => {
                    let picture = adjust::Picture {
                        colors: adjust::Colors {
                            brightness: *brightness,
                            contrast: *contrast,
                            saturation: *saturation,
                            hue: *hue,
                            gamma: *gamma,
                        },
                        turns: *turns,
                        flip_horizontal: flip[0],
                        flip_vertical: flip[1],
                        sharpen: *sharpen,
                        denoise: *denoise,
                        smooth_bands: *smooth,
                        ..adjust::Picture::default()
                    };
                    app.request_picture(picture);
                }
                Operation::Sound { settings } => {
                    let text = format!("schema_version = 1\n[sound]\n{settings}\n");
                    match media_player::preferences::parse(&text) {
                        Ok(loaded) => app.effects.sound = loaded.preferences.sound,
                        Err(_) => tracing::warn!("probe_sound_rejected"),
                    }
                }
                Operation::FileSound { stereo, semitones } => {
                    let mode = effects::StereoMode::NAMES
                        .iter()
                        .find(|(name, _)| name == stereo);
                    let sound = effects::FileSound {
                        stereo: mode.map(|(_, mode)| *mode).unwrap_or_default(),
                        semitones: *semitones,
                    };
                    app.actions
                        .push(Action::Feature(crate::ui::Feature::FileSound(
                            sound,
                            String::new(),
                        )));
                }
                Operation::Bookmark { index, name } => {
                    let id = app
                        .bookmarks()
                        .get(index.saturating_sub(1))
                        .map_or(-1, |b| b.id);
                    app.change_bookmark(match name {
                        Some(name) => BookmarkChange::Rename {
                            id,
                            name: name.clone(),
                        },
                        None => BookmarkChange::Delete(id),
                    });
                }
                Operation::ShortcutsPanel => app.toggle_panel(crate::ui::Panel::Help),
                Operation::Open { path } => app.actions.push(Action::Open(path.clone())),
                // A minimized/zero-sized framebuffer cannot be read back. On a shared desktop,
                // restore this developer window and retry for 3 s before recording a skip.
                Operation::Capture { name }
                    if ctx.input(|i| i.viewport().minimized == Some(true))
                        || ctx.viewport_rect().width() < 1.0
                        || ctx.viewport_rect().height() < 1.0 =>
                {
                    if elapsed < step.at + 3.0 {
                        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                        ctx.request_repaint_after(Duration::from_millis(100));
                        return;
                    }
                    self.records.push(serde_json::json!({"name":format!("capture-skipped:{name}"),"viewport":[ctx.viewport_rect().width(),ctx.viewport_rect().height()]}));
                }
                Operation::Capture { name } => {
                    self.records.push(serde_json::json!({"name":format!("capture:{name}"),"viewport":[ctx.viewport_rect().width(),ctx.viewport_rect().height()],"layout":[self.viewport_size.x,self.viewport_size.y],"pixels_per_point":ctx.pixels_per_point()}));
                    let captures = self.captures.clone();
                    let name = name.clone();
                    ctx.request_screenshot(move |image| {
                        if let Ok(mut captures) = captures.lock() {
                            captures.push((name, image));
                        }
                    });
                }
                Operation::Record { name } => {
                    self.records.push(serde_json::json!({"name":name,"seconds":elapsed,"ui_frames":app.ui_frames,"phase":format!("{:?}",app.snapshot.state.phase),"paused":app.snapshot.state.paused,"position":app.snapshot.state.position,"volume":app.snapshot.confirmed_transport.volume,"muted":app.snapshot.confirmed_transport.muted,"speed":app.snapshot.confirmed_transport.speed,"fullscreen":app.fullscreen,"settings_open":app.settings_open,"path_open":app.path_open,"video":app.snapshot.has_video,"error":app.snapshot.error,"warning":app.warning,"preference_error":app.preference_error,"notice":app.notice.as_ref().map(|(text,_)|text),"subtitle_delay":app.snapshot.subtitle_delay,"tracks":app.snapshot.tracks.iter().map(|t|serde_json::json!({"id":t.id,"kind":format!("{:?}",t.kind),"label":t.label(),"selected":t.selected,"external":t.info.external,"codec":t.info.codec})).collect::<Vec<_>>(),"media":app.snapshot.state.media.as_ref().and_then(|p|p.file_name()).map(|n|n.to_string_lossy().into_owned()),"duration":app.snapshot.state.duration,"queue":app.library.queue.entries().iter().map(|e|serde_json::json!({"name":e.path.file_name().map(|n|n.to_string_lossy().into_owned()),"failed":e.failed,"active":app.library.queue.active()==Some(e.id)})).collect::<Vec<_>>(),"repeat":app.library.queue.repeat().as_str(),"queue_open":app.library.queue_open,"resumed":app.library.resumed.map(|(_,s,_)|s),"recent":app.library.recent.iter().map(|r|r.path.file_name().map(|n|n.to_string_lossy().into_owned())).collect::<Vec<_>>(),"playlists":app.library.playlists.iter().map(|p|serde_json::json!({"name":p.name,"entries":p.entries})).collect::<Vec<_>>(),"history":app.library.history_enabled,"resume_video":app.library.resume_video,"storage_started":app.library.started,"transport_volume":app.transport.volume,"reduced_motion":app.reduced_motion,"software":app.software,"decoder":app.snapshot.decoder,"renders":app.surface.as_ref().map(|s|s.frames.load(std::sync::atomic::Ordering::Relaxed)),"new_frames":app.surface.as_ref().map(|s|s.new_frames.load(std::sync::atomic::Ordering::Relaxed)),"frame_counters":app.snapshot.frame_counters.map(|c|serde_json::json!({"dropped":c.dropped,"decoder_dropped":c.decoder_dropped,"delayed":c.delayed})),"av_offset":app.snapshot.av_offset,"video_codec":app.snapshot.video_codec,"unix_ms":unix_ms()}));
                    // Restores so far: a run whose count grows was hidden for part of it.
                    if let Some(last) = self.records.last_mut() {
                        last["window_restores"] = self.restores.into();
                        last["features"] = app.feature_record();
                        last["features"]["online"] = app.online_record();
                        last["features"]["subtitle_search"] = app.subtitle_search_record();
                        last["focus"] = ctx
                            .memory(|m| m.focused())
                            .and_then(|id| ctx.read_response(id))
                            .map(|r| [r.rect.min.x, r.rect.min.y, r.rect.max.x, r.rect.max.y])
                            .into();
                        last["window"] = ctx.input(|i| {
                            let v = i.viewport();
                            serde_json::json!({
                                "outer": v.outer_rect.map(|r| [r.min.x, r.min.y, r.max.x, r.max.y]),
                                "inner": v.inner_rect.map(|r| [r.width(), r.height()]),
                                "scale": v.native_pixels_per_point,
                                "maximized": v.maximized,
                                "minimized": v.minimized,
                            })
                        });
                    }
                }
                Operation::Size { width, height } => ctx.send_viewport_cmd(
                    egui::ViewportCommand::InnerSize(egui::vec2(*width, *height)),
                ),
                Operation::Scale { value } => ctx.set_zoom_factor(*value),
                Operation::Settings => app.toggle_panel(crate::ui::Panel::Settings),
                Operation::Path => app.toggle_panel(crate::ui::Panel::Path),
                Operation::Speed { value } => app.actions.push(Action::Speed(*value)),
                Operation::OpenWith { path, subtitles } => app
                    .actions
                    .push(Action::OpenWithSubtitles(path.clone(), subtitles.clone())),
                Operation::Subtitle { path } => app.actions.push(Action::AddSubtitle(path.clone())),
                Operation::Delay { delta, reset } => app.actions.push(if *reset {
                    Action::ResetSubtitleDelay
                } else {
                    Action::SubtitleDelay(*delta)
                }),
                Operation::Track { kind, index } => {
                    let kind = if kind == "audio" {
                        TrackKind::Audio
                    } else {
                        TrackKind::Subtitle
                    };
                    let id = app
                        .snapshot
                        .tracks
                        .iter()
                        .filter(|t| t.kind == kind)
                        .nth(index.saturating_sub(1))
                        .map(|t| t.id);
                    // Index 0 means Off; an unmatched index sends an unknown ID to exercise rejection.
                    app.actions.push(Action::SelectTrack(
                        kind,
                        if *index == 0 {
                            None
                        } else {
                            Some(id.unwrap_or(9999))
                        },
                    ));
                }
                Operation::Preferences {
                    mode,
                    subtitle_languages,
                    audio_languages,
                } => {
                    app.preferences.subtitle_mode = match mode.as_str() {
                        "off" => SubtitleMode::Off,
                        "always" => SubtitleMode::Always,
                        _ => SubtitleMode::Auto,
                    };
                    app.subtitle_languages = subtitle_languages.clone();
                    app.audio_languages = audio_languages.clone();
                    app.apply_preferences();
                }
                Operation::TrayIcon { enabled } => app.window.tray_icon = *enabled,
                Operation::Maximize { on } => {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(*on));
                }
                Operation::Stop => app.actions.push(Action::Stop),
                Operation::Pointer { x, y, click, hold } => {
                    let pos = egui::pos2(*x, *y);
                    self.input.push(egui::Event::PointerMoved(pos));
                    if *click || *hold {
                        let states: &[bool] = if *hold { &[true] } else { &[true, false] };
                        for &pressed in states {
                            self.input.push(egui::Event::PointerButton {
                                pos,
                                button: egui::PointerButton::Primary,
                                pressed,
                                modifiers: egui::Modifiers::NONE,
                            });
                        }
                    }
                }
                Operation::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                Operation::PlayFiles { paths } => app
                    .actions
                    .push(Action::PlayFiles(paths.clone(), Vec::new())),
                Operation::AddFiles { paths } => app.actions.push(Action::AddFiles(paths.clone())),
                Operation::Drop { paths } => app.route_paths(paths.clone(), ctx),
                Operation::Seek { seconds } => app.actions.push(Action::Seek(*seconds)),
                Operation::Repeat { mode } => app
                    .actions
                    .push(Action::SetRepeat(Repeat::parse(mode).unwrap_or_default())),
                Operation::Select { index }
                | Operation::Remove { index }
                | Operation::Move { index, .. } => {
                    let id = app
                        .library
                        .queue
                        .entries()
                        .get(index.saturating_sub(1))
                        .map(|e| e.id)
                        .unwrap_or(EntryId(u64::MAX));
                    app.actions.push(match &step.action {
                        Operation::Select { .. } => Action::SelectEntry(id),
                        Operation::Move { to, .. } => Action::MoveEntry(id, to.saturating_sub(1)),
                        _ => Action::RemoveEntry(id),
                    });
                }
                Operation::Import { path } => app.actions.push(Action::Import(path.clone())),
                Operation::Export { path } => app.actions.push(Action::Export(path.clone())),
                Operation::SavePlaylist { name } => {
                    app.library.playlist_name = name.clone();
                    app.actions.push(Action::SavePlaylist(false));
                }
                Operation::LoadPlaylist { name } => {
                    let id = app
                        .library
                        .playlists
                        .iter()
                        .find(|p| &p.name == name)
                        .map_or(-1, |p| p.id);
                    app.actions.push(Action::LoadPlaylist(id));
                }
                Operation::History { enabled, resume } => {
                    app.set_history(*enabled);
                    app.library.resume_video = *resume;
                }
                Operation::ClearHistory => app.clear_history(),
                Operation::StartOver => app.actions.push(Action::StartOver),
                Operation::PlayQueue => app.actions.push(Action::PlayQueue),
            }
            self.index += 1;
        }
        if !self.input.is_empty() {
            ctx.request_repaint();
        }
        if let Some(step) = self.script.steps.get(self.index) {
            ctx.request_repaint_after(Duration::from_secs_f64((step.at - elapsed).max(0.0)));
        }
    }
    /// Mark state-based measures whose condition holds; frame measures complete directly.
    fn observe(&mut self, app: &FoundationApp, ctx: &egui::Context) {
        let new_frame = app.surface.as_ref().and_then(|s| s.last_new_frame());
        let mut done = Vec::new();
        for (index, pending) in self.pending.iter_mut().enumerate() {
            let condition = match pending.measure {
                Measure::Frame => {
                    if let Some(at) = new_frame.filter(|at| *at > pending.issued) {
                        done.push((index, Some(at.duration_since(pending.issued))));
                        continue;
                    }
                    false
                }
                Measure::Paused => app.snapshot.state.paused != pending.paused,
                Measure::Volume => app.transport.volume != pending.volume,
                Measure::Ready => {
                    app.snapshot.loads != pending.loads
                        && app.snapshot.state.phase == media_player::controller::Phase::Ready
                }
                Measure::Painted => self.input.is_empty(),
            };
            pending.met |= condition;
            if !pending.met && pending.issued.elapsed() > MEASURE_TIMEOUT {
                done.push((index, None));
            }
        }
        self.complete(done);
        if !self.pending.is_empty() {
            ctx.request_repaint();
        }
    }
    /// End of a UI pass: complete measures whose state was observed before this paint.
    pub fn painted(&mut self, app: &FoundationApp) {
        if self.ready_unix_ms.is_none() && app.engine_available {
            self.ready_unix_ms = unix_ms();
        }
        let now = Instant::now();
        let done = self
            .pending
            .iter()
            .enumerate()
            .filter(|(_, p)| p.met && p.measure != Measure::Frame)
            .map(|(index, p)| (index, Some(now.duration_since(p.issued))))
            .collect();
        self.complete(done);
    }
    fn complete(&mut self, done: Vec<(usize, Option<Duration>)>) {
        for (index, latency) in done.into_iter().rev() {
            let pending = self.pending.remove(index);
            self.timings.push(serde_json::json!({"step":pending.step,"label":pending.label,"measure":format!("{:?}",pending.measure).to_lowercase(),"seconds":latency.map(|d|d.as_secs_f64())}));
        }
    }
    pub fn finish(self, frames: u64) {
        let write = || -> Result<(), Box<dyn std::error::Error>> {
            let mut captures_info = Vec::new();
            if let Ok(captures) = self.captures.lock() {
                for (name, image) in captures.iter() {
                    let rgba: Vec<u8> = image.pixels().iter().flat_map(|c| c.to_array()).collect();
                    std::fs::write(self.script.output.join(format!("{name}.rgba")), rgba)?;
                    captures_info.push(serde_json::json!({"name":name,"width":image.width(),"height":image.height()}));
                }
            }
            let report = serde_json::json!({"completed_steps":self.index,"expected_steps":self.script.steps.len(),"ui_frames":frames,"window_restores":self.restores,"created_unix_ms":self.created_unix_ms,"ready_unix_ms":self.ready_unix_ms,"timings":self.timings,"unfinished_measures":self.pending.len(),"records":self.records,"captures":captures_info});
            std::fs::write(
                self.script.output.join("report.json"),
                serde_json::to_vec_pretty(&report)?,
            )?;
            Ok(())
        };
        if write().is_err() {
            tracing::warn!("interface_report_write_failed");
        }
    }
}
fn key_value(name: &str) -> Option<egui::Key> {
    Some(match name {
        "Space" => egui::Key::Space,
        "Left" => egui::Key::ArrowLeft,
        "Right" => egui::Key::ArrowRight,
        "Up" => egui::Key::ArrowUp,
        "Down" => egui::Key::ArrowDown,
        "M" => egui::Key::M,
        "F" => egui::Key::F,
        "O" => egui::Key::O,
        "Q" => egui::Key::Q,
        "Escape" => egui::Key::Escape,
        "Tab" => egui::Key::Tab,
        "Enter" => egui::Key::Enter,
        "Comma" => egui::Key::Comma,
        "OpenBracket" => egui::Key::OpenBracket,
        "CloseBracket" => egui::Key::CloseBracket,
        "L" => egui::Key::L,
        "PageUp" => egui::Key::PageUp,
        "PageDown" => egui::Key::PageDown,
        other => return egui::Key::from_name(other),
    })
}
