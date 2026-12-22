//! Versioned TOML preferences (docs/data-model.md). Values are validated per key; unknown keys
//! are ignored; an unsupported schema version is preserved and never overwritten. Writes go to
//! a sibling temporary file that atomically replaces the original, keeping a last-known-good
//! backup. Callers run this off the UI painting path (storage worker).
use crate::adjust::{SUBTITLE_COLORS, SUBTITLE_ENCODINGS, SubtitleStyle, Visual};
use crate::effects::{Compressor, Passthrough, SoundSettings, Spatial, clamp_gain};
use crate::i18n::Language;
use crate::interaction::{MAX_VOLUME, TransportSettings};
use crate::shortcuts::Shortcuts;
use crate::tracks::{SubtitleMode, TrackPreferences, parse_languages};
use std::io::Write;
use std::path::{Path, PathBuf};
use thiserror::Error;
use toml::{Table, Value};

pub const SCHEMA_VERSION: i64 = 1;
/// A larger preferences file is not ours to parse.
pub const MAX_BYTES: u64 = 256 * 1024;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Decoding {
    #[default]
    Auto,
    Software,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum LogLevel {
    Error,
    Warn,
    #[default]
    Info,
    Debug,
    Trace,
}
impl LogLevel {
    const NAMES: [(&'static str, Self); 5] = [
        ("error", Self::Error),
        ("warn", Self::Warn),
        ("info", Self::Info),
        ("debug", Self::Debug),
        ("trace", Self::Trace),
    ];
    pub fn as_str(self) -> &'static str {
        Self::NAMES
            .iter()
            .find(|(_, v)| *v == self)
            .map_or("info", |(n, _)| n)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Preferences {
    pub transport: TransportSettings,
    pub decoding: Decoding,
    pub tracks: TrackPreferences,
    pub history_enabled: bool,
    pub resume_video: bool,
    pub reduced_motion: bool,
    pub always_show_controls: bool,
    pub queue_visible: bool,
    pub log_level: LogLevel,
    pub shuffle: bool,
    /// Engine name of the output device; `auto` follows the Windows default.
    pub audio_device: String,
    pub subtitle_style: SubtitleStyle,
    /// Files opened from outside go to a window that is already open.
    pub single_window: bool,
    pub shortcuts: Shortcuts,
    /// Media keys and global shortcuts work while another app is in front.
    pub global_shortcuts: bool,
    /// Icon in the notification area that shows, hides and controls the window.
    pub tray_icon: bool,
    pub visual: Visual,
    /// `None` follows Windows.
    pub language: Option<Language>,
    pub sound: SoundSettings,
    pub online: OnlinePreferences,
}
/// Lookups that may run on their own, all off by default.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct OnlinePreferences {
    pub check_updates: bool,
    /// Seconds since 1970 of the last successful check; zero for never.
    pub last_update_check: i64,
    /// Look for missing cover art when an audio file opens.
    pub find_art: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            transport: TransportSettings::default(),
            decoding: Decoding::Auto,
            tracks: TrackPreferences::default(),
            history_enabled: true,
            resume_video: true,
            reduced_motion: false,
            always_show_controls: false,
            queue_visible: false,
            log_level: LogLevel::Info,
            shuffle: false,
            audio_device: "auto".into(),
            subtitle_style: SubtitleStyle::default(),
            single_window: true,
            shortcuts: Shortcuts::default(),
            global_shortcuts: false,
            tray_icon: false,
            visual: Visual::Off,
            language: None,
            online: OnlinePreferences::default(),
            sound: SoundSettings::default(),
        }
    }
}

#[derive(Debug, Error)]
pub enum PreferencesError {
    #[error("Your settings were saved by a newer version (schema {0}). They were left unchanged.")]
    FutureSchema(i64),
    #[error("Your settings file could not be read. Defaults are in use for this session.")]
    Invalid,
    #[error("Your settings could not be saved. Changes apply to this session only.")]
    Io(#[from] std::io::Error),
}
impl PreferencesError {
    pub fn category(&self) -> &'static str {
        match self {
            Self::FutureSchema(_) => "preferences_future_schema",
            Self::Invalid => "preferences_invalid",
            Self::Io(_) => "preferences_io",
        }
    }
}

