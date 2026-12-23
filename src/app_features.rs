//! Everyday playback, picture, sound and shortcut features of the application shell.
use super::*;
use crate::ui::{Feature, Panel};
use media_player::adjust::{self, LoopPoints, SubtitleStyle, Visual};
use media_player::controller::Generation;
use media_player::engine::{GlobalHotkeys, HotkeyEvent, InstanceServer};
use media_player::i18n::{self, Language, tr};
use media_player::media_files::FolderScan;
use media_player::shortcuts::{Chord, Command, Shortcuts};
use media_player::tr;
use media_player::tracks;

/// Selecting several files in Explorer starts one process per file. Files that arrive this
/// close together belong to one request and share the queue.
const SAME_REQUEST: Duration = Duration::from_millis(1500);
const INFORMATION_INTERVAL: Duration = Duration::from_secs(1);

pub(super) struct Features {
    pub on_top: bool,
    pub quit_at_end: bool,
    pub jump_open: bool,
    pub information_open: bool,
    jump_text: String,
    jump_error: Option<&'static str>,
    focus_jump: bool,
    requested_audio_delay: Option<(Generation, f64)>,
    pub loop_points: Option<(Generation, LoopPoints)>,
    pub style: SubtitleStyle,
    pub audio_device: String,
    pub visual: Visual,
    /// `None` follows Windows.
    pub language: Option<Language>,
    pub single_window: bool,
    pub shortcuts: Shortcuts,
    pub global_shortcuts: bool,
    hotkeys: Option<GlobalHotkeys>,
    /// What `hotkeys` was started with.
    registered: Option<Vec<(Command, Chord)>>,
    unavailable: Vec<String>,
    /// Command whose new shortcut is being pressed; `true` for its global shortcut.
    pub recording: Option<(Command, bool)>,
    recorded: Option<Option<Chord>>,
    shortcut_message: Option<String>,
    server: Option<InstanceServer>,
    last_external: Option<Instant>,
    scan: Option<FolderScan>,
    snapshots: Option<PathBuf>,
    devices_requested: Option<Instant>,
    information_requested: Option<Instant>,
}
impl Features {
    pub fn new(server: Option<InstanceServer>, snapshots: Option<PathBuf>) -> Self {
        Self {
            on_top: false,
            quit_at_end: false,
            jump_open: false,
            information_open: false,
            jump_text: String::new(),
            jump_error: None,
            focus_jump: false,
            requested_audio_delay: None,
            loop_points: None,
            style: SubtitleStyle::default(),
            audio_device: "auto".into(),
            visual: Visual::Off,
            language: None,
            single_window: true,
            shortcuts: Shortcuts::default(),
            global_shortcuts: false,
            hotkeys: None,
            registered: None,
            unavailable: Vec::new(),
            recording: None,
            recorded: None,
            shortcut_message: None,
            server,
            last_external: None,
            scan: None,
            snapshots,
            devices_requested: None,
            information_requested: None,
        }
    }
    /// Menu text followed by its shortcut, if it has one.
    pub fn menu(&self, text: &str, command: Command) -> String {
        match self.shortcuts.chord(command) {
            Some(chord) => format!("{text}    {chord}"),
            None => text.to_owned(),
        }
    }
    /// Tooltip text with its shortcut in parentheses, if it has one.
    pub fn tip(&self, text: &str, command: Command) -> String {
        match self.shortcuts.chord(command) {
            Some(chord) => format!("{text} ({chord})"),
            None => text.to_owned(),
        }
    }
    /// While a shortcut is being recorded, take key presses before anything else sees them.
    pub fn record_keys(&mut self, input: &mut egui::RawInput) {
        if self.recording.is_none() {
            return;
        }
        input.events.retain(|event| match event {
            egui::Event::Key {
                key,
                physical_key,
                pressed: true,
                repeat,
                modifiers,
            } => {
                if !repeat && self.recorded.is_none() && !is_modifier(*key) {
                    self.recorded = Some(match key {
                        egui::Key::Escape if modifiers.is_none() => {
                            self.recording = None;
                            None
                        }
                        _ => chord_of(*key, *physical_key, *modifiers),
                    });
                }
                false
            }
            egui::Event::Text(_) => false,
            _ => true,
        });
        if self.recording.is_none() {
            self.recorded = None;
        }
    }
}

fn is_modifier(key: egui::Key) -> bool {
    use egui::Key;
    matches!(
        key,
        Key::ShiftLeft
            | Key::ShiftRight
            | Key::ControlLeft
            | Key::ControlRight
            | Key::AltLeft
            | Key::AltRight
            | Key::SuperLeft
            | Key::SuperRight
            | Key::CapsLock
            | Key::NumLock
    )
}
/// Shortcut name of a key; `None` for keys that cannot be shortcuts.
fn key_name(key: egui::Key) -> Option<&'static str> {
    use egui::Key;
    Some(match key {
        Key::ArrowLeft => "Left",
        Key::ArrowRight => "Right",
        Key::ArrowUp => "Up",
        Key::ArrowDown => "Down",
        Key::Num0 => "0",
        Key::Num1 => "1",
        Key::Num2 => "2",
        Key::Num3 => "3",
        Key::Num4 => "4",
        Key::Num5 => "5",
        Key::Num6 => "6",
        Key::Num7 => "7",
        Key::Num8 => "8",
        Key::Num9 => "9",
        other => other.name(),
    })
}
/// The chord of a key press. Shifted symbols use the key that types them, so Shift+1 is
/// "Shift+1" rather than "!".
pub(super) fn chord_of(
    key: egui::Key,
    physical: Option<egui::Key>,
    modifiers: egui::Modifiers,
) -> Option<Chord> {
    let chord = |key| {
        Chord::new(
            modifiers.ctrl || modifiers.command,
            modifiers.alt,
            modifiers.shift,
            key_name(key)?,
        )
    };
    chord(key).or_else(|| chord(physical?))
}
/// Whether a chord works while a button, slider or text field has keyboard focus.
pub(super) fn works_with_focus(chord: &Chord) -> bool {
    let edits_text = matches!(
        chord.key(),
        "Left" | "Right" | "Up" | "Down" | "Home" | "End" | "Backspace" | "Delete" | "Insert"
    );
    let function = chord.key().starts_with('F') && chord.key().len() > 1;
    // Ctrl+Alt together is AltGr, which types characters on many keyboards.
    function || ((chord.ctrl != chord.alt) && !edits_text)
}

