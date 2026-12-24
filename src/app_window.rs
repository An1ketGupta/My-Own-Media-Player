//! The mini view, the icon next to the clock and the taskbar preview buttons.
use super::*;
use media_player::engine::{
    Awake, Taskbar, TaskbarState, Tray, TrayEvent, TrayItem, TrayState, keep_awake,
};
use media_player::shortcuts::Command;

/// Content size of the mini view the first time it opens, and the smallest it can be.
const MINI_SIZE: egui::Vec2 = egui::vec2(400.0, 225.0);
pub(super) const MINI_MINIMUM: [f32; 2] = [280.0, 158.0];
/// Space between the mini view and the edges of the usable desktop.
const MARGIN: f32 = 16.0;

/// Outer position and content size of a window, in points.
type Placement = (egui::Pos2, egui::Vec2);

pub(super) struct WindowState {
    pub mini: bool,
    /// The full window when it was last neither maximized, minimized nor fullscreen.
    full: Option<Placement>,
    /// Where the mini view was when it was last closed.
    small: Option<Placement>,
    /// Maximize again when the mini view closes.
    maximized: bool,
    /// Frames to ignore while Windows applies a new placement.
    settling: u8,
    /// An edge of the window is being dragged.
    pub resizing: bool,
    /// Times the window was handed to Windows to be moved, for the developer checks.
    pub moves: u32,
    /// Setting: show an icon next to the clock.
    pub tray_icon: bool,
    /// The window was hidden from that icon.
    pub hidden: bool,
    tray: Option<Tray>,
    tray_state: TrayState,
    /// The icon could not start; do not try again until the setting changes.
    tray_failed: bool,
    taskbar: Option<Taskbar>,
    /// What playback currently keeps from turning off.
    pub awake: Awake,
}
impl WindowState {
    pub fn new(context: &eframe::CreationContext<'_>) -> Self {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        let repaint = context.egui_ctx.clone();
        let taskbar = context
            .window_handle()
            .ok()
            .and_then(|handle| match handle.as_raw() {
                RawWindowHandle::Win32(handle) => {
                    Taskbar::attach(handle.hwnd.get(), move || repaint.request_repaint())
                }
                _ => None,
            });
        Self {
            mini: false,
            full: None,
            small: None,
            maximized: false,
            settling: 0,
            resizing: false,
            moves: 0,
            tray_icon: false,
            hidden: false,
            tray: None,
            tray_state: TrayState::default(),
            tray_failed: false,
            taskbar,
            awake: Awake::Nothing,
        }
    }
    pub fn tray_shown(&self) -> bool {
        self.tray.as_ref().is_some_and(Tray::shown)
    }
    /// Take the icon next to the clock away. Windows keeps showing it when a program just ends.
    pub fn remove_tray(&mut self) {
        self.tray.take();
    }
    pub fn taskbar_shown(&self) -> bool {
        self.taskbar.as_ref().is_some_and(Taskbar::shown)
    }
}

/// Bottom right corner of `work`, for a window of `outer` size.
fn corner(work: [f32; 4], outer: egui::Vec2) -> egui::Pos2 {
    egui::pos2(
        (work[2] - outer.x - MARGIN).max(work[0]),
        (work[3] - outer.y - MARGIN).max(work[1]),
    )
}

