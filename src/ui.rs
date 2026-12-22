use eframe::egui::{self, Color32, Pos2, Stroke, Vec2};
use media_player::adjust::{Picture, Ratio, Visual};
use media_player::effects::FileSound;
use media_player::i18n::tr;
use media_player::persistence::BookmarkChange;
use media_player::queue::{EntryId, Repeat, SortBy};
use media_player::tr;
use media_player::tracks::TrackKind;
use std::path::PathBuf;

pub const BACKGROUND: Color32 = Color32::from_rgb(17, 19, 24);
pub const PANEL: Color32 = Color32::from_rgb(26, 29, 36);
pub const RAISED: Color32 = Color32::from_rgb(36, 41, 52);
pub const BOUNDARY: Color32 = Color32::from_rgb(107, 119, 140);
pub const TEXT: Color32 = Color32::from_rgb(242, 244, 248);
pub const SECONDARY: Color32 = Color32::from_rgb(183, 190, 204);
pub const ACCENT: Color32 = Color32::from_rgb(128, 183, 255);
pub const ERROR: Color32 = Color32::from_rgb(255, 180, 171);
pub const ADDRESS_UNSUPPORTED: &str =
    "Hushframe plays files on this computer. Web addresses are not supported.";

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

pub fn configure(ctx: &egui::Context) {
    let mut style = (*ctx.style_of(egui::Theme::Dark)).clone();
    style.visuals = egui::Visuals::dark();
    let v = &mut style.visuals;
    v.panel_fill = BACKGROUND;
    v.window_fill = PANEL;
    v.extreme_bg_color = BACKGROUND;
    v.faint_bg_color = RAISED;
    v.override_text_color = Some(TEXT);
    v.selection.bg_fill = RAISED;
    v.selection.stroke = Stroke::new(2.0, ACCENT);
    for w in [
        &mut v.widgets.inactive,
        &mut v.widgets.hovered,
        &mut v.widgets.active,
        &mut v.widgets.open,
    ] {
        w.bg_fill = RAISED;
        w.weak_bg_fill = RAISED;
        w.fg_stroke = Stroke::new(1.5, TEXT);
        w.bg_stroke = Stroke::new(1.0, BOUNDARY);
        w.corner_radius = 6.into();
    }
    v.widgets.hovered.bg_stroke = Stroke::new(2.0, ACCENT);
    v.widgets.active.bg_stroke = Stroke::new(2.0, ACCENT);
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.interact_size = egui::vec2(36.0, 36.0);
    style.spacing.button_padding = egui::vec2(12.0, 8.0);
    style
        .text_styles
        .insert(egui::TextStyle::Body, egui::FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Button, egui::FontId::proportional(14.0));
    style
        .text_styles
        .insert(egui::TextStyle::Small, egui::FontId::proportional(12.0));
    style
        .text_styles
        .insert(egui::TextStyle::Heading, egui::FontId::proportional(20.0));
    ctx.set_style_of(egui::Theme::Dark, style);
    ctx.set_theme(egui::Theme::Dark);
}

#[derive(Clone, Copy)]
pub enum Icon {
    Play,
    Pause,
    Stop,
    Sound,
    Muted,
    Fullscreen,
    Music,
    Previous,
    Next,
    Window,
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
        Icon::Stop => rect((-0.35, -0.35), (0.35, 0.35)),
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
                line((0.2, -0.25), (0.4, 0.0));
                line((0.4, 0.0), (0.2, 0.25));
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

pub fn icon_button(ui: &mut egui::Ui, icon: Icon, label: &str, enabled: bool) -> egui::Response {
    let response = ui.add_enabled(
        enabled,
        egui::Button::new("").min_size(egui::vec2(40.0, 40.0)),
    );
    response
        .widget_info(|| egui::WidgetInfo::labeled(egui::accesskit::Role::Button, enabled, label));
    paint_icon(
        ui.painter(),
        response.rect.center(),
        icon,
        20.0,
        if enabled { TEXT } else { BOUNDARY },
    );
    if response.has_focus() {
        ui.painter().rect_stroke(
            response.rect.expand(2.0),
            6.0,
            Stroke::new(2.0, ACCENT),
            egui::StrokeKind::Outside,
        );
    }
    response.on_hover_text(label)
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
    fn text_and_meaningful_boundaries_meet_design_contrast() {
        for background in [BACKGROUND, PANEL, RAISED] {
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
