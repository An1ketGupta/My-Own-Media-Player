use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};
use media_player::adjust::{Picture, Ratio, Visual};
use media_player::effects::FileSound;
use media_player::i18n::tr;
use media_player::persistence::BookmarkChange;
use media_player::queue::{EntryId, Repeat, SortBy};
use media_player::tr;
use media_player::tracks::TrackKind;
use std::path::PathBuf;

pub const BACKGROUND: Color32 = Color32::from_rgb(14, 16, 20);
/// Behind cover art and messages, where a video would be.
pub const STAGE: Color32 = Color32::from_rgb(21, 24, 31);
pub const PANEL: Color32 = Color32::from_rgb(27, 30, 38);
pub const RAISED: Color32 = Color32::from_rgb(42, 48, 60);
/// Unfilled part of a seek, volume or progress bar.
pub const TRACK: Color32 = Color32::from_rgb(58, 65, 80);
/// Chosen entries of lists and menus.
pub const SELECTED: Color32 = Color32::from_rgb(122, 46, 74);
pub const BOUNDARY: Color32 = Color32::from_rgb(117, 130, 152);
/// Symbols on the accent color.
pub const ON_ACCENT: Color32 = Color32::from_rgb(42, 13, 22);
pub const TEXT: Color32 = Color32::from_rgb(242, 244, 248);
pub const SECONDARY: Color32 = Color32::from_rgb(183, 190, 204);
/// Rose, a light tone of the icon's curtain. `adjust::Visual` draws with the same color.
pub const ACCENT: Color32 = Color32::from_rgb(255, 143, 169);
/// Amber, because a red would look like the accent.
pub const ERROR: Color32 = Color32::from_rgb(255, 196, 107);
pub const ADDRESS_UNSUPPORTED: &str =
    "Velour plays files on this computer. Web addresses are not supported.";

/// Buttons in centered lines, wrapping between buttons. Returns the index of the clicked one.
pub fn centered_buttons(ui: &mut egui::Ui, labels: &[&str]) -> Option<usize> {
    let gap = ui.spacing().item_spacing.x;
    let padding = 2.0 * ui.spacing().button_padding.x;
    let available = ui.available_width();
    let mut lines: Vec<(f32, Vec<usize>)> = Vec::new();
    for (index, label) in labels.iter().enumerate() {
        let text = egui::WidgetText::from(*label).into_galley(
            ui,
            Some(egui::TextWrapMode::Extend),
            f32::INFINITY,
            egui::TextStyle::Button,
        );
        let width = text.size().x + padding;
        match lines.last_mut() {
            Some((used, line)) if *used + gap + width <= available => {
                *used += gap + width;
                line.push(index);
            }
            _ => lines.push((width, vec![index])),
        }
    }
    let mut clicked = None;
    for (width, line) in lines {
        ui.horizontal(|ui| {
            ui.add_space(((available - width) / 2.0).max(0.0));
            for index in line {
                if ui.button(labels[index]).clicked() {
                    clicked = Some(index);
                }
            }
        });
    }
    clicked
}

