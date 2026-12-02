//! Explicit developer-only interface exercises. Normal sessions schedule no probe timers/readback.
use super::FoundationApp;
use crate::ui::Action;
use eframe::egui;
use media_player::queue::{EntryId, Repeat};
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
}
impl InterfaceProbe {
    pub fn read(path: &Path) -> Result<Self, Box<dyn std::error::Error>> {
        let script: Script = serde_json::from_slice(&std::fs::read(path)?)?;
        let mut previous = 0.0;
        if script.steps.len() > 256 {
            return Err("Too many interface steps".into());
        }
        for step in &script.steps {
            if !step.at.is_finite() || step.at < previous || step.at > 180.0 {
                return Err("Invalid step time".into());
            }
            previous = step.at;
            match &step.action {
                Operation::Key { key, .. } if key_value(key).is_none() => {
                    return Err("Unknown probe key".into());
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
            records: Vec::new(),
            captures: Arc::new(Mutex::new(Vec::new())),
        })
    }
    pub fn tick(&mut self, app: &mut FoundationApp, ctx: &egui::Context) {
        let elapsed = self.started.elapsed().as_secs_f64();
        // Injected events reach egui in the next frame and are handled after this tick. When
        // frames stall, delayed steps would otherwise run before the earlier input is handled.
        if !self.input.is_empty() || self.settle > 0 {
            self.settle = self.settle.saturating_sub(u8::from(self.input.is_empty()));
            ctx.request_repaint();
            return;
        }
        // A minimized window skips the UI pass, so injected input would be lost. The shared
        // desktop can minimize this developer window; restore it before any step (bounded).
        if let Some(step) = self.script.steps.get(self.index)
            && elapsed >= step.at
            && elapsed < step.at + 3.0
            && ctx.input(|i| i.viewport().minimized == Some(true))
        {
            if self.restoring_since.is_none() {
                self.restoring_since = Some(elapsed);
                self.restores += 1;
            }
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.request_repaint_after(Duration::from_millis(100));
            return;
        }
        self.restoring_since = None;
        if let Some(step) = self.script.steps.get(self.index)
            && elapsed >= step.at
        {
            if matches!(
                step.action,
                Operation::Key { .. } | Operation::Pointer { .. }
            ) {
                self.settle = 1;
            }
            match &step.action {
                    Operation::Key { key, ctrl, shift } => {
                        let modifiers = egui::Modifiers { ctrl: *ctrl, command: *ctrl, shift: *shift, ..Default::default() };
                        let key = key_value(key).expect("validated probe key");
                        self.input.push(egui::Event::ModifiersChanged(modifiers));
                        for pressed in [true, false] { self.input.push(egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers }); }
                    }
                    Operation::Open { path } => app.actions.push(Action::Open(path.clone())),
                    // A minimized/zero-sized framebuffer cannot be read back. On a shared desktop,
                    // restore this developer window and retry for 3 s before recording a skip.
                    Operation::Capture { name } if ctx.input(|i| i.viewport().minimized == Some(true)) || ctx.viewport_rect().width() < 1.0 || ctx.viewport_rect().height() < 1.0 => {
                        if elapsed < step.at + 3.0 {
                            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                            ctx.request_repaint_after(Duration::from_millis(100));
                            return;
                        }
                        self.records.push(serde_json::json!({"name":format!("capture-skipped:{name}"),"viewport":[ctx.viewport_rect().width(),ctx.viewport_rect().height()]}));
                    }
                    Operation::Capture { name } => {
                        self.records.push(serde_json::json!({"name":format!("capture:{name}"),"viewport":[ctx.viewport_rect().width(),ctx.viewport_rect().height()],"layout":[self.viewport_size.x,self.viewport_size.y],"pixels_per_point":ctx.pixels_per_point()}));
                        let captures = self.captures.clone(); let name = name.clone();
                        ctx.request_screenshot(move |image| { if let Ok(mut captures) = captures.lock() { captures.push((name, image)); } });
                    }
                    Operation::Record { name } => self.records.push(serde_json::json!({"name":name,"seconds":elapsed,"ui_frames":app.ui_frames,"phase":format!("{:?}",app.snapshot.state.phase),"paused":app.snapshot.state.paused,"position":app.snapshot.state.position,"volume":app.snapshot.confirmed_transport.volume,"muted":app.snapshot.confirmed_transport.muted,"speed":app.snapshot.confirmed_transport.speed,"fullscreen":app.fullscreen,"settings_open":app.settings_open,"path_open":app.path_open,"video":app.snapshot.has_video,"error":app.snapshot.error,"warning":app.warning,"preference_error":app.preference_error,"notice":app.notice.as_ref().map(|(text,_)|text),"subtitle_delay":app.snapshot.subtitle_delay,"tracks":app.snapshot.tracks.iter().map(|t|serde_json::json!({"id":t.id,"kind":format!("{:?}",t.kind),"label":t.label(),"selected":t.selected,"external":t.info.external,"codec":t.info.codec})).collect::<Vec<_>>(),"media":app.snapshot.state.media.as_ref().and_then(|p|p.file_name()).map(|n|n.to_string_lossy().into_owned()),"duration":app.snapshot.state.duration,"queue":app.library.queue.entries().iter().map(|e|serde_json::json!({"name":e.path.file_name().map(|n|n.to_string_lossy().into_owned()),"failed":e.failed,"active":app.library.queue.active()==Some(e.id)})).collect::<Vec<_>>(),"repeat":app.library.queue.repeat().as_str(),"queue_open":app.library.queue_open,"resumed":app.library.resumed.map(|(_,s,_)|s),"recent":app.library.recent.iter().map(|r|r.path.file_name().map(|n|n.to_string_lossy().into_owned())).collect::<Vec<_>>(),"playlists":app.library.playlists.iter().map(|p|serde_json::json!({"name":p.name,"entries":p.entries})).collect::<Vec<_>>(),"history":app.library.history_enabled,"resume_video":app.library.resume_video,"storage_started":app.library.started,"transport_volume":app.transport.volume,"reduced_motion":app.reduced_motion,"software":app.software})),
                    Operation::Size { width, height } => ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(*width,*height))),
                    Operation::Scale { value } => ctx.set_zoom_factor(*value),
                    Operation::Settings => app.toggle_panel(crate::ui::Panel::Settings),
                    Operation::Path => app.toggle_panel(crate::ui::Panel::Path),
                    Operation::Speed { value } => app.actions.push(Action::Speed(*value)),
                    Operation::OpenWith { path, subtitles } => app.actions.push(Action::OpenWithSubtitles(path.clone(), subtitles.clone())),
                    Operation::Subtitle { path } => app.actions.push(Action::AddSubtitle(path.clone())),
                    Operation::Delay { delta, reset } => app.actions.push(if *reset { Action::ResetSubtitleDelay } else { Action::SubtitleDelay(*delta) }),
                    Operation::Track { kind, index } => {
                        let kind = if kind == "audio" { TrackKind::Audio } else { TrackKind::Subtitle };
                        let id = app.snapshot.tracks.iter().filter(|t| t.kind == kind).nth(index.saturating_sub(1)).map(|t| t.id);
                        // Index 0 means Off; an unmatched index sends an unknown ID to exercise rejection.
                        app.actions.push(Action::SelectTrack(kind, if *index == 0 { None } else { Some(id.unwrap_or(9999)) }));
                    }
                    Operation::Preferences { mode, subtitle_languages, audio_languages } => {
                        app.preferences.subtitle_mode = match mode.as_str() { "off" => SubtitleMode::Off, "always" => SubtitleMode::Always, _ => SubtitleMode::Auto };
                        app.subtitle_languages = subtitle_languages.clone();
                        app.audio_languages = audio_languages.clone();
                        app.apply_preferences();
                    }
                    Operation::Stop => app.actions.push(Action::Stop),
                    Operation::Pointer { x, y, click } => {
                        let pos = egui::pos2(*x, *y);
                        self.input.push(egui::Event::PointerMoved(pos));
                        if *click {
                            for pressed in [true, false] { self.input.push(egui::Event::PointerButton { pos, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE }); }
                        }
                    }
                    Operation::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                    Operation::PlayFiles { paths } => app.actions.push(Action::PlayFiles(paths.clone(), Vec::new())),
                    Operation::AddFiles { paths } => app.actions.push(Action::AddFiles(paths.clone())),
                    Operation::Drop { paths } => app.route_paths(paths.clone(), ctx),
                    Operation::Seek { seconds } => app.actions.push(Action::Seek(*seconds)),
                    Operation::Repeat { mode } => app.actions.push(Action::SetRepeat(Repeat::parse(mode).unwrap_or_default())),
                    Operation::Select { index } | Operation::Remove { index } | Operation::Move { index, .. } => {
                        let id = app.library.queue.entries().get(index.saturating_sub(1)).map(|e| e.id).unwrap_or(EntryId(u64::MAX));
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
                        let id = app.library.playlists.iter().find(|p| &p.name == name).map_or(-1, |p| p.id);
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
            let report = serde_json::json!({"completed_steps":self.index,"expected_steps":self.script.steps.len(),"ui_frames":frames,"window_restores":self.restores,"records":self.records,"captures":captures_info});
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
        _ => return None,
    })
}
