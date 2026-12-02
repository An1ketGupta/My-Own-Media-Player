//! Explicit developer-only interface exercises. Normal sessions schedule no probe timers/readback.
use super::FoundationApp;
use crate::ui::Action;
use eframe::egui;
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
    Stop,
    Close,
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
            records: Vec::new(),
            captures: Arc::new(Mutex::new(Vec::new())),
        })
    }
    pub fn tick(&mut self, app: &mut FoundationApp, ctx: &egui::Context) {
        let elapsed = self.started.elapsed().as_secs_f64();
        if let Some(step) = self.script.steps.get(self.index)
            && elapsed >= step.at
        {
            match &step.action {
                    Operation::Key { key, ctrl, shift } => {
                        let modifiers = egui::Modifiers { ctrl: *ctrl, command: *ctrl, shift: *shift, ..Default::default() };
                        let key = key_value(key).expect("validated probe key");
                        self.input.push(egui::Event::ModifiersChanged(modifiers));
                        for pressed in [true, false] { self.input.push(egui::Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers }); }
                    }
                    Operation::Open { path } => app.actions.push(Action::Open(path.clone())),
                    Operation::Capture { name } => {
                        self.records.push(serde_json::json!({"name":format!("capture:{name}"),"viewport":[ctx.viewport_rect().width(),ctx.viewport_rect().height()],"layout":[self.viewport_size.x,self.viewport_size.y],"pixels_per_point":ctx.pixels_per_point()}));
                        let captures = self.captures.clone(); let name = name.clone();
                        ctx.request_screenshot(move |image| { if let Ok(mut captures) = captures.lock() { captures.push((name, image)); } });
                    }
                    Operation::Record { name } => self.records.push(serde_json::json!({"name":name,"seconds":elapsed,"ui_frames":app.ui_frames,"phase":format!("{:?}",app.snapshot.state.phase),"paused":app.snapshot.state.paused,"position":app.snapshot.state.position,"volume":app.snapshot.confirmed_transport.volume,"muted":app.snapshot.confirmed_transport.muted,"speed":app.snapshot.confirmed_transport.speed,"fullscreen":app.fullscreen,"settings_open":app.settings_open,"path_open":app.path_open,"video":app.snapshot.has_video,"error":app.snapshot.error})),
                    Operation::Size { width, height } => ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(egui::vec2(*width,*height))),
                    Operation::Scale { value } => ctx.set_zoom_factor(*value),
                    Operation::Settings => app.toggle_panel(crate::ui::Panel::Settings),
                    Operation::Path => app.toggle_panel(crate::ui::Panel::Path),
                    Operation::Speed { value } => app.actions.push(Action::Speed(*value)),
                    Operation::Stop => app.actions.push(Action::Stop),
                    Operation::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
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
            let report = serde_json::json!({"completed_steps":self.index,"expected_steps":self.script.steps.len(),"ui_frames":frames,"records":self.records,"captures":captures_info});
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
        _ => return None,
    })
}
