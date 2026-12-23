//! The screen without an open file, the floating bar at the top, and pictures of media files.
use super::library::{Confirm, display_name};
use super::*;
use media_player::engine::Thumbnails;
use media_player::shortcuts::Command;
use std::collections::{HashMap, VecDeque};
use std::path::Path;

/// Pictures kept; the oldest go first.
const KEPT: usize = 200;
/// Height of the floating bar's parts, and the space they need at the top of the window.
const BAR: f32 = 44.0;
pub(super) const BAR_SPACE: f32 = 76.0;

#[derive(Default)]
pub(super) struct Pictures {
    worker: Option<Thumbnails>,
    /// The thread could not start; show symbols instead.
    failed: bool,
    /// `None` while waiting, or when there is no picture.
    known: HashMap<PathBuf, Option<egui::TextureHandle>>,
    order: VecDeque<PathBuf>,
}
impl Pictures {
    fn get(&mut self, ctx: &egui::Context, path: &Path) -> Option<egui::TextureHandle> {
        if let Some(known) = self.known.get(path) {
            return known.clone();
        }
        // Listing a file must not contact another computer; only opening it does.
        if on_network(path) {
            return None;
        }
        if self.worker.is_none() && !self.failed {
            let repaint = ctx.clone();
            self.worker = Thumbnails::start(move || repaint.request_repaint()).ok();
            self.failed = self.worker.is_none();
        }
        if self.worker.as_ref()?.request(path.to_path_buf()) {
            self.known.insert(path.to_path_buf(), None);
            self.order.push_back(path.to_path_buf());
            if self.order.len() > KEPT
                && let Some(oldest) = self.order.pop_front()
            {
                self.known.remove(&oldest);
            }
        }
        None
    }
    fn receive(&mut self, ctx: &egui::Context) {
        while let Some((path, picture)) = self.worker.as_ref().and_then(Thumbnails::try_result) {
            let Some(slot) = self.known.get_mut(&path) else {
                continue;
            };
            *slot = picture.map(|picture| {
                ctx.load_texture(
                    "thumbnail",
                    egui::ColorImage::from_rgba_unmultiplied(
                        [picture.width, picture.height],
                        &picture.rgba,
                    ),
                    egui::TextureOptions::LINEAR,
                )
            });
        }
    }
    /// How many pictures are ready, for developer verification records.
    pub fn ready(&self) -> usize {
        self.known.values().flatten().count()
    }
}

/// Whether a path names another computer, or a device path that could hide one.
fn on_network(path: &Path) -> bool {
    path.to_string_lossy()
        .replace('/', "\\")
        .starts_with("\\\\")
}

/// Part of a picture that fills `target` without distortion, in texture coordinates.
fn cropped(picture: egui::Vec2, target: egui::Vec2) -> egui::Rect {
    let scale = (target.x / picture.x).max(target.y / picture.y);
    let shown = target / (picture * scale);
    egui::Rect::from_center_size(egui::pos2(0.5, 0.5), shown)
}

/// Rounded up, so that something always seems left of an unfinished file.
fn remaining((position, duration): (i64, i64)) -> String {
    let minutes = (duration - position).max(0).div_euclid(60_000) + 1;
    if minutes >= 60 {
        tr!("{} h {} min left", minutes / 60, minutes % 60)
    } else {
        tr!("{} min left", minutes)
    }
}

impl FoundationApp {
    pub(super) fn pictures_tick(&mut self, ctx: &egui::Context) {
        self.pictures.receive(ctx);
    }
    /// The file's picture, or a symbol until there is one.
    pub(super) fn paint_picture(
        &mut self,
        ui: &egui::Ui,
        rect: egui::Rect,
        radius: u8,
        path: &Path,
    ) {
        match self.pictures.get(ui.ctx(), path) {
            Some(texture) => {
                egui::Image::from_texture((texture.id(), texture.resolution_vec2()))
                    .uv(cropped(texture.resolution_vec2(), rect.size()))
                    .corner_radius(radius)
                    .paint_at(ui, rect);
            }
            None => {
                ui.painter().rect_filled(rect, radius, ui::RAISED);
                let icon = if media_player::media_files::is_audio(path) {
                    Icon::Music
                } else {
                    Icon::Film
                };
                ui::paint_icon(ui.painter(), rect.center(), icon, 20.0, ui::SECONDARY);
            }
        }
    }

