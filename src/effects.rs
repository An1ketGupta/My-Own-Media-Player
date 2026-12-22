//! Sound effects and the engine filter text they become. Pure data: no engine or widgets.
//! Filter text is built only from the fixed names and bounded numbers in this file.

use crate::i18n::tr;
use crate::tr;

/// Centre frequency of each equalizer band in hertz.
pub const BANDS: [u32; 10] = [31, 62, 125, 250, 500, 1000, 2000, 4000, 8000, 16000];
/// Largest boost or cut in decibels, for each band and the preamp.
pub const GAIN_LIMIT: f64 = 12.0;
pub const PITCH_LIMIT: i32 = 12;

/// (name, gains). Choosing one also lowers the preamp by its largest boost, so loud passages
/// do not distort.
pub const PRESETS: &[(&str, [f64; 10])] = &[
    ("Flat", [0.0; 10]),
    (
        "Bass boost",
        [7.0, 6.0, 5.0, 3.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0],
    ),
    (
        "Treble boost",
        [0.0, 0.0, 0.0, 0.0, 0.0, 1.0, 3.0, 5.0, 6.0, 7.0],
    ),
    (
        "Voice",
        [-6.0, -5.0, -3.0, 0.0, 2.0, 4.0, 5.0, 3.0, 0.0, -2.0],
    ),
    (
        "Classical",
        [3.0, 2.0, 1.0, 0.0, 0.0, 0.0, -1.0, 1.0, 2.0, 3.0],
    ),
    (
        "Dance",
        [6.0, 5.0, 2.0, 0.0, -1.0, -2.0, 0.0, 2.0, 3.0, 3.0],
    ),
    ("Jazz", [3.0, 2.0, 1.0, 2.0, -1.0, -1.0, 0.0, 1.0, 2.0, 3.0]),
    ("Pop", [-1.0, 0.0, 2.0, 3.0, 4.0, 3.0, 1.0, 0.0, -1.0, -1.0]),
    ("Rock", [5.0, 4.0, 2.0, 0.0, -1.0, -1.0, 1.0, 3.0, 4.0, 4.0]),
    (
        "Small speakers",
        [-8.0, -4.0, 3.0, 4.0, 2.0, 0.0, 1.0, 2.0, 3.0, 2.0],
    ),
];

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Equalizer {
    pub enabled: bool,
    pub preamp: f64,
    pub gains: [f64; 10],
}
impl Equalizer {
    /// Name of the preset with these gains.
    pub fn preset(&self) -> Option<&'static str> {
        PRESETS
            .iter()
            .find(|(_, gains)| *gains == self.gains)
            .map(|(name, _)| *name)
    }
    pub fn choose(&mut self, gains: [f64; 10]) {
        self.enabled = true;
        self.gains = gains;
        self.preamp = 0.0 - gains.iter().copied().fold(0.0, f64::max);
    }
}
/// Whole and half decibels within the limit; anything else becomes 0.
pub fn clamp_gain(gain: f64) -> f64 {
    if !gain.is_finite() {
        return 0.0;
    }
    (gain.clamp(-GAIN_LIMIT, GAIN_LIMIT) * 2.0).round() / 2.0 + 0.0
}