impl FoundationApp {
    /// The action a shortcut performs right now.
    pub(super) fn command_action(&self, command: Command) -> Action {
        let picture = self.shown_picture();
        match command {
            Command::PlayPause => Action::TogglePlay,
            Command::Stop => Action::Stop,
            Command::Previous => Action::Previous,
            Command::Next => Action::Next,
            Command::SeekBack => Action::RelativeSeek(-5.0),
            Command::SeekForward => Action::RelativeSeek(5.0),
            Command::SeekBackLong => Action::RelativeSeek(-30.0),
            Command::SeekForwardLong => Action::RelativeSeek(30.0),
            Command::JumpToTime => Action::Feature(Feature::Panel(Panel::Jump)),
            Command::FrameBack => Action::Feature(Feature::Step(false)),
            Command::FrameForward => Action::Feature(Feature::Step(true)),
            Command::LoopPoints => Action::Feature(Feature::LoopPoint),
            Command::PreviousChapter => Action::Feature(Feature::Chapter(false)),
            Command::NextChapter => Action::Feature(Feature::Chapter(true)),
            Command::Shuffle => Action::Feature(Feature::Shuffle(!self.library.queue.shuffle())),
            Command::QuitAtEnd => Action::Feature(Feature::QuitAtEnd(!self.features.quit_at_end)),
            Command::VolumeUp => Action::Volume(5.0),
            Command::VolumeDown => Action::Volume(-5.0),
            Command::Mute => Action::Mute,
            Command::AudioEarlier => {
                Action::Feature(Feature::AudioDelay(-adjust::AUDIO_DELAY_STEP))
            }
            Command::AudioLater => Action::Feature(Feature::AudioDelay(adjust::AUDIO_DELAY_STEP)),
            Command::SubtitleEarlier => Action::SubtitleDelay(-tracks::DELAY_STEP),
            Command::SubtitleLater => Action::SubtitleDelay(tracks::DELAY_STEP),
            Command::LoadSubtitles => Action::SubtitleDialog,
            Command::FindSubtitles => Action::Feature(Feature::Panel(Panel::FindSubtitles)),
            Command::AspectRatio => {
                Action::Feature(Feature::Aspect(adjust::next_ratio(picture.aspect)))
            }
            Command::Crop => Action::Feature(Feature::Crop(adjust::next_ratio(picture.crop))),
            Command::Zoom => Action::Feature(Feature::Zoom(adjust::next_zoom(picture.zoom))),
            Command::Rotate => self.rotated(1),
            Command::Deinterlace => self.deinterlaced(picture.deinterlace.next()),
            Command::Colors => Action::Feature(Feature::Panel(Panel::Colors)),
            Command::SoundEffects => Action::Feature(Feature::Panel(Panel::Sound)),
            Command::PitchDown => self.pitched(-1),
            Command::PitchUp => self.pitched(1),
            Command::AddBookmark => Action::Feature(Feature::AddBookmark),
            Command::Bookmarks => Action::Feature(Feature::Panel(Panel::Bookmarks)),
            Command::Snapshot => Action::Feature(Feature::Snapshot),
            Command::Visuals => Action::Feature(Feature::Visual(self.features.visual.next())),
            Command::Fullscreen => Action::Fullscreen,
            Command::MiniView => Action::Feature(Feature::MiniView(!self.window.mini)),
            Command::AlwaysOnTop => Action::Feature(Feature::OnTop(!self.features.on_top)),
            Command::OpenFiles => Action::OpenDialog,
            Command::OpenFolder => Action::Feature(Feature::FolderDialog),
            Command::ToggleQueue => Action::ToggleQueue,
            Command::FindInQueue => Action::Feature(Feature::FindInQueue),
            Command::MediaInformation => Action::Feature(Feature::Panel(Panel::Information)),
            Command::Settings => Action::Feature(Feature::Panel(Panel::Settings)),
            Command::Quit => Action::Close,
        }
    }

    pub(super) fn say(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }
    /// Report a control that needs a playing or paused file, or a busy engine.
    pub(super) fn refuse(&mut self, needs_video: bool) {
        let open = matches!(self.snapshot.state.phase, Phase::Ready | Phase::Ended);
        if !open || (needs_video && !self.snapshot.has_video) {
            self.say(if needs_video {
                tr("Open a video to use this")
            } else {
                tr("Open a file to use this")
            });
        } else {
            self.warning = Some(tr("Playback is busy. Try the control again.").into());
        }
    }

