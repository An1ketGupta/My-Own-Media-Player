//! Commands that a keyboard shortcut can trigger, their defaults, and validated key chords.
//! Pure data: the application maps key names to its input library and Windows key codes.
use crate::i18n::tr;
use std::collections::BTreeMap;
use std::fmt;

macro_rules! commands {
    ($($variant:ident, $id:literal, $label:literal, $default:literal, $repeats:literal;)*) => {
        #[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
        pub enum Command { $($variant),* }
        impl Command {
            /// Every command, in the order the shortcut list shows them.
            pub const ALL: &[Self] = &[$(Self::$variant),*];
            /// Stable name in the settings file.
            pub fn id(self) -> &'static str { match self { $(Self::$variant => $id),* } }
            pub fn label(self) -> &'static str { match self { $(Self::$variant => $label),* } }
            fn default_text(self) -> &'static str { match self { $(Self::$variant => $default),* } }
            /// Whether holding the key repeats the command.
            pub fn repeats(self) -> bool { match self { $(Self::$variant => $repeats),* } }
        }
    };
}
commands! {
    PlayPause, "play_pause", "Play / pause / replay", "Space", false;
    Stop, "stop", "Stop", "", false;
    Previous, "previous", "Previous queue item", "PageUp", false;
    Next, "next", "Next queue item", "PageDown", false;
    SeekBack, "seek_back", "Back 5 seconds", "Left", true;
    SeekForward, "seek_forward", "Forward 5 seconds", "Right", true;
    SeekBackLong, "seek_back_long", "Back 30 seconds", "Shift+Left", true;
    SeekForwardLong, "seek_forward_long", "Forward 30 seconds", "Shift+Right", true;
    JumpToTime, "jump_to_time", "Jump to time", "Ctrl+T", false;
    FrameBack, "frame_back", "Previous frame", "Comma", true;
    FrameForward, "frame_forward", "Next frame", "Period", true;
    LoopPoints, "loop_points", "Set A\u{2013}B loop start, end, then clear", "L", false;
    PreviousChapter, "previous_chapter", "Previous chapter", "Shift+PageUp", false;
    NextChapter, "next_chapter", "Next chapter", "Shift+PageDown", false;
    AddBookmark, "add_bookmark", "Add a bookmark here", "B", false;
    Bookmarks, "bookmarks", "Bookmarks", "Ctrl+B", false;
    Shuffle, "shuffle", "Shuffle on / off", "", false;
    QuitAtEnd, "quit_at_end", "Close when the queue ends on / off", "", false;
    VolumeUp, "volume_up", "Volume up 5%", "Up", true;
    VolumeDown, "volume_down", "Volume down 5%", "Down", true;
    Mute, "mute", "Mute / unmute", "M", false;
    AudioEarlier, "audio_earlier", "Sound 0.05 seconds earlier", "J", true;
    AudioLater, "audio_later", "Sound 0.05 seconds later", "K", true;
    PitchDown, "pitch_down", "Pitch down one semitone", "", true;
    PitchUp, "pitch_up", "Pitch up one semitone", "", true;
    SoundEffects, "sound_effects", "Equalizer and sound effects", "Ctrl+E", false;
    SubtitleEarlier, "subtitle_earlier", "Subtitles 0.1 seconds earlier", "OpenBracket", true;
    SubtitleLater, "subtitle_later", "Subtitles 0.1 seconds later", "CloseBracket", true;
    LoadSubtitles, "load_subtitles", "Load subtitle file", "Ctrl+Shift+O", false;
    FindSubtitles, "find_subtitles", "Find subtitles online", "", false;
    AspectRatio, "aspect_ratio", "Next aspect ratio", "A", false;
    Crop, "crop", "Next crop", "C", false;
    Zoom, "zoom", "Next zoom", "Z", false;
    Rotate, "rotate", "Rotate a quarter turn", "R", false;
    Deinterlace, "deinterlace", "Next deinterlacing mode", "D", false;
    Colors, "colors", "Picture colors", "", false;
    Snapshot, "snapshot", "Take a snapshot", "Shift+S", false;
    Visuals, "visuals", "Next visual for audio", "V", false;
    Fullscreen, "fullscreen", "Fullscreen on / off", "F", false;
    MiniView, "mini_view", "Mini view on / off", "Ctrl+M", false;
    AlwaysOnTop, "always_on_top", "Always on top on / off", "T", false;
    OpenFiles, "open_files", "Open files", "Ctrl+O", false;
    OpenFolder, "open_folder", "Open folder", "", false;
    ToggleQueue, "toggle_queue", "Show / hide queue", "Ctrl+L", false;
    FindInQueue, "find_in_queue", "Find in queue", "Ctrl+F", false;
    MediaInformation, "media_information", "Media information", "Ctrl+I", false;
    Settings, "settings", "Settings", "Ctrl+Comma", false;
    Quit, "quit", "Close window", "Ctrl+Q", false;
}
impl Command {
    /// Commands that may also have a shortcut that works while another app is in front.
    pub const GLOBAL: &[Self] = &[
        Self::PlayPause,
        Self::Stop,
        Self::Previous,
        Self::Next,
        Self::VolumeUp,
        Self::VolumeDown,
        Self::Mute,
    ];
    pub fn parse(id: &str) -> Option<Self> {
        Self::ALL.iter().copied().find(|command| command.id() == id)
    }
}

