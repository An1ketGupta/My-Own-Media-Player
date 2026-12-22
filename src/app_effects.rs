//! Sound effects, picture effects and bookmarks of the application shell.
use super::*;
use crate::ui::{Feature, Panel};
use media_player::adjust::{Colors, Deinterlace, Picture, STRENGTHS};
use media_player::controller::Generation;
use media_player::effects::{
    self, BANDS, Compressor, Equalizer, FileSound, GAIN_LIMIT, PITCH_LIMIT, PRESETS, Passthrough,
    SoundSettings, Spatial, StereoMode,
};
use media_player::i18n::tr;
use media_player::persistence::{BookmarkChange, Request};
use media_player::shortcuts::Command;
use media_player::storage::Bookmark;
use media_player::tr;

#[derive(Default)]
pub(super) struct Effects {
    pub sound: SoundSettings,
    panel: Option<Panel>,
    /// Picture asked for but not yet accepted by the busy engine worker.
    picture: Option<(Generation, Picture)>,
    file_sound: Option<(Generation, FileSound)>,
    bookmarks: Option<(PathBuf, Vec<Bookmark>)>,
    /// Bookmark whose name is being typed.
    editing: Option<(i64, String)>,
}
impl Effects {
    pub fn is_open(&self, panel: Panel) -> bool {
        self.panel == Some(panel)
    }
    pub fn any_open(&self) -> bool {
        self.panel.is_some()
    }
    pub fn open(&mut self, panel: Panel) {
        self.panel = Some(panel);
    }
    pub fn close(&mut self) {
        self.panel = None;
    }
    pub fn editing_text(&self) -> bool {
        self.editing.is_some() && self.is_open(Panel::Bookmarks)
    }
}

fn named(response: &egui::Response, role: egui::accesskit::Role, name: &str) {
    response.widget_info(|| egui::WidgetInfo::labeled(role, response.enabled(), name));
}

impl FoundationApp {
    fn current<T: Copy>(&self, pending: Option<(Generation, T)>) -> Option<T> {
        pending
            .filter(|(generation, _)| *generation == self.snapshot.state.generation)
            .map(|(_, value)| value)
    }
    fn file_open(&self) -> bool {
        matches!(self.snapshot.state.phase, Phase::Ready | Phase::Ended)
    }

    // ---------------------------------------------------------------- per-frame work

    /// Hand changes to the engine worker. A busy worker gets them on a later frame, so moving a
    /// slider never loses its last value.
    pub(super) fn effects_tick(&mut self) {
        let Some(worker) = &self.worker else {
            return;
        };
        if self.library.started && self.snapshot.sound != self.effects.sound {
            worker.set_sound(self.effects.sound);
        }
        match self.effects.picture {
            Some((generation, picture)) if generation == self.snapshot.state.generation => {
                if worker.set_picture(picture) {
                    self.snapshot.picture = picture;
                    self.effects.picture = None;
                }
            }
            _ => self.effects.picture = None,
        }
        match self.effects.file_sound {
            Some((generation, sound)) if generation == self.snapshot.state.generation => {
                if worker.set_file_sound(sound) {
                    self.snapshot.file_sound = sound;
                    self.effects.file_sound = None;
                }
            }
            _ => self.effects.file_sound = None,
        }
    }

    // ---------------------------------------------------------------- picture

    pub(super) fn shown_picture(&self) -> Picture {
        self.current(self.effects.picture)
            .unwrap_or(self.snapshot.picture)
    }
    pub(super) fn request_picture(&mut self, picture: Picture) -> bool {
        let video = self.file_open() && self.snapshot.has_video;
        if video {
            self.effects.picture = Some((self.snapshot.state.generation, picture));
        }
        video
    }
    pub(super) fn rotated(&self, turns: u8) -> Action {
        let mut picture = self.shown_picture();
        picture.turns = (picture.turns + turns) % 4;
        let message = match picture.turns {
            0 => tr!("Rotation: {}", tr("None")),
            turns => tr!("Rotation: {}", format!("{}°", u32::from(turns) * 90)),
        };
        Action::Feature(Feature::Picture(picture, message))
    }
    pub(super) fn deinterlaced(&self, mode: Deinterlace) -> Action {
        let mut picture = self.shown_picture();
        picture.deinterlace = mode;
        Action::Feature(Feature::Picture(
            picture,
            tr!("Deinterlacing: {}", tr(mode.label())),
        ))
    }