    pub(super) fn dispatch_feature(&mut self, feature: Feature, ctx: &egui::Context) {
        let ready = self.snapshot.state.phase == Phase::Ready;
        let video = self.snapshot.has_video
            && matches!(self.snapshot.state.phase, Phase::Ready | Phase::Ended);
        match feature {
            Feature::Panel(panel) => {
                self.set_mini(false, ctx);
                self.toggle_panel(panel);
                if self.subtitle_search.open {
                    self.open_subtitle_search(ctx);
                }
            }
            Feature::Step(forward) => {
                let sent =
                    ready && video && self.worker.as_ref().is_some_and(|w| w.step_frame(forward));
                if sent {
                    self.keyboard_seek = None;
                    // Stepping pauses. Play pressed before that is confirmed must mean play.
                    self.requested_pause = Some((self.snapshot.state.generation, true));
                } else {
                    self.refuse(true);
                }
            }
            Feature::LoopPoint => {
                let Some(position) = self.snapshot.state.position.filter(|_| ready) else {
                    return self.refuse(false);
                };
                let points = self.shown_loop().advance(position);
                self.set_loop(points);
            }
            Feature::Chapter(forward) => {
                let position = self.keyboard_seek.or(self.snapshot.state.position);
                let target = position.filter(|_| ready).and_then(|position| {
                    adjust::chapter_target(&self.snapshot.chapters, position, forward)
                });
                match target {
                    Some(target) => self.dispatch(Action::Seek(target), ctx),
                    None if self.snapshot.chapters.is_empty() => {
                        self.say(tr("This file has no chapters"));
                    }
                    None => self.say(tr("No more chapters in that direction")),
                }
            }
            Feature::Shuffle(shuffle) => {
                self.library.queue.set_shuffle(shuffle);
                self.say(if shuffle {
                    tr("Shuffle on")
                } else {
                    tr("Shuffle off")
                });
            }
            Feature::AudioDelay(delta) => {
                let next = adjust::clamp_audio_delay(self.shown_audio_delay() + delta);
                self.set_audio_delay(next);
            }
            Feature::ResetAudioDelay => self.set_audio_delay(0.0),
            Feature::Aspect(aspect) => {
                let mut picture = self.shown_picture();
                picture.aspect = aspect;
                self.set_picture(
                    picture,
                    tr!("Aspect ratio: {}", adjust::ratio_label(aspect)),
                );
            }
            Feature::Crop(crop) => {
                let mut picture = self.shown_picture();
                picture.crop = crop;
                let label = crop.map_or(tr("None").into(), |_| adjust::ratio_label(crop));
                self.set_picture(picture, tr!("Crop: {}", label));
            }
            Feature::Zoom(zoom) => {
                let mut picture = self.shown_picture();
                picture.zoom = zoom;
                self.set_picture(picture, tr!("Zoom: {}%", (zoom * 100.0).round()));
            }
            Feature::Picture(picture, message) => self.set_picture(picture, message),
            Feature::FileSound(sound, message) => self.set_file_sound(sound, message),
            Feature::AddBookmark => self.add_bookmark(),
            Feature::Bookmark(change) => self.change_bookmark(change),
            Feature::Snapshot => {
                let Some(directory) = self.features.snapshots.clone() else {
                    self.warning = Some(
                        tr("Your Pictures folder could not be found, so snapshots cannot be saved.")
                            .into(),
                    );
                    return;
                };
                if !(video
                    && self
                        .worker
                        .as_ref()
                        .is_some_and(|w| w.snapshot_picture(directory)))
                {
                    self.refuse(true);
                }
            }
            Feature::Visual(visual) if self.reduced_motion && visual != Visual::Off => {
                self.say(tr("Visuals are off while Reduce motion is on"));
            }
            Feature::Visual(visual) => {
                self.features.visual = visual;
                self.say(tr!("Visuals: {}", tr(visual.label())));
            }
            Feature::OnTop(on_top) => {
                self.features.on_top = on_top;
                ctx.send_viewport_cmd(egui::ViewportCommand::WindowLevel(if on_top {
                    egui::WindowLevel::AlwaysOnTop
                } else {
                    egui::WindowLevel::Normal
                }));
                self.say(if on_top {
                    tr("Always on top on")
                } else {
                    tr("Always on top off")
                });
            }
            Feature::MiniView(mini) => self.set_mini(mini, ctx),
            Feature::FindInQueue => {
                self.set_mini(false, ctx);
                self.library.queue_open = true;
                self.library.focus_search = true;
            }
            Feature::QuitAtEnd(quit) => {
                self.features.quit_at_end = quit;
                self.say(if quit {
                    tr("Hushframe will close when the queue ends")
                } else {
                    tr("Hushframe will stay open when the queue ends")
                });
            }
            Feature::SortQueue(by) => {
                self.library.queue.sort(by);
                self.library.queue_dirty = true;
            }
            Feature::FolderDialog => {
                self.start_picker(media_player::engine::PickerKind::Folder, ctx);
            }
        }
    }

    // ---------------------------------------------------------------- playback values

    pub(super) fn shown_loop(&self) -> LoopPoints {
        self.features
            .loop_points
            .filter(|(generation, _)| *generation == self.snapshot.state.generation)
            .map_or(LoopPoints::default(), |(_, points)| points)
    }
    fn set_loop(&mut self, points: LoopPoints) {
        // The engine only needs complete loops; a lone start is remembered here.
        let engine = if points.end.is_some() {
            points
        } else {
            LoopPoints::default()
        };
        if !self.worker.as_ref().is_some_and(|w| w.set_loop(engine)) {
            return self.refuse(false);
        }
        self.features.loop_points = Some((self.snapshot.state.generation, points));
        let time = |seconds| interaction::timestamp(Some(seconds));
        self.say(match (points.start, points.end) {
            (Some(start), Some(end)) => tr!("Looping {} to {}", time(start), time(end)),
            (Some(start), None) => tr!("Loop starts at {}. Choose the end next.", time(start)),
            _ => tr("Loop cleared").into(),
        });
    }
    /// The requested audio delay until the engine confirms it.
    pub(super) fn shown_audio_delay(&self) -> f64 {
        self.features
            .requested_audio_delay
            .filter(|(generation, _)| *generation == self.snapshot.state.generation)
            .map_or(self.snapshot.audio_delay, |(_, delay)| delay)
    }
    fn set_audio_delay(&mut self, delay: f64) {
        if !self
            .worker
            .as_ref()
            .is_some_and(|worker| worker.set_audio_delay(delay))
        {
            return self.refuse(false);
        }
        self.features.requested_audio_delay = Some((self.snapshot.state.generation, delay));
        self.say(tr!("Audio delay {}", adjust::audio_delay_label(delay)));
    }
    fn set_picture(&mut self, picture: adjust::Picture, message: String) {
        if self.request_picture(picture) {
            self.say(message);
        } else {
            self.refuse(true);
        }
    }

    // ---------------------------------------------------------------- per-frame work