/// Fixed choices with a settings name and a label.
macro_rules! choices {
    ($(#[$doc:meta])* $type:ident { $($(#[$inner:meta])* $variant:ident $name:literal $label:literal,)* }) => {
        $(#[$doc])*
        #[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
        pub enum $type { $($(#[$inner])* $variant),* }
        impl $type {
            pub const ALL: &[Self] = &[$(Self::$variant),*];
            /// (settings name, value) pairs.
            pub const NAMES: &[(&'static str, Self)] = &[$(($name, Self::$variant)),*];
            pub fn name(self) -> &'static str { match self { $(Self::$variant => $name),* } }
            pub fn label(self) -> &'static str { match self { $(Self::$variant => $label),* } }
        }
    };
}
choices! {
    /// Makes loud sounds quieter compared with quiet ones.
    Compressor {
        #[default] Off "off" "Off",
        Light "light" "Light",
        Medium "medium" "Medium",
        Strong "strong" "Strong",
    }
}
choices! {
    Spatial {
        #[default] Off "off" "Off",
        /// Mixes a little of each side into the other, as with speakers in a room.
        Headphones "headphones" "Headphones",
        Wide "wide" "Wide stereo",
        Room "room" "Room echo",
    }
}
choices! {
    /// Formats sent to a receiver without decoding them here.
    Passthrough {
        #[default] Off "off" "Off",
        Basic "basic" "Dolby Digital and DTS",
        All "all" "All formats (HDMI)",
    }
}
choices! {
    StereoMode {
        #[default] Original "original" "Original",
        Swapped "swapped" "Swap left and right",
        Left "left" "Left channel only",
        Right "right" "Right channel only",
        Mono "mono" "Mono",
    }
}
impl Passthrough {
    pub fn engine(self) -> &'static str {
        match self {
            Self::Off => "",
            Self::Basic => "ac3,dts",
            Self::All => "ac3,eac3,dts,dts-hd,truehd",
        }
    }
    /// Whether a track with this engine codec name is sent on unchanged.
    fn passes(self, codec: &str) -> bool {
        self.engine().split(',').any(|name| name == codec)
    }
}

/// Saved, and used for every file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct SoundSettings {
    pub equalizer: Equalizer,
    /// Raise quiet passages and lower loud ones to a similar volume.
    pub normalize: bool,
    pub compressor: Compressor,
    pub spatial: Spatial,
    pub passthrough: Passthrough,
}
/// Belongs to the open file and returns to normal for the next one.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct FileSound {
    pub stereo: StereoMode,
    /// Pitch change in semitones.
    pub semitones: i32,
}

fn filters(sound: &SoundSettings, stereo: StereoMode) -> String {
    let mut parts: Vec<String> = Vec::new();
    // Files with one or many channels are mixed to stereo first, so "left" always exists.
    const STEREO: &str = "aformat=channel_layouts=stereo";
    let channels = match stereo {
        StereoMode::Original => None,
        StereoMode::Swapped => Some("c0=c1|c1=c0"),
        StereoMode::Left => Some("c0=c0|c1=c0"),
        StereoMode::Right => Some("c0=c1|c1=c1"),
        StereoMode::Mono => Some("c0=0.5*c0+0.5*c1|c1=0.5*c0+0.5*c1"),
    };
    if let Some(channels) = channels {
        parts.push(format!("{STEREO},pan=stereo|{channels}"));
    }
    let equalizer = &sound.equalizer;
    if equalizer.enabled {
        if equalizer.preamp != 0.0 {
            parts.push(format!("volume={:.1}dB", clamp_gain(equalizer.preamp)));
        }
        for (band, gain) in BANDS.iter().zip(equalizer.gains) {
            if gain != 0.0 {
                parts.push(format!(
                    "equalizer=f={band}:t=o:w=1:g={:.1}",
                    clamp_gain(gain)
                ));
            }
        }
    }
    let compressor = match sound.compressor {
        Compressor::Off => None,
        Compressor::Light => Some("threshold=0.125:ratio=3:makeup=1.5"),
        Compressor::Medium => Some("threshold=0.063:ratio=6:makeup=2.5"),
        Compressor::Strong => Some("threshold=0.031:ratio=12:makeup=4"),
    };
    if let Some(values) = compressor {
        parts.push(format!("acompressor={values}:attack=10:release=250"));
    }
    if sound.normalize {
        parts.push("dynaudnorm=f=250:g=11:p=0.9:m=8".into());
    }
    match sound.spatial {
        Spatial::Off => {}
        Spatial::Headphones => parts.push(format!("{STEREO},crossfeed=strength=0.6:range=0.7")),
        Spatial::Wide => parts.push(format!("{STEREO},extrastereo=m=1.8:c=0")),
        Spatial::Room => parts.push("aecho=0.8:0.7:23|37|53|71:0.3|0.25|0.2|0.15".into()),
    }
    if parts.is_empty() {
        return String::new();
    }
    // Several effects can add up to more than full volume.
    parts.push("alimiter=limit=0.97:level=disabled".into());
    format!("lavfi=[{}]", parts.join(","))
}

/// The engine values for what should be heard now. `codec` is the selected audio track's, when
/// known; `refused` says the device turned passthrough down.
pub fn engine_sound(
    sound: &SoundSettings,
    file: FileSound,
    speed: f64,
    codec: Option<&str>,
    refused: bool,
) -> [(&'static str, String); 3] {
    // Sound that is not decoded here cannot be changed here, so these choices win.
    let unchanged = file == FileSound::default() && (speed - 1.0).abs() < 0.001;
    let passthrough = if unchanged && !refused {
        sound.passthrough
    } else {
        Passthrough::Off
    };
    let encoded =
        passthrough != Passthrough::Off && codec.is_none_or(|codec| passthrough.passes(codec));
    let semitones = file.semitones.clamp(-PITCH_LIMIT, PITCH_LIMIT);
    [
        ("audio-spdif", passthrough.engine().to_owned()),
        (
            "af",
            if encoded {
                String::new()
            } else {
                filters(sound, file.stereo)
            },
        ),
        (
            "pitch",
            format!("{:.6}", 2_f64.powf(f64::from(semitones) / 12.0)),
        ),
    ]
}

pub fn pitch_label(semitones: i32) -> String {
    match semitones {
        0 => tr("Normal").into(),
        1 | -1 => tr!("{} semitone", format!("{semitones:+}")),
        _ => tr!("{} semitones", format!("{semitones:+}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn af(sound: &SoundSettings, file: FileSound, codec: Option<&str>) -> String {
        engine_sound(sound, file, 1.0, codec, false)[1].1.clone()
    }

    #[test]
    fn normal_sound_sends_no_filters() {
        let values = engine_sound(
            &SoundSettings::default(),
            FileSound::default(),
            1.0,
            None,
            false,
        );
        assert_eq!(
            values.map(|(_, value)| value),
            ["", "", "1.000000"].map(String::from)
        );
    }

    #[test]
    fn equalizer_sends_only_changed_bands_within_the_limit() {
        let mut sound = SoundSettings::default();
        sound.equalizer.gains[5] = 99.0;
        assert_eq!(af(&sound, FileSound::default(), None), "", "switched off");
        sound.equalizer.enabled = true;
        let text = af(&sound, FileSound::default(), None);
        assert_eq!(text.matches("equalizer=").count(), 1);
        assert!(text.contains("f=1000:t=o:w=1:g=12.0"), "{text}");
        assert_eq!(clamp_gain(f64::NAN), 0.0);
        assert_eq!(clamp_gain(-3.3), -3.5);
    }

    #[test]
    fn presets_are_unique_and_leave_room_for_their_boost() {
        for (name, gains) in PRESETS {
            let mut equalizer = Equalizer::default();
            equalizer.choose(*gains);
            assert_eq!(equalizer.preset(), Some(*name));
            assert!(gains.iter().all(|gain| clamp_gain(*gain) == *gain));
            assert!(gains.iter().all(|gain| gain + equalizer.preamp <= 0.0));
        }
    }

    #[test]
    fn passthrough_gives_way_to_changes_made_here() {
        let sound = SoundSettings {
            normalize: true,
            passthrough: Passthrough::Basic,
            ..SoundSettings::default()
        };
        let normal = FileSound::default();
        assert_eq!(af(&sound, normal, Some("ac3")), "", "sent on unchanged");
        assert_ne!(af(&sound, normal, Some("aac")), "", "decoded here");
        assert_ne!(af(&sound, normal, Some("eac3")), "", "not in this choice");
        let mono = FileSound {
            stereo: StereoMode::Mono,
            semitones: 0,
        };
        for values in [
            engine_sound(&sound, mono, 1.0, Some("ac3"), false),
            engine_sound(&sound, normal, 1.5, Some("ac3"), false),
            engine_sound(&sound, normal, 1.0, Some("ac3"), true),
        ] {
            assert_eq!(values[0].1, "");
            assert!(values[1].1.contains("dynaudnorm"));
        }
    }
}