pub fn items(count: usize) -> String {
    if count == 1 {
        tr("1 item").into()
    } else {
        tr!("{} items", count)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Panel {
    Settings,
    Diagnostics,
    Help,
    Path,
    Jump,
    Information,
    FindSubtitles,
    Sound,
    Colors,
    Bookmarks,
}

/// Playback, picture and window controls handled in `app_features.rs`.
pub enum Feature {
    Panel(Panel),
    /// Next (`true`) or previous video frame.
    Step(bool),
    /// Set the loop start, then its end, then clear it.
    LoopPoint,
    Chapter(bool),
    Shuffle(bool),
    /// Relative audio delay change in seconds.
    AudioDelay(f64),
    ResetAudioDelay,
    Aspect(Option<Ratio>),
    Crop(Option<Ratio>),
    Zoom(f64),
    /// Any other picture change, with the message to show for it.
    Picture(Picture, String),
    /// Stereo mode and pitch of the open file, with the message to show.
    FileSound(FileSound, String),
    AddBookmark,
    Bookmark(BookmarkChange),
    Snapshot,
    Visual(Visual),
    OnTop(bool),
    /// Small window with one row of controls.
    MiniView(bool),
    FolderDialog,
    /// Open the queue with its search box ready for typing.
    FindInQueue,
    SortQueue(SortBy),
    /// Close the window after the last queue item finishes. Never saved.
    QuitAtEnd(bool),
}

pub enum Action {
    Feature(Feature),
    OpenDialog,
    Open(PathBuf),
    /// Open one media file and attach explicit subtitles after it loads.
    OpenWithSubtitles(PathBuf, Vec<PathBuf>),
    SubtitleDialog,
    AddSubtitle(PathBuf),
    SelectTrack(TrackKind, Option<i64>),
    /// Relative subtitle delay change in seconds.
    SubtitleDelay(f64),
    ResetSubtitleDelay,
    TogglePlay,
    Stop,
    Seek(f64),
    RelativeSeek(f64),
    Volume(f64),
    Mute,
    Speed(f64),
    Fullscreen,
    Retry,
    Close,
    /// Replace the queue with these media files and play the first; subtitles attach to it.
    PlayFiles(Vec<PathBuf>, Vec<PathBuf>),
    /// Append to the queue without interrupting playback.
    AddFiles(Vec<PathBuf>),
    AddDialog,
    ImportDialog,
    ExportDialog,
    Import(PathBuf),
    Export(PathBuf),
    Next,
    Previous,
    SelectEntry(EntryId),
    RemoveEntry(EntryId),
    MoveEntry(EntryId, usize),
    ClearQueue,
    SetRepeat(Repeat),
    ToggleQueue,
    /// Play the restored queue's active (or first) entry.
    PlayQueue,
    StartOver,
    /// Save the queue as a named playlist; `true` always creates a new one.
    SavePlaylist(bool),
    LoadPlaylist(i64),
    DeletePlaylist(i64),
    /// Overwrite the saved playlist (id, revision) with the queue after the person confirmed.
    ReplacePlaylist(i64, i64),
    /// Remove recent files and resume points after the person confirmed.
    ClearHistory,
    /// Queue conflict with another window: `true` keeps this window's draft.
    ResolveQueue(bool),
}

/// For areas that only catch the pointer, such as the picture and the bars behind the buttons.
/// Unlike `Sense::click`, it keeps them out of the keyboard's way.
pub const BACKDROP_SENSE: egui::Sense = egui::Sense::CLICK.union(egui::Sense::DRAG);

/// Font family for headings and names. `configure` always defines it.
pub fn strong(size: f32) -> egui::FontId {
    egui::FontId::new(size, egui::FontFamily::Name("strong".into()))
}

/// Segoe UI from this Windows installation. Nothing is bundled, and without the files the
/// built-in font is used for everything.
fn fonts() -> egui::FontDefinitions {
    use egui::FontFamily::{Name, Proportional};
    let mut fonts = egui::FontDefinitions::default();
    let builtin = fonts
        .families
        .get(&Proportional)
        .cloned()
        .unwrap_or_default();
    fonts.families.insert(Name("strong".into()), builtin);
    #[cfg(windows)]
    if let Some(root) = std::env::var_os("SystemRoot") {
        let folder = PathBuf::from(root).join("Fonts");
        for (family, file) in [
            (Proportional, "segoeui.ttf"),
            (Name("strong".into()), "seguisb.ttf"),
        ] {
            let Ok(data) = std::fs::read(folder.join(file)) else {
                continue;
            };
            fonts
                .font_data
                .insert(file.into(), egui::FontData::from_owned(data).into());
            if let Some(names) = fonts.families.get_mut(&family) {
                names.insert(0, file.into());
            }
        }
    }
    fonts
}

pub fn configure(ctx: &egui::Context) {
    ctx.set_fonts(fonts());
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.visuals = egui::Visuals::dark();
    let v = &mut style.visuals;
    v.panel_fill = BACKGROUND;
    v.window_fill = PANEL;
    v.window_stroke = Stroke::new(1.0, RAISED);
    v.window_corner_radius = 18.into();
    v.menu_corner_radius = 14.into();
    v.extreme_bg_color = BACKGROUND;
    v.faint_bg_color = RAISED;
    v.override_text_color = Some(TEXT);
    v.hyperlink_color = ACCENT;
    v.selection.bg_fill = SELECTED;
    v.selection.stroke = Stroke::new(2.0, ACCENT);
    v.slider_trailing_fill = true;
    v.handle_shape = egui::style::HandleShape::Circle;
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        // Sliders and check boxes use `bg_fill`; buttons use `weak_bg_fill`.
        w.bg_fill = TRACK;
        w.weak_bg_fill = RAISED;
        w.fg_stroke = Stroke::new(1.5, TEXT);
        w.bg_stroke = Stroke::new(1.0, BOUNDARY);
        w.corner_radius = 10.into();
        w.expansion = 0.0;
    }
    for w in [
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.weak_bg_fill = TRACK;
    }
    // Also the heading of dialogs.
    v.widgets.open.weak_bg_fill = RAISED;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.interact_size = egui::vec2(36.0, 36.0);
    style.spacing.button_padding = egui::vec2(14.0, 8.0);
    style.spacing.window_margin = 18.into();
    style.spacing.menu_margin = 8.into();
    style.spacing.slider_rail_height = 5.0;
    for (name, size) in [
        (egui::TextStyle::Body, 14.0),
        (egui::TextStyle::Button, 14.0),
        (egui::TextStyle::Small, 12.0),
    ] {
        style
            .text_styles
            .insert(name, egui::FontId::proportional(size));
    }
    style
        .text_styles
        .insert(egui::TextStyle::Heading, strong(18.0));
    ctx.set_style_of(egui::Theme::Dark, style);
    ctx.set_theme(egui::Theme::Dark);
}

/// Menus with roomier entries than the default. Submenus take this over from their parent.
pub fn menu_config() -> egui::containers::menu::MenuConfig {
    egui::containers::menu::MenuConfig::new().style(|style: &mut egui::Style| {
        egui::containers::menu::menu_style(style);
        style.spacing.button_padding = egui::vec2(10.0, 4.0);
        style.spacing.item_spacing.y = 2.0;
    })
}

/// A dialog that first appears in the middle of the window.
pub fn dialog<'a>(ctx: &egui::Context, title: &str) -> egui::Window<'a> {
    egui::Window::new(title.to_owned())
        .collapsible(false)
        .pivot(egui::Align2::CENTER_CENTER)
        .default_pos(ctx.content_rect().center())
}

/// Round the corners of something already painted, such as the video, by covering them.
pub fn cover_corners(p: &egui::Painter, rect: egui::Rect, radius: f32, color: Color32) {
    const STEPS: usize = 16;
    let radius = radius.min(rect.width() / 2.0).min(rect.height() / 2.0);
    for (corner, sx, sy) in [
        (rect.left_top(), 1.0, 1.0),
        (rect.right_top(), -1.0, 1.0),
        (rect.left_bottom(), 1.0, -1.0),
        (rect.right_bottom(), -1.0, -1.0),
    ] {
        let center = corner + egui::vec2(sx, sy) * radius;
        let arc = |radius: f32| -> Vec<Pos2> {
            (0..=STEPS)
                .map(|step| {
                    let angle = std::f32::consts::FRAC_PI_2 * step as f32 / STEPS as f32;
                    let (sin, cos) = angle.sin_cos();
                    center - egui::vec2(sx * cos, sy * sin) * radius
                })
                .collect()
        };
        let mut mesh = egui::Mesh::default();
        // One point past the edge, so that no line of video remains beside the corner.
        mesh.colored_vertex(corner - egui::vec2(sx, sy), color);
        for point in arc(radius) {
            mesh.colored_vertex(point, color);
        }
        for step in 1..=STEPS as u32 {
            mesh.add_triangle(0, step, step + 1);
        }
        p.add(mesh);
        // Lines are smoothed at the edge, triangles are not. Half a point further out, the line
        // meets the straight edges without a notch.
        p.add(egui::Shape::line(
            arc(radius + 0.5),
            Stroke::new(1.0, color),
        ));
    }
}

/// Points around a rounded rectangle, closed.
pub fn rounded_outline(rect: egui::Rect, radius: f32) -> Vec<Pos2> {
    let inner = rect.shrink(radius);
    let mut points = Vec::new();
    for (center, start) in [
        (inner.right_bottom(), 0.0_f32),
        (inner.left_bottom(), 90.0),
        (inner.left_top(), 180.0),
        (inner.right_top(), 270.0),
    ] {
        for step in 0..=8 {
            let (sin, cos) = (start + step as f32 * 11.25).to_radians().sin_cos();
            points.push(center + egui::vec2(cos, sin) * radius);
        }
    }
    points.extend(points.first().copied());
    points
}

/// A slim bar with a round handle. The whole height takes clicks; positions inside `rect` are
/// inset by `rect.height() / 2.5`, like every egui slider.
pub fn slim_slider(ui: &mut egui::Ui, value: &mut f64, max: f64, enabled: bool) -> egui::Response {
    let response = ui
        .scope(|ui| {
            let widgets = &mut ui.visuals_mut().widgets;
            for w in [
                &mut widgets.noninteractive,
                &mut widgets.inactive,
                &mut widgets.hovered,
                &mut widgets.active,
            ] {
                w.bg_fill = Color32::TRANSPARENT;
                w.fg_stroke = Stroke::NONE;
            }
            ui.add_enabled(
                enabled,
                egui::Slider::new(value, 0.0..=max)
                    .show_value(false)
                    .trailing_fill(false),
            )
        })
        .inner;
    let rect = response.rect;
    let inset = rect.height() / 2.5;
    let rail =
        egui::Rect::from_center_size(rect.center(), egui::vec2(rect.width() - 2.0 * inset, 6.0));
    let fraction = if max > 0.0 {
        (*value / max).clamp(0.0, 1.0) as f32
    } else {
        0.0
    };
    let x = rail.left() + fraction * rail.width();
    let p = ui.painter();
    p.rect_filled(rail, 3.0, TRACK);
    if enabled {
        p.rect_filled(rail.with_max_x(x), 3.0, ACCENT);
        let grown = response.hovered() || response.dragged() || response.has_focus();
        p.circle_filled(
            egui::pos2(x, rail.center().y),
            if grown { 9.0 } else { 8.0 },
            TEXT,
        );
    }
    response
}

#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Pause,
    Sound,
    Muted,
    Fullscreen,
    Music,
    Previous,
    Next,
    Window,
    Menu,
    Queue,
    Captions,
    More,
    MiniView,
    Minimize,
    Maximize,
    Restore,
    Close,
    Shuffle,
    Repeat,
    RepeatOne,
    Up,
    Down,
    Film,
}

