use super::features::{chord_of, works_with_focus};
use super::library::{Confirm, HISTORY_CLEARED};
use super::*;
use media_player::interaction::MAX_VOLUME;
use media_player::shortcuts::Command;
use media_player::tracks::{self, TrackKind};

impl FoundationApp {
    pub(super) fn toggle_panel(&mut self, panel: ui::Panel) {
        let was_open = match panel {
            ui::Panel::Settings => self.settings_open,
            ui::Panel::Diagnostics => self.diagnostics_open,
            ui::Panel::Help => self.help_open,
            ui::Panel::Path => self.path_open,
            ui::Panel::Jump => self.features.jump_open,
            ui::Panel::Information => self.features.information_open,
            ui::Panel::FindSubtitles => self.subtitle_search.open,
            ui::Panel::Sound | ui::Panel::Colors | ui::Panel::Bookmarks => {
                self.effects.is_open(panel)
            }
        };
        self.close_panels();
        match panel {
            ui::Panel::Settings => self.settings_open = !was_open,
            ui::Panel::Diagnostics => self.diagnostics_open = !was_open,
            ui::Panel::Help => self.help_open = !was_open,
            ui::Panel::Path => {
                self.path_open = !was_open;
                self.path_error = None;
                self.focus_path = true;
            }
            ui::Panel::Jump => {
                self.features.jump_open = !was_open;
                self.open_jump();
            }
            ui::Panel::Information => self.features.information_open = !was_open,
            ui::Panel::FindSubtitles => {
                self.subtitle_search.open = !was_open && self.offers_subtitle_search()
            }
            ui::Panel::Sound | ui::Panel::Colors | ui::Panel::Bookmarks => {
                if !was_open {
                    self.effects.open(panel);
                }
            }
        }
    }
    pub(super) fn close_panels(&mut self) {
        self.settings_open = false;
        self.diagnostics_open = false;
        self.help_open = false;
        self.path_open = false;
        self.features.jump_open = false;
        self.features.information_open = false;
        self.subtitle_search.open = false;
        self.features.recording = None;
        self.effects.close();
    }
    pub(super) fn enqueue(&mut self, action: Action, ctx: &egui::Context) {
        self.actions.push(action);
        self.last_interaction = Instant::now();
        ctx.request_repaint();
    }
    pub(super) fn dispatch(&mut self, action: Action, ctx: &egui::Context) {
        match action {
            Action::Feature(feature) => self.dispatch_feature(feature, ctx),
            Action::Open(path) => self.open(path),
            Action::OpenWithSubtitles(path, subtitles) => self.open_with(path, subtitles),
            Action::OpenDialog => self.start_picker(media_player::engine::PickerKind::Media, ctx),
            Action::SubtitleDialog => {
                if self.snapshot.state.phase == Phase::Ready {
                    self.start_picker(media_player::engine::PickerKind::Subtitle, ctx);
                } else {
                    self.warning = Some(tr("Open a video first, then load subtitles.").into());
                }
            }
            Action::AddSubtitle(path) => {
                if self.snapshot.state.phase != Phase::Ready {
                    self.warning = Some(tr("Open a video first, then load subtitles.").into());
                } else if !self
                    .worker
                    .as_ref()
                    .is_some_and(|worker| worker.add_subtitle(path))
                {
                    self.warning =
                        Some(tr("Playback is busy. Try loading the subtitle again.").into());
                }
            }
            Action::SelectTrack(kind, id) => {
                if !self
                    .worker
                    .as_ref()
                    .is_some_and(|worker| worker.select_track(kind, id))
                {
                    self.warning = Some(tr("That track is no longer available.").into());
                }
            }
            Action::SubtitleDelay(delta) => {
                let base = self
                    .requested_delay
                    .filter(|(generation, _)| *generation == self.snapshot.state.generation)
                    .map_or(self.snapshot.subtitle_delay, |(_, delay)| delay);
                self.set_delay(tracks::clamp_delay(base + delta));
            }
            Action::ResetSubtitleDelay => self.set_delay(0.0),
            Action::TogglePlay => {
                if self.snapshot.state.phase == Phase::Ended {
                    // Replay reloads the same entry at zero without an old resume point.
                    if self.library.queue.active().is_some() {
                        self.open_active(Vec::new(), false, false);
                    } else if let Some(path) = self.snapshot.state.media.clone() {
                        self.open(path);
                    }
                } else if self.snapshot.state.phase == Phase::Empty
                    && !self.library.queue.is_empty()
                {
                    self.dispatch(Action::PlayQueue, ctx);
                } else if self.snapshot.state.phase == Phase::Ready {
                    let paused = !self
                        .requested_pause
                        .map_or(self.snapshot.state.paused, |(_, paused)| paused);
                    if self.worker.as_ref().is_some_and(|w| w.pause(paused)) {
                        self.requested_pause = Some((self.snapshot.state.generation, paused));
                    } else {
                        self.warning = Some(tr("Playback is busy. Try again.").into());
                    }
                }
            }
            Action::Stop => {
                // Stop saves eligible progress and keeps the queue available.
                self.capture(false);
                self.stop_playback();
            }
            Action::Seek(target) => {
                if self
                    .worker
                    .as_ref()
                    .is_some_and(|worker| worker.seek(target))
                {
                    self.keyboard_seek = Some(target);
                }
            }
            Action::RelativeSeek(delta) => {
                if self.snapshot.state.seekable
                    && let Some(target) = media_player::controller::seek_target(
                        self.keyboard_seek,
                        self.snapshot.state.position,
                        delta,
                        self.snapshot.state.duration,
                    )
                {
                    self.dispatch(Action::Seek(target), ctx);
                }
            }
            Action::Volume(delta) => {
                let mut next = self.transport;
                next.volume = (next.volume + delta).clamp(0.0, MAX_VOLUME);
                self.apply_transport(next);
            }
            Action::Mute => {
                let mut next = self.transport;
                next.muted = !next.muted;
                self.apply_transport(next);
            }
            Action::Speed(speed) => {
                let mut next = self.transport;
                next.speed = speed;
                self.apply_transport(next);
            }
            Action::Fullscreen => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            }
            Action::Retry => {
                if let Some(worker) = &self.worker {
                    worker.retry();
                }
            }
            Action::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Action::PlayFiles(paths, subtitles) => {
                self.library.source = None;
                self.play_paths(paths, subtitles, ctx);
            }
            Action::AddFiles(paths) => self.add_paths(paths),
            Action::AddDialog => self.start_picker(media_player::engine::PickerKind::AddMedia, ctx),
            Action::ImportDialog => {
                self.start_picker(media_player::engine::PickerKind::ImportPlaylist, ctx)
            }
            Action::ExportDialog => {
                if self.library.queue.is_empty() {
                    self.warning = Some(tr("Add items to the queue before exporting.").into());
                } else {
                    self.start_picker(media_player::engine::PickerKind::ExportPlaylist, ctx);
                }
            }
            Action::Import(path) => {
                self.library.play_import = self.library.queue.is_empty();
                if self.library.persistence.is_none() {
                    self.warning = Some(tr("Playlists are unavailable right now.").into());
                } else {
                    self.library_request(media_player::persistence::Request::Import(path));
                }
            }
            Action::Export(path) => {
                let entries = self.queue_labels();
                self.library_request(media_player::persistence::Request::Export { path, entries });
            }
            Action::Next => self.step(true),
            Action::Previous => self.step(false),
            Action::SelectEntry(id) => self.select_entry(id),
            Action::RemoveEntry(id) => self.remove_entry(id),
            Action::MoveEntry(id, to) => {
                if self.library.queue.move_entry(id, to) {
                    self.library.queue_dirty = true;
                }
            }
            Action::ClearQueue => self.clear_queue(),
            Action::SetRepeat(repeat) => {
                self.library.queue.set_repeat(repeat);
                self.library.queue_dirty = true;
            }
            // The mini view hides the queue, so asking for it there means showing it.
            Action::ToggleQueue if self.window.mini => {
                self.library.queue_open = true;
                self.set_mini(false, ctx);
            }
            Action::ToggleQueue => self.library.queue_open = !self.library.queue_open,
            Action::PlayQueue => {
                if self.library.queue.active().is_none()
                    && let Some(first) = self.library.queue.entries().first().map(|e| e.id)
                {
                    self.library.queue.select(first);
                }
                self.open_active(Vec::new(), false, true);
            }
            Action::StartOver => self.start_over(),
            Action::SavePlaylist(as_new) => self.save_playlist(as_new),
            Action::ReplacePlaylist(id, revision) => self.replace_playlist(id, revision),
            Action::ClearHistory => self.clear_history(),
            Action::LoadPlaylist(id) => {
                self.library_request(media_player::persistence::Request::LoadPlaylist(id));
            }
            Action::DeletePlaylist(id) => {
                if self
                    .library
                    .source
                    .as_ref()
                    .is_some_and(|(source, ..)| *source == id)
                {
                    self.library.source = None;
                }
                self.library_request(media_player::persistence::Request::DeletePlaylist(id));
            }
            Action::ResolveQueue(keep) => {
                let latest = self.library.queue_conflict.take().flatten();
                self.library_request(media_player::persistence::Request::ReloadQueue);
                if keep {
                    self.library.queue_dirty = true;
                } else if let Some(snapshot) = latest {
                    self.capture(false);
                    self.stop_playback();
                    self.library
                        .queue
                        .restore(snapshot.entries, snapshot.active, snapshot.repeat);
                    self.library.source = None;
                }
            }
        }
    }
    pub(super) fn start_picker(
        &mut self,
        kind: media_player::engine::PickerKind,
        ctx: &egui::Context,
    ) {
        if self.picker.is_some() || !self.engine_available {
            return;
        }
        let repaint = ctx.clone();
        match media_player::engine::MediaPicker::start(kind, move || repaint.request_repaint()) {
            Ok(picker) => self.picker = Some(picker),
            Err(_) => {
                self.warning = Some(tr("The file picker could not start. Try Open path.").into())
            }
        }
    }
    fn set_delay(&mut self, delay: f64) {
        if self.snapshot.state.phase != Phase::Ready {
            return;
        }
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.set_subtitle_delay(delay))
        {
            self.requested_delay = Some((self.snapshot.state.generation, delay));
            self.notice = Some((
                tr!("Subtitle delay {}", tracks::delay_label(delay)),
                Instant::now(),
            ));
        } else {
            self.warning = Some(tr("Playback is busy. Try the delay again.").into());
        }
    }
    /// Delay shown to the user: the pending request, otherwise the confirmed value.
    pub(super) fn shown_delay(&self) -> f64 {
        self.requested_delay
            .filter(|(generation, _)| *generation == self.snapshot.state.generation)
            .map_or(self.snapshot.subtitle_delay, |(_, delay)| delay)
    }
    pub(super) fn apply_preferences(&mut self) {
        match (
            tracks::parse_languages(&self.audio_languages),
            tracks::parse_languages(&self.subtitle_languages),
        ) {
            (Ok(audio), Ok(subtitles)) => {
                let next = TrackPreferences {
                    audio_languages: audio,
                    subtitle_languages: subtitles,
                    subtitle_mode: self.preferences.subtitle_mode,
                };
                if self
                    .worker
                    .as_ref()
                    .is_some_and(|worker| worker.set_preferences(next.clone()))
                {
                    self.preferences = next;
                    self.preference_error = None;
                } else {
                    self.preference_error = Some(tr("Settings are busy. Try again.").into());
                }
            }
            (Err(error), _) | (_, Err(error)) => self.preference_error = Some(error),
        }
    }
    /// Audio or subtitle choices for the current item. IDs come from the engine, never positions.
    pub(super) fn track_list(&mut self, ui: &mut egui::Ui, kind: TrackKind) {
        let ctx = ui.ctx().clone();
        let ready = self.snapshot.state.phase == Phase::Ready;
        let items: Vec<(i64, String, bool)> = self
            .snapshot
            .tracks
            .iter()
            .filter(|track| track.kind == kind)
            .map(|track| (track.id, track.label(), track.selected))
            .collect();
        ui.add_enabled_ui(ready, |ui| {
            if kind == TrackKind::Subtitle {
                let off = !items.iter().any(|(_, _, selected)| *selected);
                if ui.selectable_label(off, tr("Off")).clicked() && !off {
                    self.enqueue(Action::SelectTrack(kind, None), &ctx);
                    ui.close();
                }
            }
            if items.is_empty() {
                ui.colored_label(
                    ui::SECONDARY,
                    match (kind, ready) {
                        (_, false) => tr("Open a file to choose tracks"),
                        (TrackKind::Audio, true) => tr("No audio tracks"),
                        _ => tr("No subtitles in this file"),
                    },
                );
            }
            for (id, label, selected) in items {
                if ui.selectable_label(selected, label).clicked() && !selected {
                    self.enqueue(Action::SelectTrack(kind, Some(id)), &ctx);
                    ui.close();
                }
            }
        });
    }
    pub(super) fn subtitle_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let ready = self.snapshot.state.phase == Phase::Ready;
        self.track_list(ui, TrackKind::Subtitle);
        ui.separator();
        if ui
            .add_enabled(
                ready && self.picker.is_none(),
                egui::Button::new(
                    self.features
                        .menu(tr("Load subtitle file…"), Command::LoadSubtitles),
                ),
            )
            .clicked()
        {
            self.enqueue(Action::SubtitleDialog, &ctx);
            ui.close();
        }
        if self.offers_subtitle_search()
            && ui
                .add_enabled(
                    self.can_find_subtitles(),
                    egui::Button::new(
                        self.features
                            .menu(tr("Find subtitles online…"), Command::FindSubtitles),
                    ),
                )
                .on_disabled_hover_text(tr("Open a video first"))
                .clicked()
        {
            self.enqueue(
                Action::Feature(ui::Feature::Panel(ui::Panel::FindSubtitles)),
                &ctx,
            );
            ui.close();
        }
        ui.separator();
        ui.label(tr!("Delay: {}", tracks::delay_label(self.shown_delay())));
        ui.add_enabled_ui(ready, |ui| {
            ui.horizontal(|ui| {
                if ui
                    .button(tr("Earlier"))
                    .on_hover_text(self.features.tip(
                        tr("Show subtitles 0.1 seconds earlier"),
                        Command::SubtitleEarlier,
                    ))
                    .clicked()
                {
                    self.enqueue(Action::SubtitleDelay(-tracks::DELAY_STEP), &ctx);
                }
                if ui
                    .button(tr("Later"))
                    .on_hover_text(self.features.tip(
                        tr("Show subtitles 0.1 seconds later"),
                        Command::SubtitleLater,
                    ))
                    .clicked()
                {
                    self.enqueue(Action::SubtitleDelay(tracks::DELAY_STEP), &ctx);
                }
                if ui.button(tr("Reset")).clicked() {
                    self.enqueue(Action::ResetSubtitleDelay, &ctx);
                }
            });
        });
        ui.separator();
        self.subtitle_appearance(ui);
    }
    pub(super) fn apply_transport(&mut self, settings: TransportSettings) {
        if self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.set_transport(settings))
        {
            self.transport = settings;
        } else {
            self.warning = Some(tr("Playback is busy. Try the control again.").into());
        }
    }
    pub(super) fn handle_input(&mut self, ctx: &egui::Context) {
        self.fullscreen = ctx
            .input(|i| i.viewport().fullscreen)
            .unwrap_or(self.fullscreen);
        let interacted =
            ctx.input(|i| i.pointer.delta() != egui::Vec2::ZERO || !i.events.is_empty());
        if interacted {
            self.last_interaction = Instant::now();
        }
        if self.picker.is_some() {
            return;
        }
        let popup_open = egui::Popup::is_any_open(ctx);
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape)) {
            if popup_open {
                egui::Popup::close_all(ctx);
            } else if self.features.jump_open {
                self.features.jump_open = false;
            } else if self.features.information_open {
                self.features.information_open = false;
            } else if self.subtitle_search.open {
                self.subtitle_search.open = false;
            } else if self.effects.any_open() {
                self.effects.close();
            } else if self.path_open {
                self.path_open = false;
            } else if self.help_open {
                self.help_open = false;
            } else if self.diagnostics_open {
                self.diagnostics_open = false;
            } else if self.settings_open {
                self.settings_open = false;
            } else if self.fullscreen {
                self.actions.push(Action::Fullscreen);
            } else if self.window.mini {
                self.set_mini(false, ctx);
            } else if let Some(id) = ctx.memory(|m| m.focused()) {
                ctx.memory_mut(|m| m.surrender_focus(id));
            }
            return;
        }
        // Focused buttons consume Space; sliders consume arrows; text fields own characters.
        // Native input bindings are disabled in mpv, so each key has exactly one owner.
        let blocked = popup_open
            || self.path_open
            || self.features.jump_open
            || self.subtitle_search.open
            || self.settings_open
            || self.help_open
            || self.diagnostics_open
            || self.effects.editing_text()
            || ctx.memory(|m| m.focused().is_some());
        let mut commands = Vec::new();
        ctx.input_mut(|i| {
            i.events.retain(|event| {
                let egui::Event::Key {
                    key,
                    physical_key,
                    pressed: true,
                    repeat,
                    modifiers,
                } = event
                else {
                    return true;
                };
                let Some(chord) = chord_of(*key, *physical_key, *modifiers) else {
                    return true;
                };
                let usable = !blocked || (!popup_open && works_with_focus(&chord));
                let Some(command) = self.features.shortcuts.command(&chord).filter(|_| usable)
                else {
                    return true;
                };
                if !repeat || command.repeats() {
                    commands.push(command);
                }
                false
            });
        });
        for command in commands {
            let action = self.command_action(command);
            self.actions.push(action);
        }
        let files = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .map(|file| file.path().to_path_buf())
                .collect::<Vec<_>>()
        });
        if !files.is_empty() {
            // Media replaces the queue; subtitles attach to the first item; one playlist imports.
            self.route_paths(files, ctx);
        }
    }
    pub(super) fn speed_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.label(tr("Playback speed"));
        for speed in [0.25, 0.5, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0] {
            if ui
                .selectable_label(
                    (self.transport.speed - speed).abs() < 0.001,
                    format!("{speed}×"),
                )
                .clicked()
            {
                self.enqueue(Action::Speed(speed), &ctx);
                ui.close();
            }
        }
    }
    pub(super) fn draw_ui(&mut self, root: &mut egui::Ui) {
        let ctx = root.ctx().clone();
        if !self.fullscreen && !self.window.mini {
            egui::Panel::top("menu")
                .frame(egui::Frame::new().fill(ui::PANEL).inner_margin(8.0))
                .show(root, |ui| {
                    egui::MenuBar::new().ui(ui, |ui| {
                        let file = ui.menu_button(tr("File"), |ui| {
                            let available = self.engine_available && self.picker.is_none();
                            self.command_item(ui, available, tr("Open files…"), Command::OpenFiles);
                            self.command_item(
                                ui,
                                available,
                                tr("Open folder…"),
                                Command::OpenFolder,
                            );
                            if ui
                                .add_enabled(
                                    self.engine_available && self.picker.is_none(),
                                    egui::Button::new(tr("Add to queue…")),
                                )
                                .clicked()
                            {
                                self.enqueue(Action::AddDialog, &ctx);
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    self.engine_available,
                                    egui::Button::new(tr("Open path…")),
                                )
                                .clicked()
                            {
                                self.toggle_panel(ui::Panel::Path);
                                ui.close();
                            }
                            ui.separator();
                            if ui
                                .add_enabled(
                                    self.picker.is_none(),
                                    egui::Button::new(tr("Import playlist…")),
                                )
                                .clicked()
                            {
                                self.enqueue(Action::ImportDialog, &ctx);
                                ui.close();
                            }
                            if ui
                                .add_enabled(
                                    self.picker.is_none() && !self.library.queue.is_empty(),
                                    egui::Button::new(tr("Export queue as playlist…")),
                                )
                                .clicked()
                            {
                                self.enqueue(Action::ExportDialog, &ctx);
                                ui.close();
                            }
                            ui.separator();
                            self.command_item(ui, true, tr("Close"), Command::Quit);
                        });
                        self.menu_ids[0] = file.response.id;
                        let playback = ui.menu_button(tr("Playback"), |ui| {
                            tall_menu(ui, |ui| {
                                let loaded = matches!(
                                    self.snapshot.state.phase,
                                    Phase::Ready | Phase::Ended
                                );
                                self.command_item(
                                    ui,
                                    loaded,
                                    tr("Play / pause"),
                                    Command::PlayPause,
                                );
                                let opened = self.snapshot.state.media.is_some();
                                self.command_item(ui, opened, tr("Stop"), Command::Stop);
                                let queued = self.library.queue.len() > 1;
                                self.command_item(ui, queued, tr("Previous"), Command::Previous);
                                self.command_item(ui, queued, tr("Next"), Command::Next);
                                ui.menu_button(tr("Repeat"), |ui| {
                                    for (repeat, label) in [
                                        (media_player::queue::Repeat::Off, tr("Off")),
                                        (media_player::queue::Repeat::One, tr("Repeat one")),
                                        (media_player::queue::Repeat::All, tr("Repeat all")),
                                    ] {
                                        if ui
                                            .selectable_label(
                                                self.library.queue.repeat() == repeat,
                                                label,
                                            )
                                            .clicked()
                                        {
                                            self.enqueue(Action::SetRepeat(repeat), &ctx);
                                            ui.close();
                                        }
                                    }
                                });
                                if ui
                                    .checkbox(
                                        &mut self.library.queue.shuffle(),
                                        self.features.menu(tr("Shuffle"), Command::Shuffle),
                                    )
                                    .clicked()
                                {
                                    let action = self.command_action(Command::Shuffle);
                                    self.enqueue(action, &ctx);
                                    ui.close();
                                }
                                if ui
                                    .checkbox(
                                        &mut self.features.quit_at_end.clone(),
                                        self.features.menu(
                                            tr("Close when the queue ends"),
                                            Command::QuitAtEnd,
                                        ),
                                    )
                                    .on_hover_text(tr("For this window only, until you close it"))
                                    .clicked()
                                {
                                    let action = self.command_action(Command::QuitAtEnd);
                                    self.enqueue(action, &ctx);
                                    ui.close();
                                }
                                ui.menu_button(tr("Speed"), |ui| self.speed_menu(ui));
                                ui.separator();
                                self.position_menu(ui);
                            });
                        });
                        self.menu_ids[1] = playback.response.id;
                        let audio = ui.menu_button(tr("Audio"), |ui| {
                            tall_menu(ui, |ui| {
                                if ui
                                    .checkbox(
                                        &mut self.transport.muted.clone(),
                                        self.features.menu(tr("Mute"), Command::Mute),
                                    )
                                    .clicked()
                                {
                                    self.enqueue(Action::Mute, &ctx);
                                }
                                let mut volume = self.transport.volume;
                                if ui
                                    .add(
                                        egui::Slider::new(&mut volume, 0.0..=MAX_VOLUME)
                                            .text(tr("Volume (%)")),
                                    )
                                    .changed()
                                {
                                    self.enqueue(
                                        Action::Volume(volume - self.transport.volume),
                                        &ctx,
                                    );
                                }
                                self.sound_menu(ui);
                                self.visual_menu(ui);
                                self.cover_menu(ui);
                                ui.separator();
                                ui.label(tr("Audio track"));
                                self.track_list(ui, TrackKind::Audio);
                            });
                        });
                        self.menu_ids[2] = audio.response.id;
                        let video = ui.menu_button(tr("Video"), |ui| {
                            tall_menu(ui, |ui| self.video_menu(ui));
                        });
                        self.menu_ids[3] = video.response.id;
                        let subtitles = ui.menu_button(tr("Subtitles"), |ui| {
                            tall_menu(ui, |ui| self.subtitle_menu(ui));
                        });
                        self.menu_ids[4] = subtitles.response.id;
                        let view = ui.menu_button(tr("View"), |ui| {
                            let text = if self.fullscreen {
                                tr("Leave fullscreen")
                            } else {
                                tr("Fullscreen")
                            };
                            self.command_item(ui, true, text, Command::Fullscreen);
                            if ui
                                .checkbox(
                                    &mut self.library.queue_open.clone(),
                                    self.features.menu(tr("Queue"), Command::ToggleQueue),
                                )
                                .clicked()
                            {
                                self.enqueue(Action::ToggleQueue, &ctx);
                                ui.close();
                            }
                            self.command_item(ui, true, tr("Mini view"), Command::MiniView);
                            if ui
                                .checkbox(
                                    &mut self.features.on_top.clone(),
                                    self.features
                                        .menu(tr("Always on top"), Command::AlwaysOnTop),
                                )
                                .clicked()
                            {
                                let action = self.command_action(Command::AlwaysOnTop);
                                self.enqueue(action, &ctx);
                                ui.close();
                            }
                            self.command_item(
                                ui,
                                true,
                                tr("Media information"),
                                Command::MediaInformation,
                            );
                            ui.separator();
                            if ui.button(tr("Keyboard shortcuts")).clicked() {
                                self.toggle_panel(ui::Panel::Help);
                                ui.close();
                            }
                            if ui.button(tr("Diagnostics")).clicked() {
                                self.toggle_panel(ui::Panel::Diagnostics);
                                ui.close();
                            }
                        });
                        self.menu_ids[5] = view.response.id;
                        if ui.button(tr("Settings")).clicked() {
                            self.toggle_panel(ui::Panel::Settings);
                        }
                    });
                });
        }
        // Wide windows dock the queue; narrow windows show it as a dismissible overlay.
        let docked = ctx.content_rect().width() >= 900.0;
        if self.library.queue_open && !self.fullscreen && !self.window.mini && docked {
            egui::Panel::right("queue")
                .resizable(true)
                .default_size(280.0)
                .size_range(220.0..=(ctx.content_rect().width() * 0.5).max(240.0))
                .frame(egui::Frame::new().fill(ui::PANEL).inner_margin(12.0))
                .show(root, |ui| self.queue_panel(ui, true));
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(egui::Color32::BLACK))
            .show(root, |ui| {
                let viewport = ui.available_rect_before_wrap();
                if let Some(probe) = &mut self.probe {
                    probe.viewport_size = viewport.size();
                }
                let mini = self.mini();
                let sense = if mini {
                    egui::Sense::click_and_drag()
                } else {
                    egui::Sense::CLICK
                };
                let response = ui.allocate_rect(viewport, sense);
                if response.drag_started_by(egui::PointerButton::Primary) {
                    ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
                }
                if response.clicked() {
                    ctx.memory_mut(|m| {
                        if let Some(id) = m.focused() {
                            m.surrender_focus(id);
                        }
                    });
                    self.last_interaction = Instant::now();
                }
                if response.double_clicked() {
                    self.enqueue(Action::Fullscreen, &ctx);
                }
                let backdrop = self.backdrop();
                let picture = self.picture_area(viewport, mini);
                if let Some(surface) = &self.surface {
                    ui.painter().add(egui::PaintCallback {
                        rect: picture,
                        callback: Arc::new(surface.callback(self.resolver.clone())),
                    });
                }
                let phase = self.snapshot.state.phase.clone();
                if !self.snapshot.has_video && !backdrop
                    || !matches!(phase, Phase::Ready | Phase::Ended)
                {
                    ui.painter().rect_filled(viewport, 0.0, ui::BACKGROUND);
                }
                // Screen content stays clear of the bottom transport and its seek preview.
                let (margin, below) = if mini { (12.0, 72.0) } else { (24.0, 132.0) };
                let content = egui::Rect::from_min_max(
                    viewport.min + egui::vec2(margin, margin),
                    viewport.max - egui::vec2(margin, below),
                );
                ui.scope_builder(egui::UiBuilder::new().max_rect(content), |ui| {
                    ui.set_clip_rect(content);
                    ui.vertical_centered(|ui| {
                        let above = if mini { 0.0 } else { 0.33 };
                        ui.add_space((content.height() * above).max(0.0));
                        if !self.engine_available {
                            ui.heading(if self.initializing {
                                tr("Getting ready")
                            } else {
                                tr("Playback unavailable")
                            });
                            ui.label(if self.initializing {
                                tr("Checking playback components…")
                            } else {
                                tr("Set up the playback components to open audio and video.")
                            });
                            if !self.initializing && ui.button(tr("Retry setup")).clicked() {
                                self.enqueue(Action::Retry, &ctx);
                            }
                            if ui.button(tr("Diagnostics")).clicked() {
                                self.toggle_panel(ui::Panel::Diagnostics);
                            }
                        } else {
                            match phase {
                                Phase::Empty => {
                                    ui.heading("Hushframe");
                                    ui.colored_label(
                                        ui::SECONDARY,
                                        tr("Your audio and video, ready to play."),
                                    );
                                    if ui
                                        .add_enabled(
                                            self.picker.is_none(),
                                            egui::Button::new(tr("Open file"))
                                                .min_size(egui::vec2(132.0, 40.0)),
                                        )
                                        .clicked()
                                    {
                                        self.enqueue(Action::OpenDialog, &ctx);
                                    }
                                    ui.colored_label(
                                        ui::SECONDARY,
                                        match self.features.shortcuts.chord(Command::OpenFiles) {
                                            Some(chord) => tr!(
                                                "Drop files or folders here · {} to browse",
                                                chord
                                            ),
                                            None => tr("Drop files or folders here").into(),
                                        },
                                    );
                                    if !mini {
                                        self.recent_list(ui);
                                    }
                                }
                                Phase::Loading => {
                                    ui.heading(tr("Opening file…"));
                                    self.media_name(ui);
                                }
                                Phase::Failed => {
                                    ui.heading(tr("This file could not be opened"));
                                    self.media_name(ui);
                                    ui.label(tr(
                                        "Check that the file is available, or choose another file.",
                                    ));
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.button(tr("Retry file")).clicked() {
                                            if self.library.queue.active().is_some() {
                                                self.enqueue(Action::PlayQueue, &ctx);
                                            } else if let Some(path) =
                                                self.snapshot.state.media.clone()
                                            {
                                                self.enqueue(Action::Open(path), &ctx);
                                            }
                                        }
                                        if ui.button(tr("Locate file…")).clicked() {
                                            self.enqueue(Action::OpenDialog, &ctx);
                                        }
                                        if ui.button(tr("Open another file")).clicked() {
                                            self.enqueue(Action::OpenDialog, &ctx);
                                        }
                                        if ui.button(tr("Details")).clicked() {
                                            self.toggle_panel(ui::Panel::Diagnostics);
                                        }
                                    });
                                }
                                Phase::Ready | Phase::Ended if backdrop => {}
                                Phase::Ready | Phase::Ended if !self.snapshot.has_video => {
                                    let (rect, _) = ui.allocate_exact_size(
                                        egui::Vec2::splat(if mini { 40.0 } else { 64.0 }),
                                        egui::Sense::hover(),
                                    );
                                    ui::paint_icon(
                                        ui.painter(),
                                        rect.center(),
                                        Icon::Music,
                                        if mini { 32.0 } else { 48.0 },
                                        ui::ACCENT,
                                    );
                                    self.playing_title(ui);
                                    ui.label(if phase == Phase::Ended {
                                        tr("Playback finished")
                                    } else if self.snapshot.state.paused {
                                        tr("Paused")
                                    } else {
                                        tr("Playing audio")
                                    });
                                }
                                _ => {}
                            }
                        }
                    });
                });
                if backdrop && !mini && picture != viewport {
                    let line = egui::Rect::from_min_max(
                        egui::pos2(viewport.left() + 24.0, picture.bottom() + 8.0),
                        egui::pos2(viewport.right() - 24.0, viewport.bottom() - 124.0),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(line), |ui| {
                        ui.vertical_centered(|ui| self.playing_title(ui));
                    });
                }
                if let Some(warning) = self.warning.clone() {
                    let rect = egui::Rect::from_min_size(
                        viewport.min + egui::vec2(16.0, 16.0),
                        egui::vec2((viewport.width() - 32.0).min(640.0), 84.0),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        egui::Frame::new()
                            .fill(ui::PANEL)
                            .inner_margin(12.0)
                            .corner_radius(8)
                            .show(ui, |ui| {
                                ui.colored_label(ui::ERROR, tr(warning.as_ref()));
                                if ui.button(tr("Dismiss")).clicked() {
                                    self.warning = None;
                                }
                            });
                    });
                } else if let Some((_, seconds, _)) = self.library.resumed {
                    let rect = egui::Rect::from_min_size(
                        viewport.min + egui::vec2(16.0, 16.0),
                        egui::vec2((viewport.width() - 32.0).min(640.0), 60.0),
                    );
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        egui::Frame::new()
                            .fill(ui::PANEL)
                            .inner_margin(12.0)
                            .corner_radius(8)
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(tr!(
                                        "Resumed at {}",
                                        interaction::timestamp(Some(seconds))
                                    ));
                                    let start_over = ui.button(tr("Start over"));
                                    if start_over.clicked() {
                                        self.enqueue(Action::StartOver, &ctx);
                                    }
                                    // Keep the action reachable while it has keyboard focus.
                                    if start_over.has_focus() {
                                        self.library.resumed = self
                                            .library
                                            .resumed
                                            .map(|(g, s, _)| (g, s, Instant::now()));
                                    }
                                });
                            });
                    });
                } else if let Some((notice, _)) = &self.notice {
                    let rect = egui::Rect::from_min_size(
                        viewport.min + egui::vec2(16.0, 16.0),
                        egui::vec2((viewport.width() - 32.0).min(640.0), 48.0),
                    );
                    let notice = notice.clone();
                    ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        egui::Frame::new()
                            .fill(ui::PANEL)
                            .inner_margin(12.0)
                            .corner_radius(8)
                            .show(ui, |ui| {
                                ui.label(tr(&notice));
                            });
                    });
                }
                let pinned = phase != Phase::Ready
                    || self.snapshot.state.paused
                    || (!self.snapshot.has_video && !(backdrop && self.fullscreen))
                    || self.always_controls
                    || self.settings_open
                    || self.help_open
                    || self.path_open
                    || self.features.jump_open
                    || self.features.information_open
                    || self.subtitle_search.open
                    || self.effects.any_open()
                    || self.diagnostics_open
                    || self.picker.is_some()
                    || self.warning.is_some()
                    || self.seek_preview.is_some()
                    || self.controls_hovered
                    || egui::Popup::is_any_open(&ctx)
                    || ctx.memory(|m| m.focused().is_some());
                let (opacity, next) = interaction::overlay(
                    self.last_interaction.elapsed(),
                    pinned,
                    self.reduced_motion,
                );
                if let Some(next) = next {
                    ctx.request_repaint_after(next);
                }
                self.controls_hovered = false;
                // Fraction of the video area the controls cover, while they are drawn.
                let mut covered = None;
                if opacity > 0.0 && self.engine_available {
                    let (inset, height, padding) = if mini {
                        (8.0, 64.0, 8.0)
                    } else {
                        (16.0, 120.0, 12.0)
                    };
                    let rect = egui::Rect::from_min_max(
                        egui::pos2(viewport.left() + inset, viewport.bottom() - height),
                        viewport.right_bottom() - egui::vec2(inset, inset),
                    );
                    let result = ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                        ui.set_opacity(opacity);
                        egui::Frame::new()
                            .fill(ui::PANEL)
                            .corner_radius(8)
                            .inner_margin(padding)
                            .show(ui, |ui| {
                                if mini {
                                    self.mini_transport(ui);
                                } else {
                                    self.transport_ui(ui);
                                }
                            });
                    });
                    self.controls_hovered = result
                        .response
                        .rect
                        .contains(ctx.pointer_hover_pos().unwrap_or(egui::pos2(-1.0, -1.0)));
                    covered =
                        Some((viewport.bottom() - result.response.rect.top()) / viewport.height());
                }
                let position = interaction::subtitle_position(covered);
                if self.subtitle_position != position
                    && let Some(worker) = &self.worker
                    && worker.set_subtitle_position(position)
                {
                    self.subtitle_position = position;
                }
            });
        self.panels(&ctx);
    }
    /// Cover art or a visual fills the picture area.
    pub(super) fn backdrop(&self) -> bool {
        self.snapshot.backdrop != media_player::engine::Backdrop::None
            && matches!(self.snapshot.state.phase, Phase::Ready | Phase::Ended)
    }
    /// Where the picture goes. Cover art and visuals stay clear of the title and the controls,
    /// which remain visible for audio, except in fullscreen.
    fn picture_area(&self, viewport: egui::Rect, mini: bool) -> egui::Rect {
        if !self.backdrop() || self.fullscreen {
            return viewport;
        }
        let mut area = viewport;
        let below = if mini { 72.0 } else { 196.0 };
        area.min.y += if mini { 0.0 } else { 12.0 };
        area.max.y = (area.max.y - below).max(area.min.y + 1.0);
        area
    }
    /// Title and artist of the current audio file.
    fn playing_title(&self, ui: &mut egui::Ui) {
        if self.snapshot.title.is_empty() {
            self.media_name(ui);
        } else {
            ui.add(
                egui::Label::new(egui::RichText::new(&self.snapshot.title).heading()).truncate(),
            );
        }
        if !self.snapshot.artist.is_empty() {
            ui.colored_label(ui::SECONDARY, &self.snapshot.artist);
        }
    }
    pub(super) fn media_name(&self, ui: &mut egui::Ui) {
        if let Some(path) = &self.snapshot.state.media {
            ui.label(
                path.file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy(),
            );
        }
    }
    /// The seek slider, leaving `reserved` points free after it.
    pub(super) fn seek_bar(&mut self, ui: &mut egui::Ui, reserved: f32) {
        let ctx = ui.ctx().clone();
        let ready = self.snapshot.state.phase == Phase::Ready;
        let mut position = self
            .seek_preview
            .or(self.snapshot.state.position)
            .unwrap_or(0.0);
        let old_width = ui.spacing().slider_width;
        ui.spacing_mut().slider_width = (ui.available_width() - reserved).max(60.0);
        if let Some(duration) = self.snapshot.state.duration {
            let seek = ui.add_enabled(
                ready && self.snapshot.state.seekable,
                egui::Slider::new(&mut position, 0.0..=duration.max(0.001)).show_value(false),
            );
            seek.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::accesskit::Role::Slider,
                    seek.enabled(),
                    tr("Seek position"),
                )
            });
            if seek.dragged() {
                self.seek_preview = Some(position);
            }
            if seek.drag_stopped() || (seek.changed() && !seek.dragged()) {
                self.enqueue(Action::Seek(position), &ctx);
                self.seek_preview = None;
            } else if seek.enabled() && self.seek_preview.is_none() {
                // A press and release that arrive in the same frame (quick taps, touchpads)
                // never move the slider; seek to where the pointer landed instead.
                if let Some(tap) = same_frame_tap(ui).filter(|p| seek.rect.contains(*p)) {
                    let inset = seek.rect.height() / 2.5;
                    let span = (seek.rect.width() - 2.0 * inset).max(1.0);
                    let fraction = ((tap.x - seek.rect.left() - inset) / span).clamp(0.0, 1.0);
                    self.enqueue(Action::Seek(f64::from(fraction) * duration), &ctx);
                }
            }
            self.seek_marks(ui, seek.rect, duration);
        } else {
            let (rect, _) = ui.allocate_exact_size(
                egui::vec2(ui.spacing().slider_width, 36.0),
                egui::Sense::hover(),
            );
            ui.painter().line_segment(
                [rect.left_center(), rect.right_center()],
                egui::Stroke::new(2.0, ui::BOUNDARY),
            );
        }
        ui.spacing_mut().slider_width = old_width;
    }
    pub(super) fn play_button(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let ready = self.snapshot.state.phase == Phase::Ready;
        let ended = self.snapshot.state.phase == Phase::Ended;
        let paused = self
            .requested_pause
            .map_or(self.snapshot.state.paused, |(_, paused)| paused);
        let label = self.features.tip(
            if ended {
                tr("Replay")
            } else if paused {
                tr("Play")
            } else {
                tr("Pause")
            },
            Command::PlayPause,
        );
        if ui::icon_button(
            ui,
            if paused || ended {
                Icon::Play
            } else {
                Icon::Pause
            },
            &label,
            ready
                || ended
                || (self.snapshot.state.phase == Phase::Empty && !self.library.queue.is_empty()),
        )
        .clicked()
        {
            self.enqueue(Action::TogglePlay, &ctx);
        }
    }
    pub(super) fn transport_ui(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        let ready = self.snapshot.state.phase == Phase::Ready;
        ui.horizontal(|ui| {
            ui.label(interaction::timestamp(
                self.seek_preview
                    .or(self.keyboard_seek)
                    .or(self.snapshot.state.position),
            ));
            self.seek_bar(ui, 78.0);
            ui.label(interaction::timestamp(self.snapshot.state.duration));
        });
        ui.horizontal(|ui| {
            let ended = self.snapshot.state.phase == Phase::Ended;
            let paused = self
                .requested_pause
                .map_or(self.snapshot.state.paused, |(_, paused)| paused);
            self.play_button(ui);
            if ui::icon_button(
                ui,
                Icon::Stop,
                tr("Stop playback"),
                self.snapshot.state.media.is_some(),
            )
            .clicked()
            {
                self.enqueue(Action::Stop, &ctx);
            }
            if ui::icon_button(
                ui,
                if self.transport.muted {
                    Icon::Muted
                } else {
                    Icon::Sound
                },
                &self.features.tip(
                    if self.transport.muted {
                        tr("Unmute")
                    } else {
                        tr("Mute")
                    },
                    Command::Mute,
                ),
                true,
            )
            .clicked()
            {
                self.enqueue(Action::Mute, &ctx);
            }
            // Long words in some languages leave less room in a small window. The volume control
            // then gives way, so that the last buttons stay inside. Widths come from the last frame.
            let group_id = ui.scope_id().with("transport_trailing_width");
            let menus_id = ui.scope_id().with("transport_menus_width");
            let last_width = |id| {
                ui.ctx()
                    .data(|data| data.get_temp::<f32>(id))
                    .unwrap_or(0.0)
            };
            let (reserved, menus) = (last_width(group_id), last_width(menus_id));
            const VOLUME: f32 = 160.0;
            let crowded = ui.available_width() < VOLUME + menus + reserved;
            ui.spacing_mut().slider_width = if crowded || ui.available_width() < 400.0 {
                72.0
            } else {
                100.0
            };
            let mut volume = self.transport.volume;
            let slider = ui.add(egui::Slider::new(&mut volume, 0.0..=MAX_VOLUME).show_value(false));
            slider.widget_info(|| {
                egui::WidgetInfo::labeled(egui::accesskit::Role::Slider, true, tr("Volume percent"))
            });
            if slider.changed() {
                self.enqueue(Action::Volume(volume - self.transport.volume), &ctx);
            }
            let loud = tr("Above 100% is louder than the recording and can distort");
            if crowded {
                slider.on_hover_text(format!("{:.0}%. {loud}", self.transport.volume));
            } else {
                ui.label(format!("{:.0}%", self.transport.volume))
                    .on_hover_text(loud);
            }
            let menus_start = ui.cursor().left();
            let speed = ui
                .menu_button(format!("{}×", self.transport.speed), |ui| {
                    self.speed_menu(ui)
                })
                .response;
            let speed_name = tr!("Playback speed {}×", self.transport.speed);
            speed.widget_info(|| {
                egui::WidgetInfo::labeled(egui::accesskit::Role::Button, true, &speed_name)
            });
            speed.on_hover_text(tr("Playback speed"));
            ui.menu_button(tr("Tracks"), |ui| {
                tall_menu(ui, |ui| {
                    ui.strong(tr("Audio"));
                    self.track_list(ui, TrackKind::Audio);
                    ui.separator();
                    ui.strong(tr("Subtitles"));
                    self.subtitle_menu(ui);
                });
            })
            .response
            .on_hover_text(tr("Audio and subtitle tracks"));
            let menus_width = ui.cursor().left() - menus_start;
            // Right-align the trailing group while creating its widgets in visual order, so
            // keyboard focus moves left to right. The group's width comes from the previous
            // frame; a change discards the frame so the alignment settles before display.
            let status = if ended {
                tr("Finished")
            } else if !ready {
                ""
            } else if paused {
                tr("Paused")
            } else {
                tr("Playing")
            };
            let show_status = !status.is_empty() && ui.available_width() > 380.0;
            ui.add_space((ui.available_width() - reserved).max(0.0));
            let group = ui.horizontal(|ui| {
                if show_status {
                    ui.label(status);
                }
                ui.menu_button(tr("More"), |ui| {
                    if ui.button(tr("Open files…")).clicked() {
                        self.enqueue(Action::OpenDialog, &ctx);
                        ui.close();
                    }
                    ui.menu_button(tr("Video"), |ui| self.video_menu(ui));
                    if !self.fullscreen {
                        self.command_item(ui, true, tr("Mini view"), Command::MiniView);
                    }
                    if ui.button(tr("Media information")).clicked() {
                        self.toggle_panel(ui::Panel::Information);
                        ui.close();
                    }
                    if ui.button(tr("Settings")).clicked() {
                        self.toggle_panel(ui::Panel::Settings);
                        ui.close();
                    }
                    if ui.button(tr("Keyboard shortcuts")).clicked() {
                        self.toggle_panel(ui::Panel::Help);
                        ui.close();
                    }
                });
                if ui
                    .selectable_label(self.library.queue_open, tr("Queue"))
                    .on_hover_text(
                        self.features
                            .tip(tr("Show or hide the queue"), Command::ToggleQueue),
                    )
                    .clicked()
                {
                    self.enqueue(Action::ToggleQueue, &ctx);
                }
                if ui::icon_button(
                    ui,
                    Icon::Fullscreen,
                    &self.features.tip(
                        if self.fullscreen {
                            tr("Leave fullscreen")
                        } else {
                            tr("Fullscreen")
                        },
                        Command::Fullscreen,
                    ),
                    true,
                )
                .clicked()
                {
                    self.enqueue(Action::Fullscreen, &ctx);
                }
            });
            let width = group.response.rect.width();
            self.controls_fit = group.response.rect.right() <= ui.max_rect().right() + 0.5;
            if (width - reserved).abs() > 0.5 || (menus_width - menus).abs() > 0.5 {
                ui.ctx().data_mut(|data| {
                    data.insert_temp(group_id, width);
                    data.insert_temp(menus_id, menus_width);
                });
                ui.ctx().request_discard("transport trailing group resized");
            }
        });
    }
    pub(super) fn panels(&mut self, ctx: &egui::Context) {
        if self.library.queue_open
            && !self.fullscreen
            && !self.window.mini
            && ctx.content_rect().width() < 900.0
        {
            let mut open = true;
            egui::Window::new(tr("Queue"))
                .open(&mut open)
                .anchor(egui::Align2::RIGHT_TOP, egui::vec2(-8.0, 48.0))
                .default_width(280.0)
                .max_height((ctx.content_rect().height() - 120.0).max(200.0))
                .collapsible(false)
                .show(ctx, |ui| self.queue_panel(ui, false));
            self.library.queue_open &= open;
        }
        let mut settings = self.settings_open;
        egui::Window::new(tr("Settings")).open(&mut settings).collapsible(false).resizable(true).default_width(380.0).show(ctx, |ui| {
            egui::ScrollArea::vertical().max_height((ctx.content_rect().height()-100.0).clamp(120.0,320.0)).scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysVisible).show(ui, |ui| {
                ui.label(if self.library.persistence.is_some() { tr("Changes are saved automatically.") } else { tr("Changes apply for this session.") });
                ui.heading(tr("Playback"));
                ui.add_enabled_ui(!self.library.forced_software, |ui| {
                    ui.checkbox(&mut self.software, tr("Use software decoding")).on_hover_text(tr("Applies when you open or retry a file. Leave off for Auto."));
                });
                if self.library.forced_software {
                    ui.colored_label(ui::SECONDARY, tr("Software decoding was requested when Hushframe started."));
                }
                ui.label(tr("Decoding changes apply on the next open."));
                ui.menu_button(tr!("Speed: {}×",self.transport.speed), |ui| self.speed_menu(ui));
                ui.label(tr("Preferred audio languages"));
                let audio = ui.add(egui::TextEdit::singleline(&mut self.audio_languages).hint_text(tr!("e.g. {}", "en, ja")).desired_width(f32::INFINITY));
                ui.separator();
                ui.heading(tr("Subtitles"));
                ui.horizontal_wrapped(|ui| {
                    for (mode, label, hint) in [
                        (tracks::SubtitleMode::Auto, tr("Auto"), tr("Use preferred languages and the file's forced/default subtitles")),
                        (tracks::SubtitleMode::Off, tr("Off"), tr("Start without subtitles")),
                        (tracks::SubtitleMode::Always, tr("Always"), tr("Show a subtitle whenever one is available")),
                    ] {
                        if ui.radio(self.preferences.subtitle_mode == mode, label).on_hover_text(hint).clicked() {
                            self.preferences.subtitle_mode = mode;
                            self.apply_preferences();
                        }
                    }
                });
                ui.label(tr("Preferred subtitle languages"));
                let subtitles = ui.add(egui::TextEdit::singleline(&mut self.subtitle_languages).hint_text(tr!("e.g. {}", "en, fr")).desired_width(f32::INFINITY));
                if audio.lost_focus() || subtitles.lost_focus() {
                    self.apply_preferences();
                }
                if let Some(error) = &self.preference_error {
                    ui.colored_label(ui::ERROR, tr(error));
                }
                ui.label(tr("Track preferences apply when you open a file. Your choices in the Tracks menu always win for the current file."));
                ui.separator();
                ui.heading(tr("History"));
                let mut history = self.library.history_enabled;
                if ui.checkbox(&mut history, tr("Record history")).on_hover_text(tr("Remember recently played files and where you stopped watching")).changed() {
                    self.set_history(history);
                }
                ui.add_enabled_ui(self.library.history_enabled, |ui| {
                    ui.checkbox(&mut self.library.resume_video, tr("Resume videos")).on_hover_text(tr("Continue videos from where you stopped. Audio always starts at the beginning."));
                });
                if !self.library.history_enabled {
                    ui.colored_label(ui::SECONDARY, tr("Resume videos needs Record history. Turning history off removed recent files and resume points."));
                }
                if self.library.confirm == Some(Confirm::ClearHistory) {
                    ui.label(tr("Clear recent files and resume points? This cannot be undone."));
                    ui.horizontal(|ui| {
                        if ui.button(tr("Clear history")).clicked() {
                            self.actions.push(Action::ClearHistory);
                        }
                        if ui.button(tr("Cancel")).clicked() {
                            self.library.confirm = None;
                        }
                    });
                } else {
                    ui.horizontal(|ui| {
                        if ui.button(tr("Clear history…")).clicked() {
                            self.library.confirm = Some(Confirm::ClearHistory);
                        }
                        if self.notice.as_ref().is_some_and(|(text, _)| text == HISTORY_CLEARED) {
                            ui.colored_label(ui::SECONDARY, tr("History cleared."));
                        }
                    });
                }
                ui.label(tr("Clearing history removes recent files and resume points. Saved playlists, bookmarks and the queue keep their items."));
                ui.separator();
                ui.heading(tr("Appearance"));
                self.language_setting(ui);
                ui.checkbox(&mut self.always_controls, tr("Always show controls"));
                ui.checkbox(&mut self.reduced_motion, tr("Reduce motion"));
                ui.checkbox(&mut self.features.single_window, tr("Open files in the window that is already open")).on_hover_text(tr("Turn off to get a new window for each file you open from another app"));
                ui.checkbox(&mut self.window.tray_icon, tr("Show an icon next to the clock")).on_hover_text(tr("Click the icon to hide or show the window. Right-click it for playback controls."));
                ui.label(tr("Reduced motion disables control fades. Enable Always show controls to keep them visible."));
                ui.separator();
                self.cover_settings(ui);
                ui.separator();
                self.update_settings(ui);
                ui.separator();
                if ui.button(tr("Diagnostics")).clicked() { self.toggle_panel(ui::Panel::Diagnostics); }
                if ui.button(tr("Done")).clicked() { self.settings_open = false; }
            });
        });
        self.settings_open &= settings;
        let mut diagnostics = self.diagnostics_open;
        egui::Window::new(tr("Diagnostics"))
            .open(&mut diagnostics)
            .default_width(420.0)
            .show(ctx, |ui| {
                egui::ScrollArea::vertical()
                    .max_height(300.0)
                    .show(ui, |ui| {
                        ui.label(format!("Hushframe {}", env!("CARGO_PKG_VERSION")));
                        ui.label(tr(&self.status));
                        ui.label(tr!("Decoder: {}", self.snapshot.decoder));
                        ui.label(tr!("Audio output: {}", self.snapshot.audio_output));
                        if let Some(error) = &self.snapshot.error {
                            ui.colored_label(ui::ERROR, tr(error));
                        }
                        ui.label(tr("Playback components"));
                        ui.monospace(self.runtime.display().to_string());
                        if let Some(paths) = &self.paths {
                            ui.label(tr("Local logs"));
                            ui.monospace(paths.logs.display().to_string());
                        }
                        if !self.engine_available && ui.button(tr("Retry setup")).clicked() {
                            self.enqueue(Action::Retry, ctx);
                        }
                    });
            });
        self.diagnostics_open = diagnostics;
        let mut help = self.help_open;
        egui::Window::new(tr("Keyboard shortcuts"))
            .open(&mut help)
            .default_width(460.0)
            .show(ctx, |ui| self.shortcut_panel(ui));
        if !help {
            self.features.recording = None;
        }
        self.help_open = help;
        let mut path_open = self.path_open;
        egui::Window::new(tr("Open path"))
            .open(&mut path_open)
            .default_width(420.0)
            .collapsible(false)
            .show(ctx, |ui| {
                ui.label(tr("Local audio or video file"));
                let mut field = egui::TextEdit::singleline(&mut self.path)
                    .desired_width(f32::INFINITY)
                    .hint_text(tr("Paste a file path"))
                    .show(ui);
                if std::mem::take(&mut self.focus_path) {
                    field.response.request_focus();
                    // Typing or pasting replaces the path from last time.
                    let all = egui::text::CCursorRange::select_all(&field.galley);
                    field.state.cursor.set_char_range(Some(all));
                    field.state.store(ui.ctx(), field.response.id);
                }
                if field.response.changed() {
                    self.path_error = None;
                }
                let entered =
                    field.response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                // Copy as path in Explorer puts quotes around the path.
                let path = self.path.trim().trim_matches('"').to_owned();
                if (ui.button(tr("Open")).clicked() || entered) && !path.is_empty() {
                    if media_player::playlist::is_url(&path) {
                        self.path_error = Some(ui::ADDRESS_UNSUPPORTED);
                        self.focus_path = true;
                    } else {
                        self.enqueue(Action::Open(PathBuf::from(path)), ctx);
                        self.path_open = false;
                    }
                }
                if let Some(error) = self.path_error {
                    ui.colored_label(ui::ERROR, tr(error));
                }
            });
        self.path_open &= path_open;
        self.feature_panels(ctx);
        self.effect_panels(ctx);
    }
}

/// Menu content that scrolls when the window is too short to show all of it.
fn tall_menu(ui: &mut egui::Ui, content: impl FnOnce(&mut egui::Ui)) {
    let height = (ui.ctx().content_rect().height() - 90.0).max(160.0);
    // Menus otherwise stop at a default height, even in a tall window.
    ui.set_max_height(height);
    ui.spacing_mut().scroll = egui::style::ScrollStyle::solid();
    egui::ScrollArea::vertical()
        .max_height(height)
        .show(ui, content);
}

/// Where a primary-button press landed when its release arrived in the same frame.
fn same_frame_tap(ui: &egui::Ui) -> Option<egui::Pos2> {
    ui.input(|input| {
        let mut pressed = None;
        let mut released = false;
        for event in &input.events {
            if let egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: down,
                ..
            } = event
            {
                if *down {
                    pressed = Some(*pos);
                    released = false;
                } else if pressed.is_some() {
                    released = true;
                }
            }
        }
        pressed.filter(|_| released)
    })
}