/// Result of loading: the values to use plus the dotted keys that were invalid and replaced
/// by defaults (reported, not silently dropped).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Loaded {
    pub preferences: Preferences,
    pub rejected: Vec<String>,
    /// False when no file existed.
    pub existed: bool,
}

/// Parse text. Syntax errors and a missing/unsupported schema fail as a whole; individual bad
/// values fall back to their default and are listed in `rejected`.
pub fn parse(text: &str) -> Result<Loaded, PreferencesError> {
    let table: Table = text.parse().map_err(|_| PreferencesError::Invalid)?;
    match table.get("schema_version").and_then(Value::as_integer) {
        Some(SCHEMA_VERSION) => {}
        Some(version) if version > SCHEMA_VERSION => {
            return Err(PreferencesError::FutureSchema(version));
        }
        _ => return Err(PreferencesError::Invalid),
    }
    let mut out = Loaded {
        existed: true,
        ..Loaded::default()
    };
    let p = &mut out.preferences;
    let mut reader = Reader {
        table: &table,
        rejected: &mut out.rejected,
    };
    if let Some(v) = reader.float("playback", "volume", |v| (0.0..=MAX_VOLUME).contains(&v)) {
        p.transport.volume = v;
    }
    if let Some(v) = reader.boolean("playback", "muted") {
        p.transport.muted = v;
    }
    if let Some(v) = reader.float("playback", "speed", |v| (0.25..=4.0).contains(&v)) {
        p.transport.speed = v;
    }
    if let Some(v) = reader.choice(
        "playback",
        "hardware_decoding",
        &[("auto", Decoding::Auto), ("software", Decoding::Software)],
    ) {
        p.decoding = v;
    }
    if let Some(v) = reader.languages("playback", "preferred_audio_languages") {
        p.tracks.audio_languages = v;
    }
    if let Some(v) = reader.languages("playback", "preferred_subtitle_languages") {
        p.tracks.subtitle_languages = v;
    }
    if let Some(v) = reader.choice(
        "playback",
        "subtitle_mode",
        &[
            ("auto", SubtitleMode::Auto),
            ("off", SubtitleMode::Off),
            ("always", SubtitleMode::Always),
        ],
    ) {
        p.tracks.subtitle_mode = v;
    }
    if let Some(v) = reader.boolean("playback", "shuffle") {
        p.shuffle = v;
    }
    if let Some(v) = reader.value("playback", "audio_device", |v| {
        v.as_str()
            .filter(|name| {
                !name.is_empty() && name.len() <= 512 && !name.chars().any(char::is_control)
            })
            .map(str::to_owned)
    }) {
        p.audio_device = v;
    }
    if let Some(v) = reader.value("subtitles", "scale", |v| {
        SubtitleStyle::parse_scale(v.as_float()?)
    }) {
        p.subtitle_style.scale = v;
    }
    if let Some(v) = reader.value("subtitles", "font", |v| match v.as_str()? {
        "" => Some(None),
        name => SubtitleStyle::parse_font(name).map(|name| Some(name.to_owned())),
    }) {
        p.subtitle_style.font = v;
    }
    if let Some(v) = reader.value("subtitles", "color", |v| {
        let text = v.as_str()?;
        SUBTITLE_COLORS
            .iter()
            .find(|(name, ..)| *name == text)
            .map(|(name, ..)| *name)
    }) {
        p.subtitle_style.color = v;
    }
    if let Some(v) = reader.value("subtitles", "encoding", |v| {
        let text = v.as_str()?;
        SUBTITLE_ENCODINGS
            .iter()
            .find(|(name, _)| *name == text)
            .map(|(name, _)| *name)
    }) {
        p.subtitle_style.encoding = v;
    }
    let gain = |v: &Value| {
        let gain = v.as_float().or_else(|| v.as_integer().map(|i| i as f64))?;
        (clamp_gain(gain) == gain).then_some(gain)
    };
    if let Some(v) = reader.boolean("sound", "equalizer") {
        p.sound.equalizer.enabled = v;
    }
    if let Some(v) = reader.value("sound", "preamp", gain) {
        p.sound.equalizer.preamp = v;
    }
    if let Some(v) = reader.value("sound", "bands", |v| {
        let gains: Option<Vec<f64>> = v.as_array()?.iter().map(gain).collect();
        gains?.try_into().ok()
    }) {
        p.sound.equalizer.gains = v;
    }
    if let Some(v) = reader.boolean("sound", "even_volume") {
        p.sound.normalize = v;
    }
    if let Some(v) = reader.choice("sound", "compressor", Compressor::NAMES) {
        p.sound.compressor = v;
    }
    if let Some(v) = reader.choice("sound", "spatial", Spatial::NAMES) {
        p.sound.spatial = v;
    }
    if let Some(v) = reader.choice("sound", "passthrough", Passthrough::NAMES) {
        p.sound.passthrough = v;
    }
    if let Some(v) = reader.boolean("ui", "single_window") {
        p.single_window = v;
    }
    if let Some(v) = reader.boolean("ui", "global_shortcuts") {
        p.global_shortcuts = v;
    }
    if let Some(v) = reader.boolean("ui", "tray_icon") {
        p.tray_icon = v;
    }
    if let Some(v) = reader.choice(
        "playback",
        "visual",
        &Visual::ALL.map(|visual| (visual.as_str(), visual)),
    ) {
        p.visual = v;
    }
    if let Some(v) = reader.value("ui", "language", |v| match v.as_str()? {
        "system" => Some(None),
        code => Language::parse(code).map(Some),
    }) {
        p.language = v;
    }
    if let Some(v) = reader.boolean("online", "check_updates") {
        p.online.check_updates = v;
    }
    if let Some(v) = reader.boolean("online", "find_art") {
        p.online.find_art = v;
    }
    if let Some(v) = reader.value("online", "last_update_check", |v| {
        v.as_integer().filter(|seconds| *seconds >= 0)
    }) {
        p.online.last_update_check = v;
    }
    let entries = reader.texts("shortcuts");
    for id in p.shortcuts.restore(pairs(&entries)) {
        reader.rejected.push(format!("shortcuts.{id}"));
    }
    let entries = reader.texts("global_shortcuts");
    for id in p.shortcuts.restore_global(pairs(&entries)) {
        reader.rejected.push(format!("global_shortcuts.{id}"));
    }
    if let Some(v) = reader.boolean("history", "enabled") {
        p.history_enabled = v;
    }
    if let Some(v) = reader.boolean("history", "resume_video") {
        p.resume_video = v;
    }
    // Only the dark theme exists; the key is validated for forward compatibility.
    let _ = reader.choice("ui", "theme", &[("dark", ())]);
    if let Some(v) = reader.boolean("ui", "reduced_motion") {
        p.reduced_motion = v;
    }
    if let Some(v) = reader.boolean("ui", "always_show_controls") {
        p.always_show_controls = v;
    }
    if let Some(v) = reader.boolean("ui", "queue_visible") {
        p.queue_visible = v;
    }
    if let Some(v) = reader.choice("diagnostics", "level", &LogLevel::NAMES) {
        p.log_level = v;
    }
    Ok(out)
}