impl FoundationApp {
    /// The mini view's layout; fullscreen always shows the normal controls.
    pub(super) fn mini(&self) -> bool {
        self.window.mini && !self.fullscreen
    }
    pub(super) fn minimum_size(&self) -> [f32; 2] {
        if self.window.mini {
            MINI_MINIMUM
        } else {
            MIN_WINDOW_SIZE
        }
    }
    fn placement(ctx: &egui::Context) -> Option<Placement> {
        ctx.input(|i| {
            let v = i.viewport();
            Some((v.outer_rect?.min, v.inner_rect?.size()))
        })
    }
    /// Remember where the full window is, so leaving the mini view restores it.
    pub(super) fn window_tick(&mut self, ctx: &egui::Context) {
        self.outside_controls(ctx);
        if self.window.settling > 0 {
            self.window.settling -= 1;
            return;
        }
        let plain = ctx.input(|i| {
            let v = i.viewport();
            ![v.maximized, v.minimized, v.fullscreen].contains(&Some(true))
        });
        if plain && !self.window.mini && !self.fullscreen {
            self.window.full = Self::placement(ctx).or(self.window.full);
        }
    }
    pub(super) fn set_mini(&mut self, mini: bool, ctx: &egui::Context) {
        use egui::ViewportCommand as Cmd;
        if mini == self.window.mini {
            return;
        }
        if self.fullscreen {
            self.fullscreen = false;
            ctx.send_viewport_cmd(Cmd::Fullscreen(false));
        }
        self.window.settling = 5;
        if mini {
            self.close_panels();
            egui::Popup::close_all(ctx);
            self.window.maximized = ctx.input(|i| i.viewport().maximized == Some(true));
            if self.window.maximized {
                ctx.send_viewport_cmd(Cmd::Maximized(false));
            }
            let target = self.window.small.or_else(|| {
                let (outer, inner, scale) = ctx.input(|i| {
                    let v = i.viewport();
                    Some((v.outer_rect?, v.inner_rect?, v.native_pixels_per_point?))
                })?;
                let center = outer.center() * scale;
                let work = media_player::engine::work_area_near(
                    center.x.round() as i32,
                    center.y.round() as i32,
                )?;
                let borders = (outer.size() - inner.size()).max(egui::Vec2::ZERO);
                let work = work.map(|v| v as f32 / scale);
                Some((corner(work, MINI_SIZE + borders), MINI_SIZE))
            });
            ctx.send_viewport_cmd(Cmd::MinInnerSize(MINI_MINIMUM.into()));
            ctx.send_viewport_cmd(Cmd::InnerSize(target.map_or(MINI_SIZE, |(_, size)| size)));
            if let Some((position, _)) = target {
                ctx.send_viewport_cmd(Cmd::OuterPosition(position));
            }
        } else {
            self.window.small = Self::placement(ctx).or(self.window.small);
            ctx.send_viewport_cmd(Cmd::MinInnerSize(MIN_WINDOW_SIZE.into()));
            if let Some((position, size)) = self.window.full {
                ctx.send_viewport_cmd(Cmd::InnerSize(size));
                ctx.send_viewport_cmd(Cmd::OuterPosition(position));
            }
            if std::mem::take(&mut self.window.maximized) {
                ctx.send_viewport_cmd(Cmd::Maximized(true));
            }
        }
        self.window.mini = mini;
        ctx.send_viewport_cmd(Cmd::WindowLevel(if mini || self.features.on_top {
            egui::WindowLevel::AlwaysOnTop
        } else {
            egui::WindowLevel::Normal
        }));
        // Monitors may have changed since the remembered placement.
        self.fit_checks = 3;
        self.fit_budget = 20;
        ctx.request_repaint();
    }

    /// Let Windows move the window while a drag that began on `handle` lasts.
    pub(super) fn drag_window(&mut self, handle: &egui::Response) {
        if handle.drag_started_by(egui::PointerButton::Primary) && !self.window.resizing {
            self.window.moves += 1;
            handle
                .ctx
                .send_viewport_cmd(egui::ViewportCommand::StartDrag);
        }
    }