/// Application-owned vector geometry: no icon font, missing glyph, or external asset dependency.
pub fn paint_icon(p: &egui::Painter, center: Pos2, icon: Icon, size: f32, color: Color32) {
    let point = |x: f32, y: f32| center + Vec2::new(x, y) * size;
    let line = |a: (f32, f32), b: (f32, f32)| {
        p.line_segment([point(a.0, a.1), point(b.0, b.1)], Stroke::new(2.0, color));
    };
    let rect = |a: (f32, f32), b: (f32, f32)| {
        p.rect_filled(
            egui::Rect::from_two_pos(point(a.0, a.1), point(b.0, b.1)),
            1.0,
            color,
        );
    };
    let outline = |a: (f32, f32), b: (f32, f32), radius: f32| {
        p.rect_stroke(
            egui::Rect::from_two_pos(point(a.0, a.1), point(b.0, b.1)),
            radius * size,
            Stroke::new(1.8, color),
            egui::StrokeKind::Middle,
        );
    };
    match icon {
        Icon::Play => {
            p.add(egui::Shape::convex_polygon(
                vec![point(-0.3, -0.45), point(0.45, 0.0), point(-0.3, 0.45)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Pause => {
            rect((-0.35, -0.45), (-0.1, 0.45));
            rect((0.1, -0.45), (0.35, 0.45));
        }
        Icon::Previous | Icon::Next => {
            let side = if matches!(icon, Icon::Next) {
                1.0
            } else {
                -1.0
            };
            p.add(egui::Shape::convex_polygon(
                vec![
                    point(-0.35 * side, -0.4),
                    point(0.2 * side, 0.0),
                    point(-0.35 * side, 0.4),
                ],
                color,
                Stroke::NONE,
            ));
            rect((0.22 * side, -0.4), (0.38 * side, 0.4));
        }
        Icon::Window => {
            for (a, b) in [
                ((-0.45, -0.4), (0.45, -0.4)),
                ((0.45, -0.4), (0.45, 0.4)),
                ((0.45, 0.4), (-0.45, 0.4)),
                ((-0.45, 0.4), (-0.45, -0.4)),
                ((-0.45, -0.2), (0.45, -0.2)),
            ] {
                line(a, b);
            }
        }
        Icon::Menu => {
            for y in [-0.28, 0.0, 0.28] {
                line((-0.42, y), (0.42, y));
            }
        }
        Icon::Queue => {
            line((-0.42, -0.3), (0.42, -0.3));
            line((-0.42, 0.0), (0.1, 0.0));
            line((-0.42, 0.3), (0.1, 0.3));
            p.add(egui::Shape::convex_polygon(
                vec![point(0.2, -0.08), point(0.48, 0.12), point(0.2, 0.34)],
                color,
                Stroke::NONE,
            ));
        }
        Icon::Captions => {
            outline((-0.45, -0.36), (0.45, 0.36), 0.14);
            line((-0.25, 0.14), (0.02, 0.14));
            line((0.15, 0.14), (0.26, 0.14));
            line((-0.25, -0.08), (-0.14, -0.08));
            line((0.0, -0.08), (0.26, -0.08));
        }
        Icon::More => {
            for x in [-0.32, 0.0, 0.32] {
                p.circle_filled(point(x, 0.0), size * 0.08, color);
            }
        }
        Icon::MiniView => {
            outline((-0.45, -0.36), (0.45, 0.36), 0.12);
            rect((0.02, 0.02), (0.3, 0.2));
        }
        Icon::Minimize => line((-0.3, 0.0), (0.3, 0.0)),
        Icon::Maximize => outline((-0.28, -0.28), (0.28, 0.28), 0.06),
        Icon::Restore => {
            outline((-0.32, -0.14), (0.14, 0.32), 0.06);
            line((-0.12, -0.32), (0.32, -0.32));
            line((0.32, -0.32), (0.32, 0.12));
        }
        Icon::Close => {
            line((-0.28, -0.28), (0.28, 0.28));
            line((-0.28, 0.28), (0.28, -0.28));
        }
        Icon::Up | Icon::Down => {
            let side = if matches!(icon, Icon::Down) {
                1.0
            } else {
                -1.0
            };
            line((0.0, -0.32 * side), (0.0, 0.32 * side));
            line((-0.24, 0.08 * side), (0.0, 0.32 * side));
            line((0.24, 0.08 * side), (0.0, 0.32 * side));
        }
        Icon::Shuffle => {
            for side in [1.0, -1.0] {
                line((-0.45, 0.26 * side), (-0.22, 0.26 * side));
                line((-0.22, 0.26 * side), (0.18, -0.26 * side));
                line((0.18, -0.26 * side), (0.45, -0.26 * side));
                line((0.3, -0.26 * side - 0.13), (0.45, -0.26 * side));
                line((0.3, -0.26 * side + 0.13), (0.45, -0.26 * side));
            }
        }
        Icon::Repeat | Icon::RepeatOne => {
            for side in [1.0, -1.0] {
                line((-0.42 * side, 0.0), (-0.42 * side, -0.28 * side));
                line((-0.42 * side, -0.28 * side), (0.42 * side, -0.28 * side));
                line((0.27 * side, -0.43 * side), (0.42 * side, -0.28 * side));
                line((0.27 * side, -0.13 * side), (0.42 * side, -0.28 * side));
            }
            if matches!(icon, Icon::RepeatOne) {
                line((0.0, -0.13), (0.0, 0.13));
                line((-0.08, -0.07), (0.0, -0.13));
            }
        }
        Icon::Film => {
            outline((-0.45, -0.36), (0.45, 0.36), 0.08);
            line((-0.25, -0.36), (-0.25, 0.36));
            line((0.25, -0.36), (0.25, 0.36));
        }
        Icon::Fullscreen => {
            for (x, y) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                line((x * 0.2, y * 0.45), (x * 0.45, y * 0.45));
                line((x * 0.45, y * 0.45), (x * 0.45, y * 0.2));
            }
        }
        Icon::Sound | Icon::Muted => {
            p.add(egui::Shape::convex_polygon(
                vec![
                    point(-0.45, -0.15),
                    point(-0.25, -0.15),
                    point(0.0, -0.4),
                    point(0.0, 0.4),
                    point(-0.25, 0.15),
                    point(-0.45, 0.15),
                ],
                color,
                Stroke::NONE,
            ));
            if matches!(icon, Icon::Muted) {
                line((0.15, -0.2), (0.45, 0.2));
                line((0.15, 0.2), (0.45, -0.2));
            } else {
                for radius in [0.2_f32, 0.38] {
                    let wave = (-5..=5).map(|step| {
                        let (sin, cos) = (step as f32 * 0.19).sin_cos();
                        point(0.06 + radius * cos, radius * sin)
                    });
                    p.add(egui::Shape::line(wave.collect(), Stroke::new(1.8, color)));
                }
            }
        }
        Icon::Music => {
            line((-0.1, 0.3), (-0.1, -0.35));
            line((-0.1, -0.35), (0.35, -0.45));
            line((0.35, -0.45), (0.35, 0.2));
            p.circle_filled(point(-0.22, 0.3), size * 0.15, color);
            p.circle_filled(point(0.23, 0.2), size * 0.15, color);
        }
    }
}

fn round_button(size: f32) -> egui::Button<'static> {
    egui::Button::new("")
        .min_size(Vec2::splat(size))
        .corner_radius((size / 2.0) as u8)
        .stroke(Stroke::NONE)
}
/// Add the button without the padding that would make small ones wider than tall.
fn add_round(ui: &mut egui::Ui, enabled: bool, button: egui::Button<'_>) -> egui::Response {
    let padding = std::mem::take(&mut ui.spacing_mut().button_padding);
    let response = ui.add_enabled(enabled, button);
    ui.spacing_mut().button_padding = padding;
    response
}
fn finish_icon(
    ui: &egui::Ui,
    response: egui::Response,
    icon: Icon,
    label: &str,
    color: Color32,
) -> egui::Response {
    let enabled = response.enabled();
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, label));
    paint_icon(
        ui.painter(),
        response.rect.center(),
        icon,
        response.rect.height().min(40.0) / 2.0,
        if enabled { color } else { BOUNDARY },
    );
    response.on_hover_text(label)
}