    pub(super) fn features_tick(&mut self, ctx: &egui::Context) {
        if let Some((generation, delay)) = self.features.requested_audio_delay
            && (generation != self.snapshot.state.generation
                || (delay - self.snapshot.audio_delay).abs() < 0.005)
        {
            self.features.requested_audio_delay = None;
        }
        // Saved settings reach the engine before the first file opens, and again if it restarts.
        if self.library.started
            && let Some(worker) = &self.worker
        {
            if self.snapshot.subtitle_style != self.features.style {
                worker.set_subtitle_style(self.features.style.clone());
            }
            if self.snapshot.audio_device != self.features.audio_device {
                worker.set_audio_device(self.features.audio_device.clone());
            }
            let visual = if self.reduced_motion {
                Visual::Off
            } else {
                self.features.visual
            };
            if self.snapshot.visual != visual {
                worker.set_visual(visual);
            }
        }
        if let Some(files) = self.features.scan.as_ref().and_then(FolderScan::try_files) {
            self.features.scan = None;
            if files.is_empty() {
                self.warning = Some(tr("This folder has no audio or video files.").into());
            } else {
                self.route_files(files, ctx);
            }
        }
        while let Some(files) = self
            .features
            .server
            .as_ref()
            .and_then(InstanceServer::try_files)
        {
            self.receive_files(files, ctx);
        }
        self.finish_recording();
        self.global_shortcuts_tick(ctx);
    }

    /// Look inside folders without holding up the window, then open what was found.
    pub(super) fn start_scan(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let repaint = ctx.clone();
        match FolderScan::start(paths, move || repaint.request_repaint()) {
            Ok(scan) => self.features.scan = Some(scan),
            Err(_) => self.warning = Some(tr("The folder could not be opened. Try again.").into()),
        }
    }

    /// Startup files count as an outside request, so files arriving with them join the queue.
    pub(super) fn note_external(&mut self) {
        self.features.last_external = Some(Instant::now());
    }
    fn receive_files(&mut self, files: Vec<PathBuf>, ctx: &egui::Context) {
        self.show_window(ctx);
        let files = self.without_addresses(files);
        if files.is_empty() {
            return;
        }
        let waiting = !self.library.started || !self.surface.as_ref().is_some_and(|s| s.ready());
        if waiting || self.startup.is_some() {
            self.startup.get_or_insert_default().extend(files);
            return;
        }
        let together = self
            .features
            .last_external
            .is_some_and(|last| last.elapsed() < SAME_REQUEST);
        self.note_external();
        if together
            && !self.library.queue.is_empty()
            && files
                .iter()
                .all(|path| media_player::media_files::is_media(path))
        {
            self.add_paths(files);
        } else {
            self.route_paths(files, ctx);
        }
    }

    fn global_shortcuts_tick(&mut self, ctx: &egui::Context) {
        // Released while recording, so a key already in use can be pressed again.
        let wanted =
            (self.features.global_shortcuts && self.features.recording.is_none()).then(|| {
                Command::GLOBAL
                    .iter()
                    .filter_map(|c| Some((*c, self.features.shortcuts.global(*c)?.clone())))
                    .collect::<Vec<_>>()
            });
        if wanted != self.features.registered {
            self.features.hotkeys = None;
            self.features.unavailable.clear();
            if let Some(chords) = &wanted {
                let repaint = ctx.clone();
                match GlobalHotkeys::start(chords.clone(), move || repaint.request_repaint()) {
                    Ok(hotkeys) => self.features.hotkeys = Some(hotkeys),
                    Err(_) => tracing::warn!("global_shortcuts_start_failed"),
                }
            }
            self.features.registered = wanted;
        }
        while let Some(event) = self
            .features
            .hotkeys
            .as_ref()
            .and_then(GlobalHotkeys::try_event)
        {
            match event {
                HotkeyEvent::Pressed(command) => {
                    let action = self.command_action(command);
                    self.actions.push(action);
                }
                HotkeyEvent::Unavailable(text) => self.features.unavailable.push(text),
            }
        }
    }

    // ---------------------------------------------------------------- shortcut editing

    fn finish_recording(&mut self) {
        let (Some((command, global)), Some(chord)) =
            (self.features.recording, self.features.recorded.take())
        else {
            return;
        };
        let Some(chord) = chord else {
            self.features.shortcut_message =
                Some(tr("That key cannot be a shortcut. Press another, or Esc to cancel.").into());
            return;
        };
        self.change_shortcut(command, global, Some(chord));
    }
    /// Assign or clear a shortcut and explain the result. Stays in recording when refused.
    pub(super) fn change_shortcut(&mut self, command: Command, global: bool, chord: Option<Chord>) {
        let refusal = chord.as_ref().and_then(|chord| {
            if global {
                chord.unsafe_global()
            } else {
                chord.reserved()
            }
        });
        if let Some(reason) = refusal {
            self.features.shortcut_message =
                Some(tr!("{} Press another, or Esc to cancel.", tr(reason)));
            return;
        }
        self.features.recording = None;
        let text = chord.as_ref().map(Chord::to_string);
        let shortcuts = &mut self.features.shortcuts;
        let previous = if global {
            shortcuts.set_global(command, chord)
        } else {
            shortcuts.set(command, chord)
        };
        self.features.shortcut_message = Some(match (text, previous) {
            (Some(text), Some(previous)) => tr!(
                "{} moved from “{}” to “{}”.",
                text,
                tr(previous.label()),
                tr(command.label())
            ),
            (Some(text), None) => tr!("{} now does “{}”.", text, tr(command.label())),
            (None, _) => tr!("“{}” has no shortcut.", tr(command.label())),
        });
    }