    // ---------------------------------------------------------------- floating bar

    /// Menu and title on the left; queue, mini view, fullscreen and window buttons on the right.
    pub(super) fn top_bar(&mut self, ui: &mut egui::Ui, opacity: f32) {
        let ctx = ui.ctx().clone();
        let window = ctx.content_rect();
        ui.set_clip_rect(window);
        let maximized = ctx.input(|i| i.viewport().maximized == Some(true));
        if !self.fullscreen {
            // The empty part works like a title bar.
            let strip = window.with_max_y(window.top() + BAR_SPACE);
            let strip = ui.interact(strip, ui.scope_id().with("title-strip"), ui::BACKDROP_SENSE);
            self.drag_window(&strip);
            if strip.double_clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
            }
        }
        let beside = self.queue_docked(&ctx);
        if opacity <= 0.0 && !beside {
            self.bar_hovered = false;
            return;
        }
        let edge = 24.0;
        let top = window.top() + edge;
        let pill = |ui: &mut egui::Ui, right: f32, width: f32| {
            let size = egui::vec2(width, BAR);
            let rect = egui::Rect::from_min_size(egui::pos2(right - size.x, top), size);
            // Between the buttons, a click must not reach the video.
            ui.interact(
                rect,
                ui.scope_id().with(("pill", right as i32)),
                ui::BACKDROP_SENSE,
            );
            ui.painter().rect_filled(rect, BAR / 2.0, ui::PANEL);
            rect
        };
        let row = |rect: egui::Rect| {
            egui::UiBuilder::new()
                .max_rect(rect.shrink(2.0))
                .layout(egui::Layout::left_to_right(egui::Align::Center))
        };
        let buttons = if self.fullscreen { 0.0 } else { 124.0 + 10.0 };
        // The queue is not shown in fullscreen.
        let tools = if self.fullscreen { 84.0 } else { 124.0 };
        if opacity > 0.0 {
            let left = window.left() + edge;
            let room = window.width() - 2.0 * edge - buttons - tools - 10.0;
            let title = match &self.snapshot.state.media {
                Some(_) if !self.snapshot.title.is_empty() => self.snapshot.title.clone(),
                Some(path) => display_name(path),
                None => "Hushframe".into(),
            };
            let mut text =
                egui::text::LayoutJob::simple_singleline(title, ui::strong(14.0), ui::TEXT);
            text.wrap = egui::text::TextWrapping::truncate_at_width((room - 64.0).max(40.0));
            let text = ui.painter().layout_job(text);
            let size = egui::vec2(text.size().x + 64.0, BAR);
            let rect = egui::Rect::from_min_size(egui::pos2(left, top), size);
            ui.scope_builder(row(rect), |ui| {
                ui.set_opacity(opacity);
                ui.painter().rect_filled(rect, BAR / 2.0, ui::PANEL);
                self.main_menu(ui);
                ui.painter().galley(
                    egui::pos2(rect.left() + 48.0, rect.center().y - text.size().y / 2.0),
                    text,
                    ui::TEXT,
                );
            });
        }
        let opacity = if beside { 1.0 } else { opacity };
        let right = window.right() - edge;
        ui.scope(|ui| {
            ui.set_opacity(opacity);
            let rect = pill(ui, right - buttons, tools);
            ui.scope_builder(row(rect), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                let label = self
                    .features
                    .tip(tr("Show or hide the queue"), Command::ToggleQueue);
                if !self.fullscreen
                    && ui::icon_toggle(ui, Icon::Queue, &label, self.library.queue_open).clicked()
                {
                    self.enqueue(Action::ToggleQueue, &ctx);
                }
                let label = self.features.tip(tr("Mini view"), Command::MiniView);
                if ui::icon_button(ui, Icon::MiniView, &label, true).clicked() {
                    self.enqueue(Action::Feature(ui::Feature::MiniView(true)), &ctx);
                }
                let label = self.features.tip(
                    if self.fullscreen {
                        tr("Leave fullscreen")
                    } else {
                        tr("Fullscreen")
                    },
                    Command::Fullscreen,
                );
                if ui::icon_button(ui, Icon::Fullscreen, &label, true).clicked() {
                    self.enqueue(Action::Fullscreen, &ctx);
                }
            });
            if self.fullscreen {
                return;
            }
            let rect = pill(ui, right, 124.0);
            ui.scope_builder(row(rect), |ui| {
                ui.spacing_mut().item_spacing.x = 0.0;
                if ui::icon_button(ui, Icon::Minimize, tr("Minimize"), true).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(true));
                }
                let (icon, label) = if maximized {
                    (Icon::Restore, tr("Restore"))
                } else {
                    (Icon::Maximize, tr("Maximize"))
                };
                if ui::icon_button(ui, icon, label, true).clicked() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maximized));
                }
                if ui::icon_button(ui, Icon::Close, tr("Close"), true).clicked() {
                    self.enqueue(Action::Close, &ctx);
                }
            });
        });
        let pointer = ctx.pointer_hover_pos();
        self.bar_hovered = opacity > 0.0
            && pointer.is_some_and(|p| {
                p.y < top + BAR && (p.x > right - buttons - tools || p.x < window.left() + 80.0)
            });
    }

    /// The mini view has room for one window button.
    pub(super) fn mini_close(&mut self, ui: &mut egui::Ui, view: egui::Rect, opacity: f32) {
        let ctx = ui.ctx().clone();
        let place = egui::Rect::from_min_size(
            egui::pos2(view.right() - 48.0, view.top() + 8.0),
            egui::Vec2::splat(40.0),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(place), |ui| {
            ui.set_opacity(opacity);
            ui.painter().circle_filled(place.center(), 20.0, ui::PANEL);
            if ui::icon_button(ui, Icon::Close, tr("Close"), true).clicked() {
                self.enqueue(Action::Close, &ctx);
            }
        });
        self.bar_hovered = ctx.pointer_hover_pos().is_some_and(|p| place.contains(p));
    }

    /// Without a Windows frame, the window's edges start resizing here.
    pub(super) fn resize_edges(&mut self, ctx: &egui::Context) {
        use egui::{CursorIcon, ResizeDirection as D};
        const GRIP: f32 = 6.0;
        let (pointer, pressed, down, fixed) = ctx.input(|i| {
            let v = i.viewport();
            (
                i.pointer.latest_pos(),
                i.pointer.primary_pressed(),
                i.pointer.primary_down(),
                v.maximized == Some(true),
            )
        });
        if !down {
            self.window.resizing = false;
        }
        let window = ctx.content_rect();
        let Some(p) = pointer.filter(|p| !fixed && !self.fullscreen && window.contains(*p)) else {
            return;
        };
        let (left, right) = (p.x < window.left() + GRIP, p.x > window.right() - GRIP);
        let (top, bottom) = (p.y < window.top() + GRIP, p.y > window.bottom() - GRIP);
        let (direction, cursor) = match (left, right, top, bottom) {
            (true, _, true, _) => (D::NorthWest, CursorIcon::ResizeNorthWest),
            (_, true, true, _) => (D::NorthEast, CursorIcon::ResizeNorthEast),
            (true, _, _, true) => (D::SouthWest, CursorIcon::ResizeSouthWest),
            (_, true, _, true) => (D::SouthEast, CursorIcon::ResizeSouthEast),
            (true, ..) => (D::West, CursorIcon::ResizeWest),
            (_, true, ..) => (D::East, CursorIcon::ResizeEast),
            (_, _, true, _) => (D::North, CursorIcon::ResizeNorth),
            (_, _, _, true) => (D::South, CursorIcon::ResizeSouth),
            _ => return,
        };
        if down && !pressed {
            return;
        }
        ctx.set_cursor_icon(cursor);
        if pressed {
            self.window.resizing = true;
            ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(direction));
        }
    }

    // ---------------------------------------------------------------- home

    pub(super) fn home(&mut self, ui: &mut egui::Ui, area: egui::Rect) {
        let ctx = ui.ctx().clone();
        let width = (area.width() - 48.0).min(1100.0);
        let area = egui::Rect::from_min_max(
            egui::pos2(area.center().x - width / 2.0, area.top() + BAR_SPACE),
            egui::pos2(area.center().x + width / 2.0, area.bottom()),
        );
        ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
            egui::ScrollArea::vertical()
                .id_salt("home")
                .auto_shrink(false)
                .show(ui, |ui| {
                    ui.add_space(8.0);
                    self.drop_zone(ui, area.height());
                    self.recent_files(ui, &ctx);
                    ui.add_space(24.0);
                });
        });
    }

    fn drop_zone(&mut self, ui: &mut egui::Ui, room: f32) {
        let ctx = ui.ctx().clone();
        let tall = room >= 460.0;
        let queued = !self.library.queue.is_empty();
        let height = if tall { 284.0 } else { 166.0 } + if queued { 40.0 } else { 0.0 };
        let (rect, _) = ui.allocate_exact_size(
            egui::vec2(ui.available_width(), height),
            egui::Sense::hover(),
        );
        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            ui.painter().rect_filled(rect, 28.0, ui::STAGE);
        }
        let stroke = egui::Stroke::new(2.0, if hovering { ui::ACCENT } else { ui::TRACK });
        ui.painter().extend(egui::Shape::dashed_line(
            &ui::rounded_outline(rect.shrink(1.0), 28.0),
            stroke,
            8.0,
            7.0,
        ));
        // The space is taken already, so the content must not move the page on.
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(rect.shrink(16.0)));
        inside.vertical_centered(|ui| {
            ui.add_space(if tall { 12.0 } else { 4.0 });
            if tall {
                let (circle, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(84.0), egui::Sense::hover());
                ui.painter()
                    .circle_filled(circle.center(), 42.0, ui::ACCENT);
                ui::paint_icon(
                    ui.painter(),
                    circle.center(),
                    Icon::Play,
                    36.0,
                    ui::ON_ACCENT,
                );
                ui.add_space(6.0);
            }
            ui.label(egui::RichText::new(tr("Drop something to play")).font(ui::strong(28.0)));
            ui.colored_label(
                ui::SECONDARY,
                match self.features.shortcuts.chord(Command::OpenFiles) {
                    Some(chord) => {
                        tr!("Videos, music, folders and playlists · {} to browse", chord)
                    }
                    None => tr("Videos, music, folders and playlists").into(),
                },
            );
            ui.add_space(6.0);
            ui.add_enabled_ui(self.picker.is_none(), |ui| {
                ui.spacing_mut().button_padding = egui::vec2(22.0, 10.0);
                let visuals = &mut ui.visuals_mut().widgets;
                visuals.inactive.bg_stroke = egui::Stroke::NONE;
                for w in [
                    &mut visuals.inactive,
                    &mut visuals.hovered,
                    &mut visuals.active,
                ] {
                    w.corner_radius = 20.into();
                }
                match ui::centered_buttons(ui, &[tr("Open files…"), tr("Open folder…")]) {
                    Some(0) => self.enqueue(Action::OpenDialog, &ctx),
                    Some(_) => {
                        let action = self.command_action(Command::OpenFolder);
                        self.enqueue(action, &ctx);
                    }
                    None => {}
                }
            });
            if queued {
                let text = tr!("Resume queue ({})", ui::items(self.library.queue.len()));
                let button = egui::Button::new(egui::RichText::new(text).color(ui::ACCENT))
                    .frame_when_inactive(false);
                if ui.add(button).clicked() {
                    self.enqueue(Action::PlayQueue, &ctx);
                }
            }
        });
    }

    fn recent_files(&mut self, ui: &mut egui::Ui, ctx: &egui::Context) {
        if !self.library.history_enabled || self.library.recent.is_empty() {
            return;
        }
        ui.add_space(16.0);
        let asking = self.library.confirm == Some(Confirm::ClearHistory);
        ui.horizontal(|ui| {
            ui.heading(tr("Pick up where you left off"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if asking {
                    return;
                }
                let button = egui::Button::new(
                    egui::RichText::new(tr("Clear history…")).color(ui::SECONDARY),
                )
                .frame_when_inactive(false);
                if ui.add(button).clicked() {
                    self.library.confirm = Some(Confirm::ClearHistory);
                }
            });
        });
        if asking {
            ui.horizontal_wrapped(|ui| {
                ui.label(tr(
                    "Clear recent files and resume points? This cannot be undone.",
                ));
                if ui.button(tr("Clear history")).clicked() {
                    self.enqueue(Action::ClearHistory, ctx);
                }
                if ui.button(tr("Cancel")).clicked() {
                    self.library.confirm = None;
                }
            });
        }
        const GAP: f32 = 16.0;
        let width = ui.available_width();
        let columns = ((width + GAP) / 290.0).floor().clamp(1.0, 3.0);
        let size = egui::vec2((width - GAP * (columns - 1.0)) / columns, 88.0);
        let recent: Vec<_> = self.library.recent.iter().take(6).cloned().collect();
        ui.spacing_mut().item_spacing = egui::Vec2::splat(GAP);
        for line in recent.chunks(columns as usize) {
            ui.horizontal(|ui| {
                for item in line {
                    let name = display_name(&item.path);
                    let left = item.progress.map(remaining);
                    let (rect, card) = ui.allocate_exact_size(size, egui::Sense::click());
                    card.widget_info(|| {
                        let label = match &left {
                            Some(left) => format!("{name}, {left}"),
                            None => name.clone(),
                        };
                        egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, label)
                    });
                    if !ui.is_rect_visible(rect) {
                        continue;
                    }
                    let fill = if card.hovered() || card.has_focus() {
                        ui::RAISED
                    } else {
                        ui::PANEL
                    };
                    ui.painter().rect_filled(rect, 20.0, fill);
                    let picture = egui::Rect::from_min_size(
                        rect.min + egui::Vec2::splat(14.0),
                        egui::vec2(96.0, 60.0),
                    );
                    self.paint_picture(ui, picture, 12, &item.path);
                    let text = egui::Rect::from_min_max(
                        egui::pos2(picture.right() + 14.0, picture.top()),
                        rect.max - egui::Vec2::splat(14.0),
                    );
                    let second = left.unwrap_or_else(|| folder_name(&item.path));
                    let line = |y: f32, content: String, font, color| {
                        let at = egui::pos2(text.left(), y);
                        ui::text_line(ui.painter(), at, text.width(), content, font, color);
                    };
                    let offset = if item.progress.is_some() { 2.0 } else { 9.0 };
                    line(text.top() + offset, name, ui::strong(15.0), ui::TEXT);
                    line(
                        text.top() + offset + 23.0,
                        second,
                        egui::FontId::proportional(13.0),
                        ui::SECONDARY,
                    );
                    if let Some((position, duration)) = item.progress {
                        let track = egui::Rect::from_min_size(
                            egui::pos2(text.left(), text.bottom() - 6.0),
                            egui::vec2(text.width(), 4.0),
                        );
                        let done = (position as f32 / duration.max(1) as f32).clamp(0.0, 1.0);
                        ui.painter().rect_filled(track, 2.0, ui::TRACK);
                        ui.painter().rect_filled(
                            track.with_max_x(track.left() + track.width() * done),
                            2.0,
                            ui::ACCENT,
                        );
                    }
                    let card = card.on_hover_text(item.display.clone());
                    if card.clicked() {
                        self.enqueue(Action::PlayFiles(vec![item.path.clone()], Vec::new()), ctx);
                    }
                }
            });
        }
    }
}