    /// Entries of the Video menu below aspect ratio, crop and zoom.
    pub(super) fn picture_effects_menu(&mut self, ui: &mut egui::Ui) {
        let picture = self.shown_picture();
        ui.menu_button(tr("Rotate and flip"), |ui| {
            self.command_item(ui, true, tr("Rotate a quarter turn"), Command::Rotate);
            for (text, on, change) in [
                (
                    tr("Flip left to right"),
                    picture.flip_horizontal,
                    Picture {
                        flip_horizontal: !picture.flip_horizontal,
                        ..picture
                    },
                ),
                (
                    tr("Flip top to bottom"),
                    picture.flip_vertical,
                    Picture {
                        flip_vertical: !picture.flip_vertical,
                        ..picture
                    },
                ),
            ] {
                let state = if on { tr("off") } else { tr("on") };
                let message = format!("{text}: {state}");
                self.choice(ui, on, text.into(), Feature::Picture(change, message));
            }
        });
        for (title, current, sharpen) in [
            (tr("Sharpen"), picture.sharpen, true),
            (tr("Reduce noise"), picture.denoise, false),
        ] {
            ui.menu_button(title, |ui| {
                for (index, label) in STRENGTHS.iter().enumerate() {
                    let label = tr(label);
                    let level = index as u8;
                    let mut change = picture;
                    if sharpen {
                        change.sharpen = level;
                    } else {
                        change.denoise = level;
                    }
                    let message = format!("{title}: {label}");
                    self.choice(
                        ui,
                        current == level,
                        label.into(),
                        Feature::Picture(change, message),
                    );
                }
            });
        }
        let label = self.features.menu(tr("Deinterlace"), Command::Deinterlace);
        ui.menu_button(label, |ui| {
            for mode in Deinterlace::ALL {
                if ui
                    .selectable_label(picture.deinterlace == mode, tr(mode.label()))
                    .clicked()
                {
                    let action = self.deinterlaced(mode);
                    let ctx = ui.ctx().clone();
                    self.enqueue(action, &ctx);
                    ui.close();
                }
            }
            ui.colored_label(
                ui::SECONDARY,
                tr("Removes the comb lines of TV and DVD recordings."),
            );
        });
        let smooth = Picture {
            smooth_bands: !picture.smooth_bands,
            ..picture
        };
        let state = if smooth.smooth_bands {
            tr("on")
        } else {
            tr("off")
        };
        self.choice(
            ui,
            picture.smooth_bands,
            tr("Smooth color bands").into(),
            Feature::Picture(smooth, format!("{}: {state}", tr("Smooth color bands"))),
        );
        self.command_item(ui, true, tr("Colors…"), Command::Colors);
        if ui
            .add_enabled(
                picture != Picture::default(),
                egui::Button::new(tr("Reset picture")),
            )
            .clicked()
        {
            let ctx = ui.ctx().clone();
            let reset = Feature::Picture(Picture::default(), tr("Picture back to normal").into());
            self.enqueue(Action::Feature(reset), &ctx);
            ui.close();
        }
    }