/// A symbol without a frame until the pointer is over it.
pub fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str, enabled: bool) -> egui::Response {
    let response = add_round(ui, enabled, round_button(40.0).frame_when_inactive(false));
    finish_icon(ui, response, icon, label, TEXT)
}
/// A symbol that is on or off.
pub fn icon_toggle(ui: &mut egui::Ui, icon: Icon, label: &str, on: bool) -> egui::Response {
    let button = round_button(40.0);
    let button = if on {
        button.fill(RAISED)
    } else {
        button.frame_when_inactive(false)
    };
    let response = add_round(ui, true, button);
    let response = finish_icon(ui, response, icon, label, if on { ACCENT } else { TEXT });
    response
        .widget_info(|| egui::WidgetInfo::selected(egui::accesskit::Role::Button, true, on, label));
    response
}
/// The one filled button of the controls.
pub fn play_button(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    size: f32,
) -> egui::Response {
    let fill = if enabled { ACCENT } else { RAISED };
    let response = add_round(ui, enabled, round_button(size).fill(fill));
    finish_icon(ui, response, icon, label, ON_ACCENT)
}
/// A small symbol at the end of a list row. It always takes the keyboard and has its name;
/// `visible` only decides whether it is painted.
pub fn row_button(
    ui: &egui::Ui,
    rect: egui::Rect,
    id: egui::Id,
    icon: Icon,
    label: &str,
    enabled: bool,
    visible: bool,
) -> egui::Response {
    let sense = if enabled {
        egui::Sense::click()
    } else {
        egui::Sense::hover()
    };
    let response = ui.interact(rect, id, sense);
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, label));
    if visible {
        if enabled && response.hovered() {
            ui.painter()
                .circle_filled(rect.center(), rect.width() / 2.0, TRACK);
        }
        let color = if enabled { TEXT } else { BOUNDARY };
        paint_icon(ui.painter(), rect.center(), icon, 16.0, color);
    }
    response.on_hover_text(label)
}
/// One line of text, cut short with an ellipsis where the space ends.
pub fn text_line(
    p: &egui::Painter,
    at: Pos2,
    width: f32,
    text: String,
    font: egui::FontId,
    color: Color32,
) {
    let mut job = egui::text::LayoutJob::simple_singleline(text, font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(width.max(0.0));
    let galley = p.layout_job(job);
    p.galley(at, galley, color);
}
/// A symbol that opens a menu.
pub fn icon_menu(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    icon_opens(ui, icon, label, menu_config(), content)
}
/// A symbol that opens controls which stay until a click elsewhere.
pub fn icon_popup(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let stay = menu_config().close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside);
    icon_opens(ui, icon, label, stay, content)
}
fn icon_opens(
    ui: &mut egui::Ui,
    icon: Icon,
    label: &str,
    config: egui::containers::menu::MenuConfig,
    content: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let padding = std::mem::take(&mut ui.spacing_mut().button_padding);
    let (response, _) = egui::containers::menu::MenuButton::from_button(
        round_button(40.0).frame_when_inactive(false),
    )
    .config(config)
    .ui(ui, content);
    ui.spacing_mut().button_padding = padding;
    finish_icon(ui, response, icon, label, TEXT)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn luminance(color: Color32) -> f64 {
        let linear = |value: u8| {
            let value = value as f64 / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * linear(color.r()) + 0.7152 * linear(color.g()) + 0.0722 * linear(color.b())
    }
    #[test]
    fn accent_and_selection_keep_their_symbols_and_text_readable() {
        for (foreground, background) in [(ON_ACCENT, ACCENT), (TEXT, SELECTED)] {
            let (a, b) = (luminance(foreground), luminance(background));
            let contrast = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            assert!(contrast >= 4.5, "{contrast}");
        }
    }
    #[test]
    fn text_and_meaningful_boundaries_meet_design_contrast() {
        for background in [BACKGROUND, STAGE, PANEL, RAISED] {
            for (foreground, minimum) in [
                (TEXT, 4.5),
                (SECONDARY, 4.5),
                (ERROR, 4.5),
                (BOUNDARY, 3.0),
                (ACCENT, 3.0),
            ] {
                let contrast = (luminance(foreground) + 0.05) / (luminance(background) + 0.05);
                assert!(
                    contrast >= minimum,
                    "{foreground:?} on {background:?}: {contrast}"
                );
            }
        }
    }
}