fn pairs(entries: &[(String, String)]) -> impl Iterator<Item = (&str, &str)> {
    entries
        .iter()
        .map(|(id, text)| (id.as_str(), text.as_str()))
}

struct Reader<'a> {
    table: &'a Table,
    rejected: &'a mut Vec<String>,
}
impl Reader<'_> {
    /// `None` when absent (default, not an error) or invalid (recorded).
    fn value<T>(
        &mut self,
        section: &str,
        key: &str,
        convert: impl FnOnce(&Value) -> Option<T>,
    ) -> Option<T> {
        let value = match self.table.get(section) {
            None => return None,
            Some(Value::Table(section)) => section.get(key)?,
            Some(_) => {
                if !self.rejected.iter().any(|r| r == section) {
                    self.rejected.push(section.to_string());
                }
                return None;
            }
        };
        let converted = convert(value);
        if converted.is_none() {
            self.rejected.push(format!("{section}.{key}"));
        }
        converted
    }
    /// Every text entry of a section; other values are recorded as rejected.
    fn texts(&mut self, section: &str) -> Vec<(String, String)> {
        let entries = match self.table.get(section) {
            None => return Vec::new(),
            Some(Value::Table(entries)) => entries,
            Some(_) => {
                self.rejected.push(section.to_string());
                return Vec::new();
            }
        };
        let mut out = Vec::new();
        for (id, value) in entries.iter().take(256) {
            match value.as_str() {
                Some(text) => out.push((id.clone(), text.to_owned())),
                None => self.rejected.push(format!("{section}.{id}")),
            }
        }
        out
    }
    fn boolean(&mut self, section: &str, key: &str) -> Option<bool> {
        self.value(section, key, Value::as_bool)
    }
    fn float(&mut self, section: &str, key: &str, valid: impl Fn(f64) -> bool) -> Option<f64> {
        self.value(section, key, |v| {
            v.as_float()
                .or_else(|| v.as_integer().map(|i| i as f64))
                .filter(|f| f.is_finite() && valid(*f))
        })
    }
    fn choice<T: Copy>(&mut self, section: &str, key: &str, names: &[(&str, T)]) -> Option<T> {
        self.value(section, key, |v| {
            let text = v.as_str()?;
            names.iter().find(|(n, _)| *n == text).map(|(_, t)| *t)
        })
    }
    fn languages(&mut self, section: &str, key: &str) -> Option<Vec<String>> {
        self.value(section, key, |v| {
            let items = v.as_array()?;
            let texts: Option<Vec<&str>> = items.iter().map(Value::as_str).collect();
            let joined = texts?.join(",");
            parse_languages(&joined).ok()
        })
    }
}