    /// Bring the window back from the notification area or the taskbar.
    pub(super) fn show_window(&mut self, ctx: &egui::Context) {
        if std::mem::take(&mut self.window.hidden) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }
    /// Keep the screen on for video, and the tray icon and taskbar buttons current; carry out what was clicked there.
    fn outside_controls(&mut self, ctx: &egui::Context) {
        let phase = &self.snapshot.state.phase;
        let playing = *phase == Phase::Ready && !self.snapshot.state.paused;
        let awake = match (playing, self.snapshot.has_video) {
            (false, _) => Awake::Nothing,
            (true, false) => Awake::Computer,
            (true, true) => Awake::Screen,
        };
        if awake != self.window.awake {
            self.window.awake = awake;
            keep_awake(awake);
        }
        let can_play = matches!(phase, Phase::Ready | Phase::Ended)
            || (*phase == Phase::Empty && !self.library.queue.is_empty());
        let can_step = self.library.queue.len() > 1;
        let play = if playing { tr("Pause") } else { tr("Play") };
        if let Some(taskbar) = &self.window.taskbar {
            taskbar.update(&TaskbarState {
                playing,
                can_play,
                can_step,
                labels: [tr("Previous").into(), play.into(), tr("Next").into()],
            });
            while let Some(command) = taskbar.try_click() {
                self.actions.push(self.command_action(command));
            }
        }
        if !self.window.tray_icon {
            self.window.tray_failed = false;
            if self.window.tray.take().is_some() && self.window.hidden {
                self.show_window(ctx);
            }
            return;
        }
        let away = self.window.hidden || ctx.input(|i| i.viewport().minimized == Some(true));
        let item = |event, label: &str, enabled| TrayItem {
            event,
            label: label.to_owned(),
            enabled,
        };
        let state = TrayState {
            tip: if self.title.is_empty() {
                "Velour".into()
            } else {
                self.title.clone()
            },
            items: vec![
                item(
                    TrayEvent::ToggleWindow,
                    if away {
                        tr("Show window")
                    } else {
                        tr("Hide window")
                    },
                    true,
                ),
                item(TrayEvent::Command(Command::PlayPause), play, can_play),
                item(
                    TrayEvent::Command(Command::Previous),
                    tr("Previous"),
                    can_step,
                ),
                item(TrayEvent::Command(Command::Next), tr("Next"), can_step),
                item(TrayEvent::Command(Command::Quit), tr("Close Velour"), true),
            ],
        };
        match &self.window.tray {
            None if self.window.tray_failed => {}
            None => {
                let repaint = ctx.clone();
                match Tray::start(state.clone(), move || repaint.request_repaint()) {
                    Ok(tray) => self.window.tray = Some(tray),
                    Err(_) => {
                        self.window.tray_failed = true;
                        self.warning =
                            Some(tr("The icon next to the clock could not be shown.").into());
                    }
                }
                self.window.tray_state = state;
            }
            Some(tray) if self.window.tray_state != state => {
                tray.update(state.clone());
                self.window.tray_state = state;
            }
            Some(_) => {}
        }
        while let Some(event) = self.window.tray.as_ref().and_then(Tray::try_event) {
            match event {
                TrayEvent::ToggleWindow if away => self.show_window(ctx),
                // Only hide while there is an icon to bring the window back with.
                TrayEvent::ToggleWindow if self.window.tray_shown() => {
                    self.window.hidden = true;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
                }
                TrayEvent::ToggleWindow => {}
                TrayEvent::Command(command) => self.actions.push(self.command_action(command)),
            }
        }
    }

    /// The single row of controls in the mini view.
    pub(super) fn mini_transport(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.horizontal(|ui| {
            self.play_button(ui, 40.0);
            let queued = self.library.queue.len() > 1;
            for (icon, text, command, action) in [
                (
                    Icon::Previous,
                    tr("Previous"),
                    Command::Previous,
                    Action::Previous,
                ),
                (Icon::Next, tr("Next"), Command::Next, Action::Next),
            ] {
                let label = self.features.tip(text, command);
                if ui::icon_button(ui, icon, &label, queued).clicked() {
                    self.enqueue(action, &ctx);
                }
            }
            self.seek_bar(ui, 46.0);
            let label = self
                .features
                .tip(tr("Back to the full window"), Command::MiniView);
            if ui::icon_button(ui, Icon::Window, &label, true).clicked() {
                self.enqueue(Action::Feature(ui::Feature::MiniView(false)), &ctx);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn mini_view_opens_in_the_corner_and_never_above_the_work_area() {
        let outer = egui::vec2(416.0, 264.0);
        assert_eq!(
            corner([0.0, 0.0, 1920.0, 1040.0], outer),
            egui::pos2(1488.0, 760.0)
        );
        // A second monitor to the left, and one too small for the window.
        assert_eq!(corner([-1280.0, 0.0, 0.0, 720.0], outer).x, -432.0);
        assert_eq!(
            corner([10.0, 20.0, 300.0, 200.0], outer),
            egui::pos2(10.0, 20.0)
        );
    }
}