/// Name of the folder a file is in, for a second line under its name.
pub(super) fn folder_name(path: &Path) -> String {
    path.parent()
        .map(|folder| folder.file_name().unwrap_or(folder.as_os_str()))
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn pictures_fill_their_place_without_distortion() {
        let wide = cropped(egui::vec2(256.0, 144.0), egui::vec2(44.0, 44.0));
        assert!((wide.height() - 1.0).abs() < 0.001);
        assert!((wide.width() - 144.0 / 256.0).abs() < 0.001);
        let same = cropped(egui::vec2(160.0, 100.0), egui::vec2(96.0, 60.0));
        assert!((same.width() - 1.0).abs() < 0.001 && (same.height() - 1.0).abs() < 0.001);
    }
    #[test]
    fn pictures_are_not_fetched_from_other_computers() {
        for path in [
            r"\\nas\films\a.mkv",
            "//nas/films/a.mkv",
            r"\\?\UNC\nas\films\a.mkv",
        ] {
            assert!(on_network(Path::new(path)), "{path}");
        }
        assert!(!on_network(Path::new(r"D:\films\a.mkv")));
    }
    #[test]
    fn time_left_is_rounded_up_and_split_into_hours() {
        assert_eq!(remaining((0, 30_000)), "1 min left");
        assert_eq!(remaining((1_458_000, 6_130_000)), "1 h 18 min left");
        assert_eq!(remaining((10, 0)), "1 min left");
    }
    #[test]
    fn folders_are_named_even_at_the_root_of_a_drive() {
        assert_eq!(folder_name(Path::new("films/night/a.mkv")), "night");
        assert_eq!(folder_name(Path::new("a.mkv")), "");
        #[cfg(windows)]
        assert_eq!(folder_name(Path::new("D:\\a.mkv")), "D:\\");
    }
}