pub fn serialize(p: &Preferences) -> String {
    let langs = |list: &[String]| -> String {
        let quoted: Vec<String> = list.iter().map(|l| format!("\"{l}\"")).collect();
        format!("[{}]", quoted.join(", "))
    };
    let decoding = match p.decoding {
        Decoding::Auto => "auto",
        Decoding::Software => "software",
    };
    let mode = match p.tracks.subtitle_mode {
        SubtitleMode::Auto => "auto",
        SubtitleMode::Off => "off",
        SubtitleMode::Always => "always",
    };
    // Command names and chords contain only letters, digits, `_` and `+`.
    let shortcuts = |entries: Vec<(crate::shortcuts::Command, String)>| -> String {
        entries
            .iter()
            .map(|(command, chord)| format!("{} = \"{chord}\"\n", command.id()))
            .collect()
    };
    // Floats use Debug formatting so 70.0 stays a TOML float, never an integer.
    format!(
        "schema_version = {SCHEMA_VERSION}\n\n[playback]\nvolume = {:?}\nmuted = {}\nspeed = {:?}\n\
         hardware_decoding = \"{decoding}\"\npreferred_audio_languages = {}\n\
         preferred_subtitle_languages = {}\nsubtitle_mode = \"{mode}\"\n\
         shuffle = {}\naudio_device = {}\nvisual = \"{}\"\n\n\
         [subtitles]\nscale = {:?}\nfont = \"{}\"\ncolor = \"{}\"\nencoding = \"{}\"\n\n\
         [sound]\nequalizer = {}\npreamp = {:?}\nbands = {:?}\neven_volume = {}\n\
         compressor = \"{}\"\nspatial = \"{}\"\npassthrough = \"{}\"\n\n\
         [history]\nenabled = {}\nresume_video = {}\n\n\
         [ui]\ntheme = \"dark\"\nreduced_motion = {}\nalways_show_controls = {}\nqueue_visible = {}\n\
         single_window = {}\nglobal_shortcuts = {}\ntray_icon = {}\nlanguage = \"{}\"\n\n\
         [online]\ncheck_updates = {}\nlast_update_check = {}\nfind_art = {}\n\n\
         [shortcuts]\n{}\n[global_shortcuts]\n{}\n\
         [diagnostics]\nlevel = \"{}\"\n",
        p.transport.volume,
        p.transport.muted,
        p.transport.speed,
        langs(&p.tracks.audio_languages),
        langs(&p.tracks.subtitle_languages),
        p.shuffle,
        Value::String(p.audio_device.clone()),
        p.visual.as_str(),
        p.subtitle_style.scale,
        p.subtitle_style.font.as_deref().unwrap_or(""),
        p.subtitle_style.color,
        p.subtitle_style.encoding,
        p.sound.equalizer.enabled,
        p.sound.equalizer.preamp,
        p.sound.equalizer.gains,
        p.sound.normalize,
        p.sound.compressor.name(),
        p.sound.spatial.name(),
        p.sound.passthrough.name(),
        p.history_enabled,
        p.resume_video,
        p.reduced_motion,
        p.always_show_controls,
        p.queue_visible,
        p.single_window,
        p.global_shortcuts,
        p.tray_icon,
        p.language.map_or("system", Language::code),
        p.online.check_updates,
        p.online.last_update_check,
        p.online.find_art,
        shortcuts(p.shortcuts.changes()),
        shortcuts(p.shortcuts.global_entries()),
        p.log_level.as_str(),
    )
}