    fn colors_panel(&mut self, ui: &mut egui::Ui) {
        if !(self.file_open() && self.snapshot.has_video) {
            ui.label(tr("Open a video to change its colors."));
            return;
        }
        let mut picture = self.shown_picture();
        let before = picture;
        let colors = &mut picture.colors;
        for (name, value) in [
            (tr("Brightness"), &mut colors.brightness),
            (tr("Contrast"), &mut colors.contrast),
            (tr("Saturation"), &mut colors.saturation),
            (tr("Hue"), &mut colors.hue),
            (tr("Gamma"), &mut colors.gamma),
        ] {
            ui.horizontal(|ui| {
                ui.add_sized([80.0, 20.0], egui::Label::new(name));
                ui.spacing_mut().slider_width = 200.0;
                let slider = ui.add(egui::Slider::new(value, -100..=100));
                named(&slider, egui::accesskit::Role::Slider, name);
            });
        }
        if ui
            .add_enabled(
                before.colors != Colors::default(),
                egui::Button::new(tr("Reset")),
            )
            .clicked()
        {
            picture.colors = Colors::default();
        }
        ui.colored_label(
            ui::SECONDARY,
            tr("The next file starts with normal colors."),
        );
        if picture != before {
            self.request_picture(picture);
            ui.ctx().request_repaint();
        }
    }

    // ---------------------------------------------------------------- sound

    pub(super) fn shown_file_sound(&self) -> FileSound {
        self.current(self.effects.file_sound)
            .unwrap_or(self.snapshot.file_sound)
    }
    pub(super) fn set_file_sound(&mut self, sound: FileSound, message: String) {
        if self.snapshot.state.phase != Phase::Ready {
            return self.refuse(false);
        }
        self.effects.file_sound = Some((self.snapshot.state.generation, sound));
        self.say(message);
    }
    pub(super) fn pitched(&self, delta: i32) -> Action {
        let mut sound = self.shown_file_sound();
        sound.semitones = (sound.semitones + delta).clamp(-PITCH_LIMIT, PITCH_LIMIT);
        let message = tr!("Pitch: {}", effects::pitch_label(sound.semitones));
        Action::Feature(Feature::FileSound(sound, message))
    }

    /// Entries of the Audio menu for effects and channels.
    pub(super) fn sound_effects_menu(&mut self, ui: &mut egui::Ui) {
        self.command_item(
            ui,
            true,
            tr("Equalizer and effects…"),
            Command::SoundEffects,
        );
        ui.menu_button(tr("Surround passthrough"), |ui| {
            for mode in Passthrough::ALL {
                let selected = self.effects.sound.passthrough == *mode;
                if ui.selectable_label(selected, tr(mode.label())).clicked() {
                    self.effects.sound.passthrough = *mode;
                    ui.ctx().request_repaint();
                    ui.close();
                }
            }
            ui.set_max_width(300.0);
            ui.colored_label(
                ui::SECONDARY,
                tr("Sends surround sound unchanged to a receiver. Sound effects do not apply to it, and the receiver sets the volume."),
            );
        });
        let sound = self.shown_file_sound();
        ui.add_enabled_ui(self.snapshot.state.phase == Phase::Ready, |ui| {
            ui.menu_button(tr("Stereo mode"), |ui| {
                for mode in StereoMode::ALL {
                    let change = FileSound {
                        stereo: *mode,
                        ..sound
                    };
                    self.choice(
                        ui,
                        sound.stereo == *mode,
                        tr(mode.label()).into(),
                        Feature::FileSound(change, tr!("Stereo mode: {}", tr(mode.label()))),
                    );
                }
            });
            ui.label(tr!("Pitch: {}", effects::pitch_label(sound.semitones)));
            ui.horizontal(|ui| {
                for (text, hint, command, delta) in [
                    (
                        tr("Lower"),
                        tr("Lower the pitch by one semitone"),
                        Command::PitchDown,
                        -1,
                    ),
                    (
                        tr("Higher"),
                        tr("Raise the pitch by one semitone"),
                        Command::PitchUp,
                        1,
                    ),
                    (
                        tr("Normal"),
                        tr("Return to the normal pitch"),
                        Command::PitchUp,
                        -sound.semitones,
                    ),
                ] {
                    let hint = if text == tr("Normal") {
                        hint.to_owned()
                    } else {
                        self.features.tip(hint, command)
                    };
                    if ui.button(text).on_hover_text(hint).clicked() {
                        let action = self.pitched(delta);
                        let ctx = ui.ctx().clone();
                        self.enqueue(action, &ctx);
                    }
                }
            });
        });
    }