/// Key names accepted in settings, with the text shown to people.
pub(crate) const KEYS: &[(&str, &str)] = &[
    ("Space", "Space"),
    ("Left", "Left"),
    ("Right", "Right"),
    ("Up", "Up"),
    ("Down", "Down"),
    ("PageUp", "PageUp"),
    ("PageDown", "PageDown"),
    ("Home", "Home"),
    ("End", "End"),
    ("Insert", "Insert"),
    ("Delete", "Delete"),
    ("Backspace", "Backspace"),
    ("Comma", ","),
    ("Period", "."),
    ("Slash", "/"),
    ("Backslash", "\\"),
    ("Semicolon", ";"),
    ("Quote", "'"),
    ("Backtick", "`"),
    ("Minus", "-"),
    ("Equals", "="),
    ("OpenBracket", "["),
    ("CloseBracket", "]"),
];

/// A key with optional modifiers, for example `Ctrl+Shift+O`.
#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct Chord {
    pub ctrl: bool,
    pub alt: bool,
    pub shift: bool,
    key: String,
}
impl Chord {
    /// `None` for an unknown key name.
    pub fn new(ctrl: bool, alt: bool, shift: bool, key: &str) -> Option<Self> {
        let single = key.len() == 1
            && key
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit());
        let function = key
            .strip_prefix('F')
            .and_then(|n| n.parse::<u8>().ok())
            .is_some_and(|n| (1..=24).contains(&n) && key == format!("F{n}"));
        (single || function || KEYS.iter().any(|(name, _)| *name == key)).then(|| Self {
            ctrl,
            alt,
            shift,
            key: key.to_owned(),
        })
    }
    pub fn key(&self) -> &str {
        &self.key
    }
    pub fn parse(text: &str) -> Option<Self> {
        let mut parts: Vec<&str> = text.split('+').collect();
        let key = parts.pop()?;
        let (mut ctrl, mut alt, mut shift) = (false, false, false);
        for part in parts {
            let flag = match part {
                "Ctrl" => &mut ctrl,
                "Alt" => &mut alt,
                "Shift" => &mut shift,
                _ => return None,
            };
            if std::mem::replace(flag, true) {
                return None;
            }
        }
        Self::new(ctrl, alt, shift, key)
    }
    /// Text for the settings file; `parse` reads it back.
    pub fn stored(&self) -> String {
        self.with_key(&self.key, |name| name)
    }
    fn with_key(&self, key: &str, shown: fn(&str) -> &str) -> String {
        let part = |on: bool, name| match on {
            true => format!("{}+", shown(name)),
            false => String::new(),
        };
        format!(
            "{}{}{}{key}",
            part(self.ctrl, "Ctrl"),
            part(self.alt, "Alt"),
            part(self.shift, "Shift"),
        )
    }
    /// Why this chord cannot be a shortcut inside the window.
    pub fn reserved(&self) -> Option<&'static str> {
        if self.alt && !self.ctrl && !self.shift && "FPADSV".contains(&self.key) {
            return Some("That shortcut opens a menu.");
        }
        if self.alt && !self.ctrl && matches!(self.key.as_str(), "F4" | "Space") {
            return Some("Windows uses that shortcut.");
        }
        if self.key == "F10" && !self.ctrl && !self.alt {
            return Some("F10 moves to the menu bar.");
        }
        if self.ctrl && !self.alt && matches!(self.key.as_str(), "A" | "C" | "V" | "X" | "Z" | "Y")
        {
            return Some("That shortcut edits text.");
        }
        None
    }
    /// Why this chord cannot be registered for use while another app is in front.
    pub fn unsafe_global(&self) -> Option<&'static str> {
        if self.ctrl || self.alt || (self.key.starts_with('F') && self.key.len() > 1) {
            None
        } else {
            Some("A shortcut for other apps needs Ctrl, Alt or a function key.")
        }
    }
}
impl fmt::Display for Chord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let shown = KEYS
            .iter()
            .find(|(name, _)| *name == self.key)
            .map_or(self.key.as_str(), |(_, shown)| shown);
        f.write_str(&self.with_key(tr(shown), tr))
    }
}