fn sibling(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(suffix);
    path.with_file_name(name)
}
pub fn backup_path(path: &Path) -> PathBuf {
    sibling(path, ".bak")
}

fn read_bounded(path: &Path) -> std::io::Result<Option<String>> {
    match std::fs::metadata(path) {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e),
        Ok(meta) if meta.len() > MAX_BYTES => return Ok(Some(String::new())),
        Ok(_) => {}
    }
    let bytes = std::fs::read(path)?;
    // Non-UTF-8 content becomes an empty document, which fails schema validation as Invalid.
    Ok(Some(String::from_utf8(bytes).unwrap_or_default()))
}

/// Load preferences. A missing file yields defaults with `existed: false`.
pub fn load(path: &Path) -> Result<Loaded, PreferencesError> {
    match read_bounded(path)? {
        None => Ok(Loaded::default()),
        Some(text) => parse(&text),
    }
}

/// Field-level merge: keys the session changed since `base` win; others come from `disk`, so
/// two processes changing different settings do not overwrite each other.
pub fn merge(base: &Preferences, current: &Preferences, disk: &Preferences) -> Preferences {
    fn pick<T: Clone + PartialEq>(base: &T, current: &T, disk: &T) -> T {
        if current != base { current } else { disk }.clone()
    }
    Preferences {
        transport: TransportSettings {
            volume: pick(
                &base.transport.volume,
                &current.transport.volume,
                &disk.transport.volume,
            ),
            muted: pick(
                &base.transport.muted,
                &current.transport.muted,
                &disk.transport.muted,
            ),
            speed: pick(
                &base.transport.speed,
                &current.transport.speed,
                &disk.transport.speed,
            ),
        },
        decoding: pick(&base.decoding, &current.decoding, &disk.decoding),
        tracks: TrackPreferences {
            audio_languages: pick(
                &base.tracks.audio_languages,
                &current.tracks.audio_languages,
                &disk.tracks.audio_languages,
            ),
            subtitle_languages: pick(
                &base.tracks.subtitle_languages,
                &current.tracks.subtitle_languages,
                &disk.tracks.subtitle_languages,
            ),
            subtitle_mode: pick(
                &base.tracks.subtitle_mode,
                &current.tracks.subtitle_mode,
                &disk.tracks.subtitle_mode,
            ),
        },
        history_enabled: pick(
            &base.history_enabled,
            &current.history_enabled,
            &disk.history_enabled,
        ),
        resume_video: pick(
            &base.resume_video,
            &current.resume_video,
            &disk.resume_video,
        ),
        reduced_motion: pick(
            &base.reduced_motion,
            &current.reduced_motion,
            &disk.reduced_motion,
        ),
        always_show_controls: pick(
            &base.always_show_controls,
            &current.always_show_controls,
            &disk.always_show_controls,
        ),
        queue_visible: pick(
            &base.queue_visible,
            &current.queue_visible,
            &disk.queue_visible,
        ),
        log_level: pick(&base.log_level, &current.log_level, &disk.log_level),
        shuffle: pick(&base.shuffle, &current.shuffle, &disk.shuffle),
        audio_device: pick(
            &base.audio_device,
            &current.audio_device,
            &disk.audio_device,
        ),
        subtitle_style: pick(
            &base.subtitle_style,
            &current.subtitle_style,
            &disk.subtitle_style,
        ),
        single_window: pick(
            &base.single_window,
            &current.single_window,
            &disk.single_window,
        ),
        shortcuts: pick(&base.shortcuts, &current.shortcuts, &disk.shortcuts),
        global_shortcuts: pick(
            &base.global_shortcuts,
            &current.global_shortcuts,
            &disk.global_shortcuts,
        ),
        tray_icon: pick(&base.tray_icon, &current.tray_icon, &disk.tray_icon),
        visual: pick(&base.visual, &current.visual, &disk.visual),
        language: pick(&base.language, &current.language, &disk.language),
        online: OnlinePreferences {
            check_updates: pick(
                &base.online.check_updates,
                &current.online.check_updates,
                &disk.online.check_updates,
            ),
            last_update_check: pick(
                &base.online.last_update_check,
                &current.online.last_update_check,
                &disk.online.last_update_check,
            ),
            find_art: pick(
                &base.online.find_art,
                &current.online.find_art,
                &disk.online.find_art,
            ),
        },
        sound: pick(&base.sound, &current.sound, &disk.sound),
    }
}

