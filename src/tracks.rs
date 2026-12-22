//! Engine-independent track, subtitle and sidecar policy for M3.
//!
//! Engine track IDs are opaque values observed from libmpv. They are never derived from list
//! position and never become preferences for unrelated files.
use crate::i18n::tr;
use crate::tr;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

/// Upper bound on observed tracks. Extreme metadata cannot grow the snapshot without limit.
pub const MAX_TRACKS: usize = 512;
/// Upper bound on directory entries inspected for sidecar discovery.
pub const SIDECAR_SCAN_LIMIT: usize = 200;
/// Upper bound on sidecars attached automatically for one item.
pub const MAX_SIDECARS: usize = 16;
pub const DELAY_LIMIT: f64 = 60.0;
pub const DELAY_STEP: f64 = 0.1;
pub const SUBTITLE_EXTENSIONS: [&str; 4] = ["srt", "ass", "ssa", "vtt"];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum TrackKind {
    Video,
    Audio,
    Subtitle,
}
impl TrackKind {
    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "video" => Some(Self::Video),
            "audio" => Some(Self::Audio),
            "sub" => Some(Self::Subtitle),
            _ => None,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrackInfo {
    pub title: Option<String>,
    pub language: Option<String>,
    pub codec: Option<String>,
    pub default: bool,
    pub forced: bool,
    pub external: bool,
    /// A still cover picture instead of a video.
    pub artwork: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Track {
    pub id: i64,
    pub kind: TrackKind,
    pub info: TrackInfo,
    pub selected: bool,
    /// Ordinal among tracks of the same kind, starting at 1, for fallback labels only.
    pub ordinal: usize,
}

impl Track {
    /// Combine name, language, codec and flags; never return an empty label.
    pub fn label(&self) -> String {
        let info = &self.info;
        let clean = |value: &Option<String>| {
            value
                .as_deref()
                .map(str::trim)
                .filter(|value| !value.is_empty())
                .map(|value| {
                    value
                        .chars()
                        .filter(|c| !c.is_control())
                        .collect::<String>()
                })
        };
        let mut label = clean(&info.title).unwrap_or_else(|| match self.kind {
            TrackKind::Video => tr!("Video {}", self.ordinal),
            TrackKind::Audio => tr!("Audio {}", self.ordinal),
            TrackKind::Subtitle => tr!("Subtitle {}", self.ordinal),
        });
        let mut details = Vec::new();
        if let Some(language) = clean(&info.language).filter(|value| value != "und") {
            details.push(language_name(&language));
        }
        if let Some(codec) = clean(&info.codec).and_then(|codec| codec_name(&codec)) {
            details.push(codec.to_owned());
        }
        if info.forced {
            details.push(tr("Forced").into());
        }
        if info.default {
            details.push(tr("Default").into());
        }
        if info.external {
            details.push(tr("External").into());
        }
        details.retain(|detail| !label.contains(detail.as_str()));
        if !details.is_empty() {
            label.push_str(" — ");
            label.push_str(&details.join(", "));
        }
        label
    }
}

/// Short human names for common codecs where the format matters to the viewer.
fn codec_name(codec: &str) -> Option<&'static str> {
    Some(match codec {
        "subrip" | "srt" => "SRT",
        "ass" | "ssa" => "ASS",
        "webvtt" => "WebVTT",
        "mov_text" => tr("Timed text"),
        "hdmv_pgs_subtitle" => tr("PGS image"),
        "dvd_subtitle" => tr("DVD image"),
        "dvb_subtitle" => tr("DVB image"),
        "aac" => "AAC",
        "ac3" => "AC-3",
        "eac3" => "E-AC-3",
        "dts" => "DTS",
        "truehd" => "TrueHD",
        "flac" => "FLAC",
        "mp3" => "MP3",
        "opus" => "Opus",
        "vorbis" => "Vorbis",
        codec if codec.starts_with("pcm_") => "PCM",
        _ => return None,
    })
}

/// Readable names for common ISO 639 codes; unknown codes are shown as supplied.
fn language_name(code: &str) -> String {
    let name = match code.to_ascii_lowercase().as_str() {
        "en" | "eng" => tr("English"),
        "ja" | "jpn" => tr("Japanese"),
        "fr" | "fre" | "fra" => tr("French"),
        "de" | "ger" | "deu" => tr("German"),
        "es" | "spa" => tr("Spanish"),
        "it" | "ita" => tr("Italian"),
        "pt" | "por" => tr("Portuguese"),
        "ru" | "rus" => tr("Russian"),
        "zh" | "chi" | "zho" => tr("Chinese"),
        "ko" | "kor" => tr("Korean"),
        "hi" | "hin" => tr("Hindi"),
        "ar" | "ara" => tr("Arabic"),
        "he" | "heb" => tr("Hebrew"),
        _ => return code.to_owned(),
    };
    name.to_owned()
}

/// Number tracks by kind in engine order and cap the list.
pub fn assign_ordinals(tracks: &mut Vec<Track>) {
    tracks.truncate(MAX_TRACKS);
    let mut counts = [0_usize; 3];
    for track in tracks {
        let index = track.kind as usize;
        counts[index] += 1;
        track.ordinal = counts[index];
    }
}

pub fn selected(tracks: &[Track], kind: TrackKind) -> Option<i64> {
    tracks
        .iter()
        .find(|track| track.kind == kind && track.selected)
        .map(|track| track.id)
}

pub fn contains(tracks: &[Track], kind: TrackKind, id: i64) -> bool {
    tracks
        .iter()
        .any(|track| track.kind == kind && track.id == id)
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum SubtitleMode {
    /// Honor preferred languages and the file's forced/default flags.
    #[default]
    Auto,
    Off,
    /// Select a subtitle whenever one is available.
    Always,
}

/// Session subtitle/audio preferences captured before each load.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct TrackPreferences {
    pub audio_languages: Vec<String>,
    pub subtitle_languages: Vec<String>,
    pub subtitle_mode: SubtitleMode,
}

/// Parse a comma/space separated language list. Only short ASCII codes pass, so values can
/// never inject list separators or option syntax into an engine property.
pub fn parse_languages(text: &str) -> Result<Vec<String>, String> {
    let mut result: Vec<String> = Vec::new();
    for item in text
        .split(|c: char| c == ',' || c.is_whitespace())
        .filter(|item| !item.is_empty())
    {
        let valid = (2..=8).contains(&item.len())
            && item.chars().all(|c| c.is_ascii_alphabetic() || c == '-')
            && item.chars().next().is_some_and(|c| c.is_ascii_alphabetic());
        if !valid {
            return Err(tr!(
                "Use language codes such as en, eng or pt-BR. “{}” is not recognized.",
                item.chars().take(16).collect::<String>()
            ));
        }
        let item = item.to_ascii_lowercase();
        if !result.contains(&item) {
            result.push(item);
        }
        if result.len() > 8 {
            return Err("List at most eight languages.".into());
        }
    }
    Ok(result)
}

/// Pick the subtitle for Always mode when the engine's own Auto choice selected none.
/// Preferred languages first, then forced/default flags, then the first subtitle.
pub fn always_choice(tracks: &[Track], languages: &[String]) -> Option<i64> {
    let subtitles: Vec<_> = tracks
        .iter()
        .filter(|track| track.kind == TrackKind::Subtitle)
        .collect();
    if subtitles.iter().any(|track| track.selected) {
        return None;
    }
    let matches = |track: &&&Track, language: &str| {
        track
            .info
            .language
            .as_deref()
            .is_some_and(|value| language_matches(value, language))
    };
    languages
        .iter()
        .find_map(|language| subtitles.iter().find(|track| matches(track, language)))
        .or_else(|| subtitles.iter().find(|track| track.info.forced))
        .or_else(|| subtitles.iter().find(|track| track.info.default))
        .or_else(|| subtitles.first())
        .map(|track| track.id)
}

/// Compare ISO 639-1/639-2 forms of common languages and region-qualified codes.
pub fn language_matches(track: &str, preferred: &str) -> bool {
    let base = |value: &str| {
        let value = value
            .split('-')
            .next()
            .unwrap_or(value)
            .to_ascii_lowercase();
        language_name(&value)
    };
    !track.is_empty() && !preferred.is_empty() && base(track) == base(preferred)
}

/// Round to the 0.1-second step and clamp to the supported range. Non-finite input resets.
pub fn clamp_delay(seconds: f64) -> f64 {
    if !seconds.is_finite() {
        return 0.0;
    }
    let tenths = (seconds / DELAY_STEP).round() * DELAY_STEP;
    let value = tenths.clamp(-DELAY_LIMIT, DELAY_LIMIT);
    // Normalize -0.0 so labels never show a negative zero.
    if value.abs() < DELAY_STEP / 2.0 {
        0.0
    } else {
        (value * 10.0).round() / 10.0
    }
}

pub fn delay_label(seconds: f64) -> String {
    let value = clamp_delay(seconds);
    if value == 0.0 {
        "0.0 s".into()
    } else {
        format!("{value:+.1} s")
    }
}

pub fn is_subtitle_path(path: &Path) -> bool {
    path.extension()
        .and_then(OsStr::to_str)
        .is_some_and(|extension| {
            SUBTITLE_EXTENSIONS
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// True when `candidate` is `<stem>.<ext>` or `<stem>.<language>[.<flag>].<ext>` beside media.
/// Comparison ignores ASCII case like Windows filenames; the original path is retained.
pub fn is_sidecar(media: &Path, candidate: &Path) -> bool {
    sidecar_language(media, candidate).is_some()
}

/// `None` when `candidate` is not a sidecar of `media`; otherwise its language suffix, if any.
pub fn sidecar_language(media: &Path, candidate: &Path) -> Option<Option<String>> {
    let stem = media.file_stem().and_then(OsStr::to_str)?;
    let name = candidate.file_name().and_then(OsStr::to_str)?;
    if media.file_name() == candidate.file_name() || !is_subtitle_path(candidate) {
        return None;
    }
    if !name.get(..stem.len())?.eq_ignore_ascii_case(stem) {
        return None;
    }
    let rest = name[stem.len()..].strip_prefix('.')?;
    let parts: Vec<_> = rest.split('.').collect();
    match parts.as_slice() {
        [_extension] => Some(None),
        [flag, _extension] if is_flag_suffix(flag) => Some(None),
        [language, _extension] if is_language_suffix(language) => Some(Some(language.to_string())),
        [language, flag, _extension] if is_language_suffix(language) && is_flag_suffix(flag) => {
            Some(Some(language.to_string()))
        }
        _ => None,
    }
}

/// Which discovered sidecar (by index) to select after load. Off selects none. A sidecar in a
/// preferred language wins; an engine-selected embedded subtitle in an earlier-preferred
/// language is kept; otherwise the first sidecar is shown, as external files usually are.
pub fn sidecar_choice(
    languages: &[Option<String>],
    observed: &[Track],
    preferences: &TrackPreferences,
) -> Option<usize> {
    if languages.is_empty() || preferences.subtitle_mode == SubtitleMode::Off {
        return None;
    }
    for wanted in &preferences.subtitle_languages {
        let matches =
            |language: Option<&str>| language.is_some_and(|l| language_matches(l, wanted));
        if let Some(index) = languages.iter().position(|l| matches(l.as_deref())) {
            return Some(index);
        }
        if observed.iter().any(|track| {
            track.kind == TrackKind::Subtitle
                && track.selected
                && matches(track.info.language.as_deref())
        }) {
            return None;
        }
    }
    Some(0)
}

fn is_language_suffix(value: &str) -> bool {
    let mut parts = value.split('-');
    let base = parts.next().unwrap_or_default();
    (2..=3).contains(&base.len())
        && base.chars().all(|c| c.is_ascii_alphabetic())
        && parts.all(|region| {
            (2..=4).contains(&region.len()) && region.chars().all(|c| c.is_ascii_alphanumeric())
        })
}

fn is_flag_suffix(value: &str) -> bool {
    ["forced", "sdh", "cc", "default"]
        .iter()
        .any(|flag| value.eq_ignore_ascii_case(flag))
}

#[derive(Debug, Default, PartialEq)]
pub struct Discovery {
    pub sidecars: Vec<PathBuf>,
    /// The directory had more entries than the scan bound; explicit selection is offered.
    pub truncated: bool,
}

/// Filter an already bounded directory listing. Plain sidecars sort before language variants.
pub fn discover(media: &Path, entries: impl IntoIterator<Item = PathBuf>) -> Discovery {
    let mut discovery = Discovery::default();
    for (index, path) in entries.into_iter().enumerate() {
        if index >= SIDECAR_SCAN_LIMIT {
            discovery.truncated = true;
            break;
        }
        if path.parent() == media.parent() && is_sidecar(media, &path) {
            discovery.sidecars.push(path);
        }
    }
    discovery.sidecars.sort_by(|a, b| {
        let key = |path: &PathBuf| {
            // Plain `<stem>.<ext>` first, then language/flag variants by display name.
            path.file_name().map(|name| {
                let name = name.to_string_lossy().to_lowercase();
                (name.matches('.').count(), name)
            })
        };
        key(a).cmp(&key(b))
    });
    discovery.sidecars.truncate(MAX_SIDECARS);
    discovery
}

#[cfg(test)]
mod tests {
    use super::*;

    fn track(id: i64, kind: TrackKind, info: TrackInfo, selected: bool) -> Track {
        Track {
            id,
            kind,
            info,
            selected,
            ordinal: 0,
        }
    }

    #[test]
    fn labels_use_metadata_and_fallbacks_without_list_position_ids() {
        let mut tracks = vec![
            track(7, TrackKind::Audio, TrackInfo::default(), true),
            track(
                3,
                TrackKind::Audio,
                TrackInfo {
                    title: Some("Commentary".into()),
                    language: Some("jpn".into()),
                    codec: Some("aac".into()),
                    default: true,
                    ..Default::default()
                },
                false,
            ),
            track(
                2,
                TrackKind::Subtitle,
                TrackInfo {
                    language: Some("eng".into()),
                    codec: Some("hdmv_pgs_subtitle".into()),
                    forced: true,
                    ..Default::default()
                },
                false,
            ),
            track(
                9,
                TrackKind::Subtitle,
                TrackInfo {
                    title: Some("  \n".into()),
                    language: Some("und".into()),
                    codec: Some("weird".into()),
                    external: true,
                    ..Default::default()
                },
                false,
            ),
        ];
        assign_ordinals(&mut tracks);
        assert_eq!(tracks[0].label(), "Audio 1");
        assert_eq!(tracks[1].label(), "Commentary — Japanese, AAC, Default");
        assert_eq!(tracks[2].label(), "Subtitle 1 — English, PGS image, Forced");
        assert_eq!(tracks[3].label(), "Subtitle 2 — External");
        assert_eq!(selected(&tracks, TrackKind::Audio), Some(7));
        assert_eq!(selected(&tracks, TrackKind::Subtitle), None);
        assert!(contains(&tracks, TrackKind::Subtitle, 9));
        assert!(!contains(&tracks, TrackKind::Audio, 9));
    }

    #[test]
    fn track_list_is_bounded() {
        let mut tracks: Vec<_> = (0..MAX_TRACKS as i64 + 50)
            .map(|id| track(id, TrackKind::Subtitle, TrackInfo::default(), false))
            .collect();
        assign_ordinals(&mut tracks);
        assert_eq!(tracks.len(), MAX_TRACKS);
        assert_eq!(
            tracks.last().unwrap().label(),
            format!("Subtitle {MAX_TRACKS}")
        );
    }

    #[test]
    fn delay_is_stepped_clamped_and_resets_invalid_values() {
        assert_eq!(clamp_delay(0.1 + 0.2), 0.3);
        assert_eq!(clamp_delay(-0.04), 0.0);
        assert_eq!(clamp_delay(75.0), 60.0);
        assert_eq!(clamp_delay(-60.05), -60.0);
        assert_eq!(clamp_delay(f64::NAN), 0.0);
        assert_eq!(clamp_delay(f64::NEG_INFINITY), 0.0);
        let mut value = 0.0;
        for _ in 0..7 {
            value = clamp_delay(value + DELAY_STEP);
        }
        assert_eq!(value, 0.7);
        assert_eq!(delay_label(-0.0), "0.0 s");
        assert_eq!(delay_label(1.25), "+1.3 s");
        assert_eq!(delay_label(-2.0), "-2.0 s");
    }

    #[test]
    fn languages_are_validated_and_cannot_inject_option_syntax() {
        assert_eq!(
            parse_languages("en, JPN  pt-BR,en").unwrap(),
            vec!["en", "jpn", "pt-br"]
        );
        assert!(parse_languages("").unwrap().is_empty());
        for bad in ["e", "en;rm", "en=yes", "x1", "-en", "toolonglanguage"] {
            assert!(parse_languages(bad).is_err(), "{bad}");
        }
        assert!(parse_languages("aa ab ac ad ae af ag ah ai").is_err());
        assert!(language_matches("eng", "en"));
        assert!(language_matches("pt-BR", "por"));
        assert!(!language_matches("", "en"));
        assert!(!language_matches("jpn", "en"));
    }

    #[test]
    fn always_mode_prefers_language_then_flags_and_respects_existing_selection() {
        let info = |language: &str, forced: bool, default: bool| TrackInfo {
            language: Some(language.into()),
            forced,
            default,
            ..Default::default()
        };
        let mut tracks = vec![
            track(4, TrackKind::Audio, info("jpn", false, true), true),
            track(5, TrackKind::Subtitle, info("fre", false, false), false),
            track(6, TrackKind::Subtitle, info("ger", false, true), false),
            track(8, TrackKind::Subtitle, info("eng", false, false), false),
        ];
        assert_eq!(always_choice(&tracks, &["en".into()]), Some(8));
        assert_eq!(always_choice(&tracks, &["ko".into()]), Some(6));
        tracks[2].info.default = false;
        assert_eq!(always_choice(&tracks, &[]), Some(5));
        tracks[1].selected = true;
        assert_eq!(always_choice(&tracks, &["en".into()]), None);
        assert_eq!(always_choice(&tracks[..1], &[]), None);
    }

    #[test]
    fn sidecar_choice_follows_mode_languages_and_embedded_preference() {
        let langs = vec![None, Some("fr".to_string()), Some("eng".to_string())];
        let mut preferences = TrackPreferences::default();
        assert_eq!(sidecar_choice(&langs, &[], &preferences), Some(0));
        assert_eq!(sidecar_choice(&[], &[], &preferences), None);
        preferences.subtitle_languages = vec!["en".into(), "fr".into()];
        assert_eq!(sidecar_choice(&langs, &[], &preferences), Some(2));
        let embedded = vec![track(
            3,
            TrackKind::Subtitle,
            TrackInfo {
                language: Some("eng".into()),
                ..Default::default()
            },
            true,
        )];
        assert_eq!(sidecar_choice(&langs[..2], &embedded, &preferences), None);
        preferences.subtitle_languages = vec!["de".into()];
        assert_eq!(sidecar_choice(&langs, &embedded, &preferences), Some(0));
        preferences.subtitle_mode = SubtitleMode::Off;
        assert_eq!(sidecar_choice(&langs, &embedded, &preferences), None);
    }

    #[test]
    fn sidecars_match_basename_language_and_flags_only() {
        let media = Path::new("C:/Films/Movie Night.mkv");
        let yes = [
            "Movie Night.srt",
            "movie night.EN.ass",
            "Movie Night.pt-BR.vtt",
            "Movie Night.eng.forced.srt",
            "Movie Night.sdh.ssa",
        ];
        let no = [
            "Movie Night.mkv",
            "Movie Night 2.srt",
            "Movie Night.txt",
            "Movie Nightly.srt",
            "Movie Night.english subtitles.srt",
            "Movie Night.en.extra.forced.srt",
            "Movie.srt",
        ];
        for name in yes {
            assert!(
                is_sidecar(media, &Path::new("C:/Films").join(name)),
                "{name}"
            );
        }
        for name in no {
            assert!(
                !is_sidecar(media, &Path::new("C:/Films").join(name)),
                "{name}"
            );
        }
        let language = |name: &str| sidecar_language(media, &Path::new("C:/Films").join(name));
        assert_eq!(language("Movie Night.srt"), Some(None));
        assert_eq!(language("Movie Night.sdh.srt"), Some(None));
        assert_eq!(
            language("Movie Night.pt-BR.vtt"),
            Some(Some("pt-BR".into()))
        );
        assert_eq!(
            language("Movie Night.eng.forced.srt"),
            Some(Some("eng".into()))
        );
        assert_eq!(language("Movie Night 2.srt"), None);
        assert!(is_subtitle_path(Path::new("a.VTT")));
        assert!(!is_subtitle_path(Path::new("a.sub")));
    }

    #[test]
    fn discovery_is_bounded_sorted_and_same_directory() {
        let media = Path::new("D:/Media/clip.mp4");
        let mut entries: Vec<PathBuf> = vec![
            "D:/Media/clip.fr.srt".into(),
            "D:/Media/Clip.srt".into(),
            "D:/Other/clip.srt".into(),
            "D:/Media/notes.srt".into(),
        ];
        let found = discover(media, entries.clone());
        assert_eq!(
            found.sidecars,
            vec![
                PathBuf::from("D:/Media/Clip.srt"),
                "D:/Media/clip.fr.srt".into()
            ]
        );
        assert!(!found.truncated);
        entries.extend((0..SIDECAR_SCAN_LIMIT).map(|n| PathBuf::from(format!("D:/Media/{n}.jpg"))));
        let found = discover(media, entries);
        assert!(found.truncated);
        assert_eq!(found.sidecars.len(), 2);
        let many = (0..40).map(|n| PathBuf::from(format!("D:/Media/clip.e{n:02}.srt")));
        let found = discover(media, many);
        assert!(found.sidecars.is_empty(), "e00 is not a language code");
        let many = (0..40)
            .map(|n| PathBuf::from(format!("D:/Media/clip.l{}.srt", (b'a' + n % 26) as char)));
        assert_eq!(discover(media, many).sidecars.len(), MAX_SIDECARS);
    }

    #[cfg(windows)]
    #[test]
    fn non_unicode_names_are_ignored_without_lossy_matching() {
        use std::os::windows::ffi::OsStringExt;
        let mut units: Vec<u16> = "clip.".encode_utf16().collect();
        units.push(0xd800);
        units.extend("srt".encode_utf16());
        let odd = PathBuf::from("D:/Media").join(std::ffi::OsString::from_wide(&units));
        assert!(!is_sidecar(Path::new("D:/Media/clip.mp4"), &odd));
    }
}