    fn sound_panel(&mut self, ui: &mut egui::Ui) {
        let sound = &mut self.effects.sound;
        let before = *sound;
        ui.horizontal_wrapped(|ui| {
            ui.checkbox(&mut sound.equalizer.enabled, tr("Equalizer"));
            let current = sound.equalizer.preset().map_or(tr("Custom"), tr);
            let preset = egui::ComboBox::from_id_salt("equalizer-preset")
                .selected_text(current)
                .height(400.0)
                .show_ui(ui, |ui| {
                    for (name, gains) in PRESETS {
                        if ui.selectable_label(tr(name) == current, tr(name)).clicked() {
                            sound.equalizer.choose(*gains);
                        }
                    }
                });
            named(
                &preset.response,
                egui::accesskit::Role::ComboBox,
                &tr!("Equalizer preset, now {}", current),
            );
            let changed = Equalizer {
                enabled: false,
                ..sound.equalizer
            } != Equalizer::default();
            if ui
                .add_enabled(changed, egui::Button::new(tr("Reset")))
                .clicked()
            {
                sound.equalizer = Equalizer {
                    enabled: sound.equalizer.enabled,
                    ..Equalizer::default()
                };
            }
        });
        ui.add_enabled_ui(sound.equalizer.enabled, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                let Equalizer { preamp, gains, .. } = &mut sound.equalizer;
                gain_slider(ui, 52.0, preamp, tr("Preamp"), tr("Preamp"));
                ui.separator();
                for (band, gain) in BANDS.iter().zip(gains) {
                    let (short, long) = if *band >= 1000 {
                        (format!("{}k", band / 1000), format!("{} kHz", band / 1000))
                    } else {
                        (band.to_string(), format!("{band} Hz"))
                    };
                    gain_slider(ui, 40.0, gain, &short, &long);
                }
            });
        });
        ui.separator();
        ui.checkbox(&mut sound.normalize, tr("Even out volume"))
            .on_hover_text(tr("Makes quiet scenes louder and loud scenes quieter"));
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Compressor"));
            for mode in Compressor::ALL {
                if ui
                    .selectable_label(sound.compressor == *mode, tr(mode.label()))
                    .on_hover_text(tr("Softens sudden loud sounds, for example at night"))
                    .clicked()
                {
                    sound.compressor = *mode;
                }
            }
        });
        ui.horizontal_wrapped(|ui| {
            ui.label(tr("Surround effect"));
            for mode in Spatial::ALL {
                let hint = match mode {
                    Spatial::Off => tr("Leave the sound as it is"),
                    Spatial::Headphones => tr("Makes stereo less tiring on headphones"),
                    Spatial::Wide => tr("Spreads left and right further apart"),
                    Spatial::Room => tr("Adds the echo of a room"),
                };
                if ui
                    .selectable_label(sound.spatial == *mode, tr(mode.label()))
                    .on_hover_text(hint)
                    .clicked()
                {
                    sound.spatial = *mode;
                }
            }
        });
        if *sound != before {
            ui.ctx().request_repaint();
        }
        let passing = sound.passthrough != Passthrough::Off;
        ui.colored_label(
            ui::SECONDARY,
            if passing {
                tr("Used for every file, except sound sent unchanged to a receiver.")
            } else {
                tr("Used for every file until you change it.")
            },
        );
    }

    // ---------------------------------------------------------------- bookmarks

    /// Bookmarks of the open file.
    pub(super) fn bookmarks(&self) -> &[Bookmark] {
        self.effects
            .bookmarks
            .as_ref()
            .filter(|(path, _)| {
                self.file_open() && self.snapshot.state.media.as_ref() == Some(path)
            })
            .map_or(&[], |(_, list)| list)
    }
    pub(super) fn request_bookmarks(&mut self) {
        self.effects.bookmarks = None;
        self.effects.editing = None;
        self.send_bookmark(BookmarkChange::None);
    }
    fn send_bookmark(&mut self, change: BookmarkChange) -> bool {
        self.snapshot
            .state
            .media
            .clone()
            .is_some_and(|path| self.library_request(Request::Bookmarks(path, change)))
    }
    pub(super) fn add_bookmark(&mut self) {
        let state = &self.snapshot.state;
        let Some(position) = self
            .keyboard_seek
            .or(state.position)
            .filter(|_| state.phase == Phase::Ready && state.seekable)
        else {
            return self.refuse(false);
        };
        let position_ms = (position * 1000.0).round() as i64;
        self.change_bookmark(BookmarkChange::Add { position_ms });
    }
    pub(super) fn change_bookmark(&mut self, change: BookmarkChange) {
        if !self.send_bookmark(change) && self.library.persistence.is_none() {
            self.warning = Some(tr("Bookmarks are unavailable right now.").into());
        }
    }
    pub(super) fn bookmarks_changed(
        &mut self,
        path: PathBuf,
        list: Vec<Bookmark>,
        change: BookmarkChange,
    ) {
        if self.snapshot.state.media.as_ref() != Some(&path) {
            return;
        }
        if let BookmarkChange::Add { position_ms } = change {
            let time = interaction::timestamp(Some(position_ms as f64 / 1000.0));
            self.say(tr!("Bookmark at {}", time));
        }
        self.effects.bookmarks = Some((path, list));
    }

    /// Bookmark entries of the Playback menu.
    pub(super) fn bookmark_menu(&mut self, ui: &mut egui::Ui, seekable: bool) {
        ui.menu_button(tr("Bookmarks"), |ui| {
            self.command_item(
                ui,
                seekable,
                tr("Add a bookmark here"),
                Command::AddBookmark,
            );
            self.command_item(ui, true, tr("Edit bookmarks…"), Command::Bookmarks);
            let bookmarks = self.bookmarks().to_vec();
            if bookmarks.is_empty() {
                return;
            }
            ui.separator();
            egui::ScrollArea::vertical()
                .max_height(320.0)
                .show(ui, |ui| {
                    for bookmark in bookmarks {
                        let seconds = bookmark.position_ms as f64 / 1000.0;
                        let time = interaction::timestamp(Some(seconds));
                        let entry = egui::Button::new(format!("{time}  {}", bookmark.name));
                        if ui.add_enabled(seekable, entry).clicked() {
                            let ctx = ui.ctx().clone();
                            self.enqueue(Action::Seek(seconds), &ctx);
                            ui.close();
                        }
                    }
                });
        });
    }

    fn bookmark_panel(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let state = &self.snapshot.state;
        let seekable = state.phase == Phase::Ready && state.seekable;
        self.command_item(
            ui,
            seekable,
            tr("Add a bookmark here"),
            Command::AddBookmark,
        );
        if !self.file_open() {
            ui.label(tr("Open a file to see its bookmarks."));
            return;
        }
        let bookmarks = self.bookmarks().to_vec();
        if bookmarks.is_empty() {
            ui.colored_label(ui::SECONDARY, tr("This file has no bookmarks yet."));
            return;
        }
        egui::ScrollArea::vertical()
            .max_height((ctx.content_rect().height() - 220.0).clamp(100.0, 400.0))
            .show(ui, |ui| {
                for bookmark in bookmarks {
                    self.bookmark_row(ui, &bookmark, seekable);
                }
            });
    }
    fn bookmark_row(&mut self, ui: &mut egui::Ui, bookmark: &Bookmark, seekable: bool) {
        let ctx = ui.ctx().clone();
        let name = &bookmark.name;
        ui.horizontal(|ui| {
            let seconds = bookmark.position_ms as f64 / 1000.0;
            let time = interaction::timestamp(Some(seconds));
            let go = ui.add_enabled(
                seekable,
                egui::Button::new(&time).min_size(egui::vec2(76.0, 36.0)),
            );
            named(
                &go,
                egui::accesskit::Role::Button,
                &tr!("Go to {} at {}", name, time),
            );
            if go.clicked() {
                self.enqueue(Action::Seek(seconds), &ctx);
            }
            let editing = self
                .effects
                .editing
                .as_ref()
                .filter(|(id, _)| *id == bookmark.id);
            let mut text = editing.map_or_else(|| name.clone(), |(_, text)| text.clone());
            let field = ui.add(
                egui::TextEdit::singleline(&mut text)
                    .id_salt(("bookmark", bookmark.id))
                    .char_limit(120)
                    .desired_width(220.0),
            );
            let label = tr!("Name of the bookmark at {}", time);
            field.widget_info(|| egui::WidgetInfo {
                label: Some(label.clone()),
                ..egui::WidgetInfo::text_edit(true, &text, &text, "")
            });
            if field.lost_focus() {
                // An emptied name goes back to what it was.
                let text = text.trim().to_owned();
                if !text.is_empty() && text != *name {
                    self.change_bookmark(BookmarkChange::Rename {
                        id: bookmark.id,
                        name: text,
                    });
                }
                if self
                    .effects
                    .editing
                    .as_ref()
                    .is_some_and(|(id, _)| *id == bookmark.id)
                {
                    self.effects.editing = None;
                }
            } else if field.has_focus() {
                self.effects.editing = Some((bookmark.id, text));
            }
            let delete = ui.button(tr("Delete"));
            named(
                &delete,
                egui::accesskit::Role::Button,
                &tr!("Delete {}", name),
            );
            if delete.clicked() {
                let change = BookmarkChange::Delete(bookmark.id);
                self.enqueue(Action::Feature(Feature::Bookmark(change)), &ctx);
            }
        });
    }

    // ---------------------------------------------------------------- windows

    pub(super) fn effect_panels(&mut self, ctx: &egui::Context) {
        let Some(panel) = self.effects.panel else {
            return;
        };
        let title = match panel {
            Panel::Sound => tr("Equalizer and sound effects"),
            Panel::Colors => tr("Picture colors"),
            _ => tr("Bookmarks"),
        };
        let mut open = true;
        egui::Window::new(title)
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| match panel {
                Panel::Sound => {
                    egui::ScrollArea::vertical()
                        .max_height((ctx.content_rect().height() - 110.0).max(160.0))
                        .show(ui, |ui| self.sound_panel(ui));
                }
                Panel::Colors => self.colors_panel(ui),
                _ => self.bookmark_panel(ui),
            });
        if !open {
            self.effects.close();
        }
    }

    /// Values for developer verification records.
    pub(super) fn effects_record(&self) -> serde_json::Value {
        let engine: std::collections::BTreeMap<_, _> =
            self.snapshot.engine_values.iter().cloned().collect();
        serde_json::json!({
            "engine": engine,
            "preset": self.effects.sound.equalizer.preset(),
            "equalizer": self.effects.sound.equalizer.enabled,
            "passthrough": self.effects.sound.passthrough.name(),
            "passthrough_refused": self.snapshot.passthrough_refused,
            "pitch": self.shown_file_sound().semitones,
            "stereo": self.shown_file_sound().stereo.name(),
            "brightness": self.shown_picture().colors.brightness,
            "panel_open": self.effects.any_open(),
            "bookmarks": self.bookmarks().iter().map(|b| (b.position_ms, b.name.clone())).collect::<Vec<_>>(),
        })
    }
}

fn gain_slider(ui: &mut egui::Ui, width: f32, value: &mut f64, short: &str, long: &str) {
    ui.vertical(|ui| {
        ui.set_width(width);
        ui.spacing_mut().slider_width = 110.0;
        ui.vertical_centered(|ui| {
            ui.small(format!("{value:+}"));
            let slider = ui.add(
                egui::Slider::new(value, -GAIN_LIMIT..=GAIN_LIMIT)
                    .step_by(0.5)
                    .vertical()
                    .show_value(false),
            );
            named(
                &slider,
                egui::accesskit::Role::Slider,
                &tr!("{}, {} decibels", long, format!("{value:+}")),
            );
            ui.small(short);
        });
    });
}