/// Save `current`, merging against the latest compatible file. Returns what was written,
/// which becomes the caller's new `base`.
///
/// - A newer-schema file is never overwritten (`FutureSchema`).
/// - A valid existing file is copied to the `.bak` last-known-good backup first.
/// - An unreadable existing file is kept as `.invalid-<ms>` before being replaced, so a broken
///   configuration is never silently lost.
pub fn save(
    path: &Path,
    base: &Preferences,
    current: &Preferences,
    now_ms: i64,
) -> Result<Preferences, PreferencesError> {
    let merged = match read_bounded(path)? {
        None => current.clone(),
        Some(text) => match parse(&text) {
            Ok(disk) => {
                std::fs::copy(path, backup_path(path))?;
                merge(base, current, &disk.preferences)
            }
            Err(PreferencesError::FutureSchema(version)) => {
                return Err(PreferencesError::FutureSchema(version));
            }
            Err(_) => {
                std::fs::copy(path, sibling(path, &format!(".invalid-{now_ms}")))?;
                current.clone()
            }
        },
    };
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let temp = sibling(path, &format!(".tmp-{}", std::process::id()));
    let written = (|| {
        let mut file = std::fs::File::create(&temp)?;
        file.write_all(serialize(&merged).as_bytes())?;
        file.sync_all()?;
        drop(file);
        // Same-directory rename replaces the destination atomically (MoveFileExW with
        // MOVEFILE_REPLACE_EXISTING on Windows).
        std::fs::rename(&temp, path)
    })();
    if let Err(error) = written {
        let _ = std::fs::remove_file(&temp);
        return Err(error.into());
    }
    Ok(merged)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "mediaplayer-prefs-{}-{name}-{}",
            std::process::id(),
            crate::storage::now_ms()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join("settings.toml")
    }

    #[test]
    fn defaults_round_trip_through_serialization() {
        let mut p = Preferences::default();
        assert_eq!(parse(&serialize(&p)).unwrap().preferences, p);
        p.transport = TransportSettings {
            volume: 35.5,
            muted: true,
            speed: 1.25,
        };
        p.decoding = Decoding::Software;
        p.tracks.audio_languages = vec!["ja".into(), "en".into()];
        p.tracks.subtitle_languages = vec!["en-us".into()];
        p.tracks.subtitle_mode = SubtitleMode::Always;
        p.history_enabled = false;
        p.queue_visible = true;
        p.log_level = LogLevel::Debug;
        p.shuffle = true;
        p.audio_device = "wasapi/{0.0-\"quoted\\}".into();
        p.subtitle_style = SubtitleStyle {
            scale: 1.25,
            font: Some("Georgia".into()),
            color: "yellow",
            encoding: "cp1251",
        };
        p.sound.equalizer.choose(crate::effects::PRESETS[1].1);
        p.sound.normalize = true;
        p.sound.compressor = Compressor::Medium;
        p.sound.spatial = Spatial::Room;
        p.sound.passthrough = Passthrough::Basic;
        p.single_window = false;
        p.global_shortcuts = true;
        p.tray_icon = true;
        p.visual = Visual::Waves;
        p.language = Some(Language::Hindi);
        p.online.check_updates = true;
        p.online.find_art = true;
        p.online.last_update_check = 1_790_000_000;
        use crate::shortcuts::{Chord, Command};
        p.shortcuts.set(Command::Mute, Chord::parse("Ctrl+M"));
        p.shortcuts.set(Command::Crop, None);
        p.shortcuts
            .set_global(Command::Next, Chord::parse("Ctrl+Alt+Right"));
        let loaded = parse(&serialize(&p)).unwrap();
        assert_eq!(loaded.preferences, p);
        assert!(loaded.rejected.is_empty());
    }

    #[test]
    fn invalid_values_fall_back_per_key_and_unknown_keys_are_ignored() {
        let text = "schema_version = 1\nfuture_key = 3\n[playback]\nvolume = 250.0\nspeed = nan\n\
                    muted = true\nhardware_decoding = \"vaapi --exec\"\n\
                    preferred_audio_languages = [\"en\", \"x;rm\"]\n[ui]\nreduced_motion = \"yes\"\n\
                    always_show_controls = true\n[history]\nunknown = 1\n\
                    [sound]\nbands = [1.0]\npreamp = 90.0\nspatial = \"x,exec\"\neven_volume = true\n";
        let loaded = parse(text).unwrap();
        let p = loaded.preferences;
        assert_eq!(p.transport.volume, 70.0);
        assert_eq!(p.transport.speed, 1.0);
        assert!(p.transport.muted);
        assert!(p.always_show_controls);
        assert_eq!(p.decoding, Decoding::Auto);
        assert!(p.tracks.audio_languages.is_empty());
        assert_eq!(
            loaded.rejected,
            vec![
                "playback.volume",
                "playback.speed",
                "playback.hardware_decoding",
                "playback.preferred_audio_languages",
                "sound.preamp",
                "sound.bands",
                "sound.spatial",
                "ui.reduced_motion"
            ]
        );
        assert!(matches!(
            parse("not = [toml"),
            Err(PreferencesError::Invalid)
        ));
        assert!(matches!(
            parse("[playback]\n"),
            Err(PreferencesError::Invalid)
        ));
        assert!(matches!(
            parse("schema_version = 2\n"),
            Err(PreferencesError::FutureSchema(2))
        ));
    }

    #[test]
    fn save_is_atomic_keeps_backup_and_never_overwrites_future_schema() {
        let path = dir("save");
        let loaded = load(&path).unwrap();
        assert!(!loaded.existed);
        let base = loaded.preferences;
        let mut changed = base.clone();
        changed.transport.volume = 40.0;
        let base = save(&path, &base, &changed, 1).unwrap();
        assert_eq!(load(&path).unwrap().preferences, changed);
        let mut again = base.clone();
        again.reduced_motion = true;
        save(&path, &base, &again, 2).unwrap();
        assert_eq!(
            load(&backup_path(&path))
                .unwrap()
                .preferences
                .transport
                .volume,
            40.0
        );
        let leftovers: Vec<_> = std::fs::read_dir(path.parent().unwrap())
            .unwrap()
            .filter_map(|e| e.ok())
            .filter(|e| e.file_name().to_string_lossy().contains(".tmp-"))
            .collect();
        assert!(leftovers.is_empty());

        std::fs::write(&path, "schema_version = 9\n").unwrap();
        assert!(matches!(
            save(&path, &base, &again, 3),
            Err(PreferencesError::FutureSchema(9))
        ));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "schema_version = 9\n"
        );
    }

    #[test]
    fn broken_file_is_kept_aside_before_replacement() {
        let path = dir("broken");
        std::fs::write(&path, "garbage [[[").unwrap();
        assert!(matches!(load(&path), Err(PreferencesError::Invalid)));
        let base = Preferences::default();
        let mut current = base.clone();
        current.queue_visible = true;
        save(&path, &base, &current, 77).unwrap();
        assert_eq!(
            std::fs::read_to_string(sibling(&path, ".invalid-77")).unwrap(),
            "garbage [[["
        );
        assert!(load(&path).unwrap().preferences.queue_visible);
    }

    #[test]
    fn merge_keeps_other_process_changes() {
        let path = dir("merge");
        let base = Preferences::default();
        save(&path, &base, &base, 1).unwrap();
        // Another window turns on reduced motion.
        let mut other = base.clone();
        other.reduced_motion = true;
        save(&path, &base, &other, 2).unwrap();
        // This window, still holding the old base, changes only the volume.
        let mut mine = base.clone();
        mine.transport.volume = 20.0;
        let written = save(&path, &base, &mine, 3).unwrap();
        assert!(written.reduced_motion, "other process change kept");
        assert_eq!(written.transport.volume, 20.0);
        assert_eq!(load(&path).unwrap().preferences, written);
    }
}
