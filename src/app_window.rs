//! The mini view: a small window with one row of controls that stays above other windows.
use super::*;
use media_player::shortcuts::Command;

/// Content size of the mini view the first time it opens, and the smallest it can be.
const MINI_SIZE: egui::Vec2 = egui::vec2(400.0, 225.0);
pub(super) const MINI_MINIMUM: [f32; 2] = [280.0, 158.0];
/// Space between the mini view and the edges of the usable desktop.
const MARGIN: f32 = 16.0;

/// Outer position and content size of a window, in points.
type Placement = (egui::Pos2, egui::Vec2);

#[derive(Default)]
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

    /// The single row of controls in the mini view.
    pub(super) fn mini_transport(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.spacing_mut().item_spacing.x = 6.0;
        ui.horizontal(|ui| {
            self.play_button(ui);
            let queued = self.library.queue.len() > 1;
            for (icon, text, command, action) in [
                (
                    Icon::Previous,
                    "Previous",
                    Command::Previous,
                    Action::Previous,
                ),
                (Icon::Next, "Next", Command::Next, Action::Next),
            ] {
                let label = self.features.tip(text, command);
                if ui::icon_button(ui, icon, &label, queued).clicked() {
                    self.enqueue(action, &ctx);
                }
            }
            self.seek_bar(ui, 46.0);
            let label = self
                .features
                .tip("Back to the full window", Command::MiniView);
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