    fn shortcut_row(&mut self, ui: &mut egui::Ui, command: Command, global: bool) {
        let recording = self.features.recording == Some((command, global));
        let chord = if global {
            self.features.shortcuts.global(command)
        } else {
            self.features.shortcuts.chord(command)
        }
        .map(Chord::to_string);
        ui.horizontal(|ui| {
            let text = if recording {
                tr("Press keys…").to_owned()
            } else {
                chord.clone().unwrap_or_else(|| tr("None").into())
            };
            let button = ui.add(
                egui::Button::new(text)
                    .selected(recording)
                    .min_size(egui::vec2(140.0, 36.0)),
            );
            let current = chord.clone().unwrap_or_else(|| tr("None").into());
            button.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::accesskit::Role::Button,
                    true,
                    tr!(
                        "Change shortcut for {}, now {}",
                        tr(command.label()),
                        current
                    ),
                )
            });
            if button.clicked() {
                self.features.recording = (!recording).then_some((command, global));
                self.features.recorded = None;
                self.features.shortcut_message = None;
            }
            let clear = ui.add_enabled(chord.is_some(), egui::Button::new(tr("Clear")));
            clear.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::accesskit::Role::Button,
                    chord.is_some(),
                    tr!("Clear shortcut for {}", tr(command.label())),
                )
            });
            if clear.clicked() {
                self.change_shortcut(command, global, None);
            }
            ui.label(tr(command.label()));
        });
    }

    pub(super) fn shortcut_panel(&mut self, ui: &mut egui::Ui) {
        ui.label(tr("Choose a shortcut, then press the keys you want."));
        // Fixed height, so the list does not move when a message appears.
        ui.allocate_ui(egui::vec2(ui.available_width(), 40.0), |ui| {
            ui.set_min_height(40.0);
            if let Some(message) = &self.features.shortcut_message {
                ui.colored_label(ui::ACCENT, message);
            }
        });
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 240.0).clamp(120.0, 420.0))
            .show(ui, |ui| {
                for command in Command::ALL {
                    self.shortcut_row(ui, *command, false);
                }
                ui.separator();
                ui.heading(tr("While using other apps"));
                ui.checkbox(
                    &mut self.features.global_shortcuts,
                    tr("Use media keys and global shortcuts"),
                )
                .on_hover_text(tr("Control Hushframe while another app is in front"));
                if self.features.global_shortcuts {
                    ui.label(tr("The play, stop, next and previous keys on your keyboard or headset control Hushframe. You can also add your own."));
                    if !self.features.unavailable.is_empty() {
                        ui.colored_label(
                            ui::ERROR,
                            tr!(
                                "Another app already uses: {}",
                                self.features.unavailable.join(", ")
                            ),
                        );
                    }
                    for command in Command::GLOBAL {
                        self.shortcut_row(ui, *command, true);
                    }
                }
                ui.separator();
                ui.heading(tr("Fixed keys"));
                for (key, action) in [
                    ("Esc", tr("Close a popup or panel; leave fullscreen or the mini view")),
                    ("Tab / Shift+Tab", tr("Move keyboard focus")),
                    ("F10", tr("Move focus to the menu bar")),
                    (
                        "Alt+F, P, A, D, S, V",
                        tr("Open the File, Playback, Audio, Video, Subtitles or View menu"),
                    ),
                    (tr("Arrow keys / Enter"), tr("Move within an open menu / choose")),
                ] {
                    ui.horizontal_wrapped(|ui| {
                        ui.strong(key);
                        ui.label(action);
                    });
                }
                ui.label(tr("Focused buttons use Space. Focused sliders use arrow keys. Click the viewing area or press Esc to return to playback shortcuts."));
                ui.label(tr("Double-click the viewing area to toggle fullscreen."));
                ui.separator();
                if ui.button(tr("Reset all shortcuts")).clicked() {
                    self.features.shortcuts = Shortcuts::default();
                    self.features.recording = None;
                    self.features.shortcut_message = Some(tr("All shortcuts are back to normal.").into());
                }
            });
    }

    // ---------------------------------------------------------------- menus

    /// A menu entry that runs a command and closes the menu.
    pub(super) fn command_item(
        &mut self,
        ui: &mut egui::Ui,
        enabled: bool,
        text: &str,
        command: Command,
    ) {
        let label = self.features.menu(text, command);
        if ui.add_enabled(enabled, egui::Button::new(label)).clicked() {
            let ctx = ui.ctx().clone();
            let action = self.command_action(command);
            self.enqueue(action, &ctx);
            ui.close();
        }
    }
    pub(super) fn choice(
        &mut self,
        ui: &mut egui::Ui,
        selected: bool,
        label: String,
        feature: Feature,
    ) {
        if ui.selectable_label(selected, label).clicked() {
            let ctx = ui.ctx().clone();
            self.enqueue(Action::Feature(feature), &ctx);
            ui.close();
        }
    }

    pub(super) fn video_menu(&mut self, ui: &mut egui::Ui) {
        let video = self.snapshot.has_video
            && matches!(self.snapshot.state.phase, Phase::Ready | Phase::Ended);
        let picture = self.shown_picture();
        let ratios = || std::iter::once(None).chain(adjust::RATIOS.iter().copied().map(Some));
        ui.add_enabled_ui(video, |ui| {
            let label = self.features.menu(tr("Aspect ratio"), Command::AspectRatio);
            ui.menu_button(label, |ui| {
                for ratio in ratios() {
                    self.choice(
                        ui,
                        picture.aspect == ratio,
                        adjust::ratio_label(ratio),
                        Feature::Aspect(ratio),
                    );
                }
            });
            let label = self.features.menu(tr("Crop"), Command::Crop);
            ui.menu_button(label, |ui| {
                for ratio in ratios() {
                    let label = ratio.map_or(tr("None").into(), |_| adjust::ratio_label(ratio));
                    self.choice(ui, picture.crop == ratio, label, Feature::Crop(ratio));
                }
            });
            let label = self.features.menu(tr("Zoom"), Command::Zoom);
            ui.menu_button(label, |ui| {
                for zoom in adjust::ZOOMS {
                    self.choice(
                        ui,
                        (picture.zoom - zoom).abs() < 0.001,
                        format!("{:.0}%", zoom * 100.0),
                        Feature::Zoom(*zoom),
                    );
                }
            });
        });
        ui.add_enabled_ui(video, |ui| self.picture_effects_menu(ui));
        ui.separator();
        self.command_item(ui, video, tr("Take a snapshot"), Command::Snapshot);
        if let Some(directory) = &self.features.snapshots {
            // The last two folders are enough to recognize it; the tooltip has the full path.
            let parts: Vec<_> = directory.iter().collect();
            let short: PathBuf = parts[parts.len().saturating_sub(2)..].iter().collect();
            ui.colored_label(ui::SECONDARY, tr!("Saved in {}", short.display()))
                .on_hover_text(directory.display().to_string());
        }
    }

    /// Loop, frame and chapter entries of the Playback menu.
    pub(super) fn position_menu(&mut self, ui: &mut egui::Ui) {
        let ready = self.snapshot.state.phase == Phase::Ready;
        let video = ready && self.snapshot.has_video;
        let seekable = ready && self.snapshot.state.seekable;
        self.command_item(ui, seekable, tr("Jump to time…"), Command::JumpToTime);
        self.command_item(ui, video, tr("Previous frame"), Command::FrameBack);
        self.command_item(ui, video, tr("Next frame"), Command::FrameForward);
        let text = match self.shown_loop() {
            LoopPoints { end: Some(_), .. } => tr("Clear loop"),
            LoopPoints { start: Some(_), .. } => tr("Set loop end here"),
            _ => tr("Set loop start here"),
        };
        self.command_item(ui, seekable, text, Command::LoopPoints);
        self.bookmark_menu(ui, seekable);
        let chapters = self.snapshot.chapters.clone();
        ui.add_enabled_ui(seekable && !chapters.is_empty(), |ui| {
            ui.menu_button(tr("Chapters"), |ui| {
                self.command_item(ui, true, tr("Previous chapter"), Command::PreviousChapter);
                self.command_item(ui, true, tr("Next chapter"), Command::NextChapter);
                ui.separator();
                let current = self
                    .snapshot
                    .state
                    .position
                    .and_then(|position| adjust::current_chapter(&chapters, position));
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (index, chapter) in chapters.iter().enumerate() {
                            let title = chapter
                                .title
                                .clone()
                                .unwrap_or_else(|| tr!("Chapter {}", index + 1));
                            let time = interaction::timestamp(Some(chapter.start));
                            if ui
                                .selectable_label(
                                    current == Some(index),
                                    format!("{time}  {title}"),
                                )
                                .clicked()
                            {
                                let ctx = ui.ctx().clone();
                                self.enqueue(Action::Seek(chapter.start), &ctx);
                                ui.close();
                            }
                        }
                    });
            });
        });
    }

    pub(super) fn set_language(&mut self, language: Option<Language>) {
        self.features.language = language;
        i18n::set_language(language.unwrap_or_else(|| {
            // Developer checks read English text whatever Windows uses.
            if self.probe.is_some() || self.verify.is_some() {
                Language::English
            } else {
                Language::from_windows(media_player::engine::windows_language())
            }
        }));
    }
    /// Language choice on the settings page.
    pub(super) fn language_setting(&mut self, ui: &mut egui::Ui) {
        let name = |language: Option<Language>| {
            language.map_or_else(|| tr("Same as Windows"), Language::name)
        };
        let title = tr!("Language: {}", name(self.features.language));
        ui.menu_button(title, |ui| {
            for language in std::iter::once(None).chain(Language::ALL.map(Some)) {
                let selected = self.features.language == language;
                if ui.selectable_label(selected, name(language)).clicked() {
                    self.set_language(language);
                    ui.close();
                }
            }
        });
    }
    /// Moving pictures for files without video.
    pub(super) fn visual_menu(&mut self, ui: &mut egui::Ui) {
        let label = self.features.menu(tr("Visuals"), Command::Visuals);
        ui.add_enabled_ui(!self.reduced_motion, |ui| {
            ui.menu_button(label, |ui| {
                for visual in Visual::ALL {
                    self.choice(
                        ui,
                        self.features.visual == visual,
                        tr(visual.label()).into(),
                        Feature::Visual(visual),
                    );
                }
                ui.colored_label(ui::SECONDARY, tr("Shown for files without video."));
            });
        })
        .response
        .on_disabled_hover_text(tr("Turn off Reduce motion in Settings to use visuals"));
    }

    /// Output device and synchronization entries of the Audio menu.
    pub(super) fn sound_menu(&mut self, ui: &mut egui::Ui) {
        let ctx = ui.ctx().clone();
        ui.menu_button(tr("Output device"), |ui| {
            // Devices come and go, so look again while the list is open.
            if self
                .features
                .devices_requested
                .is_none_or(|time| time.elapsed() > Duration::from_secs(2))
                && let Some(worker) = &self.worker
            {
                worker.refresh_audio_devices();
                self.features.devices_requested = Some(Instant::now());
            }
            ctx.request_repaint_after(Duration::from_secs(2));
            let selected = self.features.audio_device.clone();
            let mut devices: Vec<(String, String)> = self
                .snapshot
                .audio_devices
                .iter()
                .filter(|device| device.name != "auto")
                .map(|device| (device.name.clone(), device.description.clone()))
                .collect();
            if selected != "auto" && !devices.iter().any(|(name, _)| *name == selected) {
                devices.push((selected.clone(), tr("Chosen device (not connected)").into()));
            }
            devices.insert(0, ("auto".into(), tr("Windows default").into()));
            for (name, description) in devices {
                if ui.selectable_label(name == selected, description).clicked() {
                    self.features.audio_device = name;
                    ctx.request_repaint();
                    ui.close();
                }
            }
        });
        self.sound_effects_menu(ui);
        ui.separator();
        ui.label(tr!(
            "Audio delay: {}",
            adjust::audio_delay_label(self.shown_audio_delay())
        ));
        ui.add_enabled_ui(self.snapshot.state.phase == Phase::Ready, |ui| {
            ui.horizontal(|ui| {
                for (text, hint, command) in [
                    (
                        tr("Earlier"),
                        tr("Play sound 0.05 seconds earlier"),
                        Command::AudioEarlier,
                    ),
                    (
                        tr("Later"),
                        tr("Play sound 0.05 seconds later"),
                        Command::AudioLater,
                    ),
                ] {
                    if ui
                        .button(text)
                        .on_hover_text(self.features.tip(hint, command))
                        .clicked()
                    {
                        let action = self.command_action(command);
                        self.enqueue(action, &ctx);
                    }
                }
                if ui.button(tr("Reset")).clicked() {
                    self.enqueue(Action::Feature(Feature::ResetAudioDelay), &ctx);
                }
            });
        });
    }

    /// Look of text subtitles. Changes apply at once and are saved.
    pub(super) fn subtitle_appearance(&mut self, ui: &mut egui::Ui) {
        ui.menu_button(tr("Appearance"), |ui| {
            let style = &mut self.features.style;
            ui.menu_button(tr("Size"), |ui| {
                for scale in adjust::SUBTITLE_SCALES {
                    if ui
                        .selectable_label(style.scale == *scale, format!("{:.0}%", scale * 100.0))
                        .clicked()
                    {
                        style.scale = *scale;
                    }
                }
            });
            ui.menu_button(tr("Font"), |ui| {
                if ui
                    .selectable_label(style.font.is_none(), tr("Default"))
                    .clicked()
                {
                    style.font = None;
                }
                for font in adjust::SUBTITLE_FONTS {
                    if ui
                        .selectable_label(style.font.as_deref() == Some(font), *font)
                        .clicked()
                    {
                        style.font = Some((*font).to_owned());
                    }
                }
            });
            ui.menu_button(tr("Color"), |ui| {
                for (name, label, _) in adjust::SUBTITLE_COLORS {
                    if ui
                        .selectable_label(style.color == *name, tr(label))
                        .clicked()
                    {
                        style.color = name;
                    }
                }
            });
            ui.menu_button(tr("Text encoding"), |ui| {
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .show(ui, |ui| {
                        for (name, label) in adjust::SUBTITLE_ENCODINGS {
                            if ui
                                .selectable_label(style.encoding == *name, tr(label))
                                .on_hover_text(tr("For subtitle files that show wrong characters"))
                                .clicked()
                            {
                                style.encoding = name;
                            }
                        }
                    });
            });
            if ui
                .add_enabled(
                    *style != SubtitleStyle::default(),
                    egui::Button::new(tr("Reset appearance")),
                )
                .clicked()
            {
                *style = SubtitleStyle::default();
            }
            ui.colored_label(
                ui::SECONDARY,
                tr("Styled and picture subtitles keep their own look."),
            );
            ui.ctx().request_repaint_after(Duration::from_millis(100));
        });
    }

    // ---------------------------------------------------------------- panels

    pub(super) fn open_jump(&mut self) {
        self.features.jump_text.clear();
        self.features.jump_error = None;
        self.features.focus_jump = true;
    }
    pub(super) fn feature_panels(&mut self, ctx: &egui::Context) {
        let mut open = self.features.jump_open;
        ui::dialog(ctx, tr("Jump to time"))
            .open(&mut open)
            .default_width(280.0)
            .collapsible(false)
            .resizable(false)
            .show(ctx, |ui| {
                ui.label(tr!(
                    "Time, up to {}",
                    interaction::timestamp(self.snapshot.state.duration)
                ));
                let field = ui.add(
                    egui::TextEdit::singleline(&mut self.features.jump_text)
                        .desired_width(200.0)
                        .hint_text("1:23:45"),
                );
                if std::mem::take(&mut self.features.focus_jump) {
                    field.request_focus();
                }
                if field.changed() {
                    self.features.jump_error = None;
                }
                let entered = field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if ui.button(tr("Jump")).clicked() || entered {
                    self.jump(ctx);
                }
                if let Some(error) = self.features.jump_error {
                    ui.colored_label(ui::ERROR, tr(error));
                }
            });
        self.features.jump_open &= open;

        let mut open = self.features.information_open;
        ui::dialog(ctx, tr("Media information"))
            .open(&mut open)
            .default_width(420.0)
            .collapsible(false)
            .show(ctx, |ui| self.information(ui));
        self.features.information_open &= open;
        self.subtitle_search_panel(ctx);
    }
    pub(super) fn jump(&mut self, ctx: &egui::Context) {
        let state = &self.snapshot.state;
        let time = interaction::parse_timestamp(&self.features.jump_text);
        self.features.jump_error = match time {
            None => Some(tr("Type a time such as 1:23 or 1:02:03.")),
            _ if state.phase != Phase::Ready => Some(tr("Open a file first.")),
            _ if !state.seekable => Some(tr("This file cannot be moved to another time.")),
            Some(time) if state.duration.is_some_and(|duration| time > duration) => {
                Some(tr("That is past the end of this file."))
            }
            Some(time) => {
                self.enqueue(Action::Seek(time), ctx);
                self.features.jump_open = false;
                None
            }
        };
        self.features.focus_jump = self.features.jump_error.is_some();
    }
    fn information(&mut self, ui: &mut egui::Ui) {
        let state = &self.snapshot.state;
        let Some(path) = state
            .media
            .clone()
            .filter(|_| matches!(state.phase, Phase::Ready | Phase::Ended))
        else {
            ui.label(tr("Open a file to see its details."));
            return;
        };
        if self
            .features
            .information_requested
            .is_none_or(|time| time.elapsed() >= INFORMATION_INTERVAL)
            && let Some(worker) = &self.worker
        {
            // A busy worker refuses; ask again on the next frame instead of an interval later.
            if worker.request_information() {
                self.features.information_requested = Some(Instant::now());
            } else {
                ui.ctx().request_repaint();
            }
        }
        ui.ctx().request_repaint_after(INFORMATION_INTERVAL);
        egui::ScrollArea::vertical()
            .max_height((ui.ctx().content_rect().height() - 160.0).clamp(120.0, 480.0))
            .show(ui, |ui| {
                ui.strong(path.file_name().unwrap_or_default().to_string_lossy());
                ui.label(
                    path.parent()
                        .map(|folder| folder.display().to_string())
                        .unwrap_or_default(),
                );
                let sections = self
                    .snapshot
                    .information
                    .as_ref()
                    .filter(|(generation, _)| *generation == state.generation)
                    .map(|(_, sections)| sections.as_slice())
                    .unwrap_or_default();
                for section in sections {
                    ui.separator();
                    ui.heading(&section.heading);
                    egui::Grid::new(&section.heading)
                        .num_columns(2)
                        .min_row_height(22.0)
                        .show(ui, |ui| {
                            for (label, value) in &section.rows {
                                ui.colored_label(ui::SECONDARY, label);
                                ui.add(egui::Label::new(value).wrap());
                                ui.end_row();
                            }
                        });
                }
            });
    }

    /// Chapter starts and the loop region, drawn over the seek slider.
    pub(super) fn seek_marks(&self, ui: &egui::Ui, rect: egui::Rect, duration: f64) {
        if duration <= 0.0 {
            return;
        }
        let inset = rect.height() / 2.5;
        let x = |seconds: f64| {
            let fraction = (seconds / duration).clamp(0.0, 1.0) as f32;
            rect.left() + inset + fraction * (rect.width() - 2.0 * inset)
        };
        let points = self.shown_loop();
        if let Some(start) = points.start {
            let end = points.end.unwrap_or(start);
            let y = rect.center().y + 9.0;
            ui.painter()
                .hline(x(start)..=x(end), y, egui::Stroke::new(3.0, ui::ACCENT));
            for edge in [Some(start), points.end].into_iter().flatten() {
                ui.painter().vline(
                    x(edge),
                    rect.center().y - 10.0..=y + 1.0,
                    egui::Stroke::new(2.0, ui::ACCENT),
                );
            }
        }
        for bookmark in self.bookmarks() {
            let center = egui::pos2(x(bookmark.position_ms as f64 / 1000.0), rect.top() + 4.0);
            let corner = |dx, dy| center + egui::vec2(dx, dy);
            ui.painter().add(egui::Shape::convex_polygon(
                vec![corner(-4.0, -4.0), corner(4.0, -4.0), corner(0.0, 4.0)],
                ui::ACCENT,
                egui::Stroke::NONE,
            ));
        }
        for chapter in self.snapshot.chapters.iter().filter(|c| c.start > 0.0) {
            let center = rect.center().y;
            ui.painter().vline(
                x(chapter.start),
                center + 5.0..=center + 11.0,
                egui::Stroke::new(1.5, ui::SECONDARY),
            );
        }
    }

    /// Values for developer verification records.
    pub(super) fn feature_record(&self) -> serde_json::Value {
        let f = &self.features;
        serde_json::json!({
            "on_top": f.on_top,
            "quit_at_end": f.quit_at_end,
            "mini": self.window.mini,
            "window_moves": self.window.moves,
            "home": self.at_home,
            "hidden": self.window.hidden,
            "tray_shown": self.window.tray_shown(),
            "taskbar_shown": self.window.taskbar_shown(),
            "awake": format!("{:?}", self.window.awake),
            "path_text": self.path,
            "path_error": self.path_error,
            "controls_fit": self.controls_fit,
            "thumbnails": self.pictures.ready(),
            "jump_open": f.jump_open,
            "jump_error": f.jump_error,
            "information_open": f.information_open,
            "information": self.snapshot.information.as_ref().map(|(_, sections)| sections
                .iter()
                .flat_map(|s| s.rows.iter().map(move |(k, v)| (format!("{}.{k}", s.heading), v.clone())))
                .collect::<std::collections::BTreeMap<_, _>>()),
            "audio_delay": self.snapshot.audio_delay,
            "loop": [self.shown_loop().start, self.shown_loop().end],
            "engine_loop": [self.snapshot.loop_points.start, self.snapshot.loop_points.end],
            "engine_picture": self.snapshot.engine_picture,
            "chapters": self.snapshot.chapters.iter().map(|c| (c.title.clone(), c.start)).collect::<Vec<_>>(),
            "transport_muted": self.transport.muted,
            "shuffle": self.library.queue.shuffle(),
            "search": self.library.search,
            "matches": self.library.matches.as_ref().map(|(_, _, found)| found.clone()),
            "audio_device": f.audio_device,
            "visual": f.visual.as_str(),
            "language": f.language.map(Language::code),
            "backdrop": format!("{:?}", self.snapshot.backdrop),
            "audio_output": self.snapshot.audio_output,
            "audio_devices": self.snapshot.audio_devices.len(),
            "subtitle_style": [f.style.scale.to_string(), f.style.font.clone().unwrap_or_default(), f.style.color.to_owned(), f.style.encoding.to_owned()],
            "shortcut_message": f.shortcut_message,
            "recording": f.recording.map(|(command, _)| command.id()),
            "unavailable_shortcuts": f.unavailable,
            "effects": self.effects_record(),
        })
    }
    /// Developer verification: set the jump text as if typed.
    pub(super) fn type_jump(&mut self, text: &str) {
        self.features.jump_text = text.to_owned();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Key, Modifiers};

    #[test]
    fn key_presses_become_chords_on_any_layout() {
        let text = |key, physical, modifiers| {
            chord_of(key, physical, modifiers).map(|chord| chord.stored())
        };
        assert_eq!(
            text(Key::ArrowLeft, None, Modifiers::SHIFT).unwrap(),
            "Shift+Left"
        );
        assert_eq!(
            text(Key::Comma, None, Modifiers::CTRL).unwrap(),
            "Ctrl+Comma"
        );
        assert_eq!(
            text(Key::Exclamationmark, Some(Key::Num1), Modifiers::SHIFT).unwrap(),
            "Shift+1"
        );
        assert_eq!(text(Key::Escape, None, Modifiers::NONE), None);
        // Every default can actually be typed: its key name comes from a real key.
        for command in Command::ALL {
            if let Some(chord) = Shortcuts::default().chord(*command) {
                assert!(
                    Key::ALL
                        .iter()
                        .any(|key| key_name(*key) == Some(chord.key())),
                    "{chord}"
                );
            }
        }
    }
    #[test]
    fn typing_keys_stay_with_the_focused_control() {
        let works = |text| works_with_focus(&Chord::parse(text).unwrap());
        assert!(works("Ctrl+O") && works("F5") && works("Ctrl+Shift+O"));
        assert!(!works("F") && !works("Space") && !works("Ctrl+Left") && !works("Ctrl+Alt+Q"));
    }
}