/// Current chord of every command. Only differences from the defaults are stored.
#[derive(Clone, Debug, PartialEq)]
pub struct Shortcuts {
    chords: BTreeMap<Command, Chord>,
    global: BTreeMap<Command, Chord>,
}
impl Default for Shortcuts {
    fn default() -> Self {
        Self {
            chords: Command::ALL
                .iter()
                .filter_map(|c| Some((*c, Chord::parse(c.default_text())?)))
                .collect(),
            global: BTreeMap::new(),
        }
    }
}
impl Shortcuts {
    pub fn chord(&self, command: Command) -> Option<&Chord> {
        self.chords.get(&command)
    }
    pub fn global(&self, command: Command) -> Option<&Chord> {
        self.global.get(&command)
    }
    pub fn command(&self, chord: &Chord) -> Option<Command> {
        self.chords
            .iter()
            .find(|(_, value)| *value == chord)
            .map(|(command, _)| *command)
    }
    /// Assign or clear a shortcut. A chord belongs to one command, so it moves here from the
    /// command returned.
    pub fn set(&mut self, command: Command, chord: Option<Chord>) -> Option<Command> {
        Self::assign(&mut self.chords, command, chord)
    }
    pub fn set_global(&mut self, command: Command, chord: Option<Chord>) -> Option<Command> {
        Self::assign(&mut self.global, command, chord)
    }
    fn assign(
        map: &mut BTreeMap<Command, Chord>,
        command: Command,
        chord: Option<Chord>,
    ) -> Option<Command> {
        let Some(chord) = chord else {
            map.remove(&command);
            return None;
        };
        let previous = map
            .iter()
            .find(|(owner, value)| **owner != command && **value == chord)
            .map(|(owner, _)| *owner);
        if let Some(previous) = previous {
            map.remove(&previous);
        }
        map.insert(command, chord);
        previous
    }
    /// Settings entries that differ from the defaults: (command, chord text or "" for none).
    pub fn changes(&self) -> Vec<(Command, String)> {
        let defaults = Self::default();
        Command::ALL
            .iter()
            .filter(|c| self.chords.get(c) != defaults.chords.get(c))
            .map(|c| (*c, self.chords.get(c).map_or(String::new(), Chord::stored)))
            .collect()
    }
    pub fn global_entries(&self) -> Vec<(Command, String)> {
        self.global.iter().map(|(c, v)| (*c, v.stored())).collect()
    }
    /// Apply stored entries over the defaults. Returns the entries that were rejected.
    pub fn restore<'a>(
        &mut self,
        entries: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Vec<String> {
        let mut rejected = Vec::new();
        let mut accepted = Vec::new();
        for (id, text) in entries {
            let chord = Chord::parse(text).filter(|chord| chord.reserved().is_none());
            match Command::parse(id) {
                Some(command) if text.is_empty() || chord.is_some() => {
                    // Clear first so swapped defaults do not evict each other.
                    self.chords.remove(&command);
                    accepted.push((command, chord));
                }
                _ => rejected.push(id.to_owned()),
            }
        }
        for (command, chord) in accepted {
            self.set(command, chord);
        }
        rejected
    }
    pub fn restore_global<'a>(
        &mut self,
        entries: impl Iterator<Item = (&'a str, &'a str)>,
    ) -> Vec<String> {
        let mut rejected = Vec::new();
        for (id, text) in entries {
            match (Command::parse(id), Chord::parse(text)) {
                (Some(command), Some(chord))
                    if Command::GLOBAL.contains(&command) && chord.unsafe_global().is_none() =>
                {
                    self.set_global(command, Some(chord));
                }
                _ => rejected.push(id.to_owned()),
            }
        }
        rejected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_are_valid_unique_and_stored_as_no_changes() {
        let shortcuts = Shortcuts::default();
        assert!(shortcuts.changes().is_empty());
        for command in Command::ALL {
            assert_eq!(Command::parse(command.id()), Some(*command));
            let text = command.default_text();
            if text.is_empty() {
                continue;
            }
            let chord = Chord::parse(text).expect(text);
            assert_eq!(chord.stored(), text);
            assert_eq!(chord.reserved(), None, "{text}");
            assert_eq!(
                shortcuts.command(&chord),
                Some(*command),
                "{text} is unique"
            );
        }
    }

    #[test]
    fn chords_parse_strictly_and_display_symbols() {
        assert_eq!(Chord::parse("Ctrl+Comma").unwrap().to_string(), "Ctrl+,");
        for bad in [
            "",
            "Ctrl+",
            "Ctrl+Ctrl+A",
            "Win+A",
            "a",
            "F25",
            "F01",
            "Escape",
            "Tab",
        ] {
            assert_eq!(Chord::parse(bad), None, "{bad}");
        }
        assert!(Chord::parse("Ctrl+C").unwrap().reserved().is_some());
        assert!(Chord::parse("Alt+F").unwrap().reserved().is_some());
        assert!(Chord::parse("K").unwrap().unsafe_global().is_some());
        assert!(Chord::parse("F").unwrap().unsafe_global().is_some());
        assert!(Chord::parse("F9").unwrap().unsafe_global().is_none());
    }

    #[test]
    fn assigning_a_used_chord_moves_it_and_changes_round_trip() {
        let mut shortcuts = Shortcuts::default();
        let space = Chord::parse("Space").unwrap();
        assert_eq!(
            shortcuts.set(Command::Mute, Some(space.clone())),
            Some(Command::PlayPause)
        );
        assert_eq!(shortcuts.chord(Command::PlayPause), None);
        // Swap two defaults: both must survive a save and restore.
        shortcuts.set(Command::PlayPause, Chord::parse("M"));
        let changes = shortcuts.changes();
        let mut restored = Shortcuts::default();
        let rejected = restored.restore(changes.iter().map(|(c, t)| (c.id(), t.as_str())));
        assert!(rejected.is_empty());
        assert_eq!(restored, shortcuts);
        let rejected = restored.restore([("nope", "K"), ("mute", "Ctrl+V")].into_iter());
        assert_eq!(rejected, ["nope", "mute"]);
        assert_eq!(restored, shortcuts);
    }

    #[test]
    fn global_shortcuts_are_limited_to_safe_chords_and_commands() {
        let mut shortcuts = Shortcuts::default();
        let rejected = shortcuts.restore_global(
            [
                ("play_pause", "Ctrl+Alt+P"),
                ("next", "N"),
                ("quit", "Ctrl+Alt+Q"),
            ]
            .into_iter(),
        );
        assert_eq!(rejected, ["next", "quit"]);
        assert_eq!(shortcuts.global_entries().len(), 1);
    }
}
