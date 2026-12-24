//! Picture, sound and subtitle adjustments, independent of the engine and widgets.

/// A displayed width:height ratio.
pub type Ratio = (u32, u32);
/// Choices for both aspect ratio and crop.
pub const RATIOS: &[Ratio] = &[
    (16, 9),
    (4, 3),
    (1, 1),
    (16, 10),
    (185, 100),
    (221, 100),
    (235, 100),
    (239, 100),
    (5, 4),
];
pub const ZOOMS: &[f64] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
pub const AUDIO_DELAY_LIMIT: f64 = 60.0;
pub const AUDIO_DELAY_STEP: f64 = 0.05;

/// Adjustments to the current video. They return to normal when another file opens.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Picture {
    /// `None` keeps the file's own shape.
    pub aspect: Option<Ratio>,
    pub crop: Option<Ratio>,
    pub zoom: f64,
    /// Clockwise quarter turns, 0 to 3, on top of the file's own rotation.
    pub turns: u8,
    /// Mirror left to right, and top to bottom, as seen on screen.
    pub flip_horizontal: bool,
    pub flip_vertical: bool,
    pub colors: Colors,
    /// Index into `STRENGTHS`; 0 is off.
    pub sharpen: u8,
    pub denoise: u8,
    pub smooth_bands: bool,
    pub deinterlace: Deinterlace,
}
impl Default for Picture {
    fn default() -> Self {
        Self {
            aspect: None,
            crop: None,
            zoom: 1.0,
            turns: 0,
            flip_horizontal: false,
            flip_vertical: false,
            colors: Colors::default(),
            sharpen: 0,
            denoise: 0,
            smooth_bands: false,
            deinterlace: Deinterlace::Auto,
        }
    }
}

/// Labels of the sharpening and noise reduction levels.
pub const STRENGTHS: &[&str] = &["Off", "Low", "Medium", "High"];
const SHARPEN: [&str; 4] = ["0", "0.5", "1", "2"];
/// Averages each pixel with nearby frames where the picture stands still.
const DENOISE: [&str; 4] = [
    "",
    "atadenoise=0a=0.05:0b=0.1:1a=0.05:1b=0.1:2a=0.05:2b=0.1:s=5",
    "atadenoise=0a=0.1:0b=0.2:1a=0.1:1b=0.2:2a=0.1:2b=0.2:s=9",
    "atadenoise=0a=0.2:0b=0.4:1a=0.2:1b=0.4:2a=0.2:2b=0.4:s=9",
];

/// Each value runs from -100 to 100; 0 is the file's own look.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Colors {
    pub brightness: i32,
    pub contrast: i32,
    pub saturation: i32,
    pub hue: i32,
    pub gamma: i32,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Deinterlace {
    /// Only frames the file marks as interlaced.
    #[default]
    Auto,
    On,
    Off,
}
impl Deinterlace {
    pub const ALL: [Self; 3] = [Self::Auto, Self::On, Self::Off];
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "Automatic",
            Self::On => "On",
            Self::Off => "Off",
        }
    }
    pub fn next(self) -> Self {
        match self {
            Self::Auto => Self::On,
            Self::On => Self::Off,
            Self::Off => Self::Auto,
        }
    }
}

/// What the engine decoded, needed to turn picture choices into engine values.
#[derive(Clone, Copy, Debug)]
pub struct Decoded {
    pub width: u32,
    pub height: u32,
    /// With the rows and columns that the decoder adds and nobody sees.
    pub whole: (u32, u32),
    /// Where the picture starts in the whole.
    pub origin: (u32, u32),
    pub pixel_aspect: f64,
    /// The file's own clockwise rotation in degrees.
    pub rotation: u32,
}

impl Picture {
    /// Engine properties for this picture, in the order they should be set.
    pub fn engine(&self, video: Decoded) -> Vec<(&'static str, String)> {
        // Shapes are chosen as seen on screen, but the engine applies them before rotating.
        let sideways = (video.rotation / 90 + u32::from(self.turns)) % 2 == 1;
        let seen = |ratio: Ratio| {
            if sideways { (ratio.1, ratio.0) } else { ratio }
        };
        let aspect = self.aspect.map(seen);
        // A forced aspect ratio changes the shape of each pixel.
        let pixel_aspect = aspect.map_or(video.pixel_aspect, |(w, h)| {
            f64::from(w) * f64::from(video.height) / (f64::from(h) * f64::from(video.width))
        });
        let crop = self
            .crop
            .and_then(|ratio| crop_rectangle(video.width, video.height, pixel_aspect, seen(ratio)))
            .map_or(String::new(), |(w, h, x, y)| {
                format!("{w}x{h}+{}+{}", x + video.origin.0, y + video.origin.1)
            });
        let (mirror, upside_down) = if sideways {
            (self.flip_vertical, self.flip_horizontal)
        } else {
            (self.flip_horizontal, self.flip_vertical)
        };
        let filters: Vec<&str> = [
            DENOISE[usize::from(self.denoise.min(3))],
            if mirror { "hflip" } else { "" },
            if upside_down { "vflip" } else { "" },
        ]
        .into_iter()
        .filter(|filter| !filter.is_empty())
        .collect();
        let filters = if filters.is_empty() {
            String::new()
        } else {
            format!("lavfi=[{}]", filters.join(","))
        };
        let color = |value: i32| value.clamp(-100, 100).to_string();
        vec![
            (
                "video-aspect-override",
                match aspect {
                    None => "no".to_owned(),
                    // The engine gives the shape to all that the decoder made.
                    Some((w, h)) if video.whole != (video.width, video.height) => format!(
                        "{:.6}",
                        f64::from(w) * f64::from(video.whole.0) * f64::from(video.height)
                            / (f64::from(h) * f64::from(video.whole.1) * f64::from(video.width))
                    ),
                    Some((w, h)) => format!("{w}:{h}"),
                },
            ),
            ("video-crop", crop),
            ("video-zoom", format!("{:.4}", self.zoom.log2())),
            ("vf", filters),
            ("video-rotate", (u32::from(self.turns % 4) * 90).to_string()),
            ("brightness", color(self.colors.brightness)),
            ("contrast", color(self.colors.contrast)),
            ("saturation", color(self.colors.saturation)),
            ("hue", color(self.colors.hue)),
            ("gamma", color(self.colors.gamma)),
            (
                "sharpen",
                SHARPEN[usize::from(self.sharpen.min(3))].to_owned(),
            ),
            (
                "deband",
                if self.smooth_bands { "yes" } else { "no" }.to_owned(),
            ),
            (
                "deinterlace",
                match self.deinterlace {
                    Deinterlace::Auto => "auto",
                    Deinterlace::On => "yes",
                    Deinterlace::Off => "no",
                }
                .to_owned(),
            ),
        ]
    }
}

pub fn ratio_label(ratio: Option<Ratio>) -> String {
    match ratio {
        None => crate::i18n::tr("Default").into(),
        Some((w, 100)) => format!("{:.2}:1", f64::from(w) / 100.0),
        Some((w, h)) => format!("{w}:{h}"),
    }
}

/// Default, then each ratio, then Default again.
pub fn next_ratio(current: Option<Ratio>) -> Option<Ratio> {
    match current {
        None => RATIOS.first().copied(),
        Some(ratio) => RATIOS
            .iter()
            .position(|r| *r == ratio)
            .and_then(|index| RATIOS.get(index + 1))
            .copied(),
    }
}
pub fn next_zoom(current: f64) -> f64 {
    let index = ZOOMS.iter().position(|z| (z - current).abs() < 0.001);
    index.map_or(1.0, |index| ZOOMS[(index + 1) % ZOOMS.len()])
}

/// Centered pixel rectangle (width, height, x, y) that shows `ratio` of a `width`×`height`
/// video whose pixels are `pixel_aspect` wide. `None` when nothing needs cutting.
pub fn crop_rectangle(
    width: u32,
    height: u32,
    pixel_aspect: f64,
    ratio: Ratio,
) -> Option<(u32, u32, u32, u32)> {
    if width < 2 || height < 2 || ratio.0 == 0 || ratio.1 == 0 {
        return None;
    }
    let pixel_aspect = if pixel_aspect.is_finite() && pixel_aspect > 0.0 {
        pixel_aspect
    } else {
        1.0
    };
    let target = f64::from(ratio.0) / f64::from(ratio.1) / pixel_aspect;
    let (w, h) = (f64::from(width), f64::from(height));
    let (cut_w, cut_h) = if w / h > target {
        (h * target, h)
    } else {
        (w, w / target)
    };
    // Even sizes and offsets keep chroma aligned.
    let even = |value: f64, limit: u32| ((value / 2.0).round() as u32 * 2).clamp(2, limit);
    let (cut_w, cut_h) = (even(cut_w, width), even(cut_h, height));
    if width - cut_w < 2 && height - cut_h < 2 {
        return None;
    }
    let offset = |full: u32, cut: u32| (full - cut) / 4 * 2;
    Some((cut_w, cut_h, offset(width, cut_w), offset(height, cut_h)))
}

pub fn clamp_audio_delay(seconds: f64) -> f64 {
    if !seconds.is_finite() {
        return 0.0;
    }
    let stepped = (seconds.clamp(-AUDIO_DELAY_LIMIT, AUDIO_DELAY_LIMIT) * 100.0).round() / 100.0;
    if stepped == 0.0 { 0.0 } else { stepped }
}
pub fn audio_delay_label(seconds: f64) -> String {
    let seconds = clamp_audio_delay(seconds);
    if seconds == 0.0 {
        "0 s".into()
    } else {
        format!("{seconds:+.2} s")
    }
}

/// Moving picture drawn from the sound of files without video.
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub enum Visual {
    #[default]
    Off,
    Bars,
    Waves,
    Scope,
}
impl Visual {
    pub const ALL: [Self; 4] = [Self::Off, Self::Bars, Self::Waves, Self::Scope];
    /// Name in the settings file.
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Off => "off",
            Self::Bars => "bars",
            Self::Waves => "waves",
            Self::Scope => "scope",
        }
    }
    pub fn label(self) -> &'static str {
        match self {
            Self::Off => "Off",
            Self::Bars => "Bars",
            Self::Waves => "Waves",
            Self::Scope => "Stereo scope",
        }
    }
    pub fn next(self) -> Self {
        let index = Self::ALL.iter().position(|v| *v == self).unwrap_or(0);
        Self::ALL[(index + 1) % Self::ALL.len()]
    }
    /// Engine filter graph that plays audio track `id` and draws it. `Off` only plays it, which
    /// replaces a running graph without interrupting the sound.
    pub fn graph(self, id: i64) -> String {
        let draw = match self {
            Self::Off => return format!("[aid{id}]anull[ao]"),
            Self::Bars => {
                "showfreqs=s=1280x720:rate=30:mode=bar:ascale=sqrt:fscale=log:win_size=2048:averaging=3:colors=0xFF8FA9|0xFF8FA9"
            }
            Self::Waves => {
                "showwaves=s=1280x720:r=30:mode=cline:draw=full:scale=sqrt:colors=0xFF8FA9|0xFF8FA9"
            }
            // The scope adds up where lines cross, which turns any color white, so it draws in gray
            // and is colored afterwards.
            Self::Scope => {
                "avectorscope=s=720x720:r=30:zoom=1.5:draw=line:rc=255:gc=255:bc=255:rf=10:gf=10:bf=10,lutrgb=g=val*143/255:b=val*169/255"
            }
        };
        format!("[aid{id}]asplit[ao][sound];[sound]{draw},format=yuv420p[vo]")
    }
}

/// Loop between two points of the current file.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct LoopPoints {
    pub start: Option<f64>,
    pub end: Option<f64>,
}
impl LoopPoints {
    /// The one-key cycle: set the start, then the end, then clear. An end at or before the
    /// start moves the start instead.
    pub fn advance(self, position: f64) -> Self {
        match self {
            Self {
                start: Some(start),
                end: None,
            } if position > start + 0.1 => Self {
                start: Some(start),
                end: Some(position),
            },
            Self { end: Some(_), .. } => Self::default(),
            _ => Self {
                start: Some(position),
                end: None,
            },
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: Option<String>,
    pub start: f64,
}
/// Index of the chapter playing at `position`.
pub fn current_chapter(chapters: &[Chapter], position: f64) -> Option<usize> {
    // A seek can land a few milliseconds before the requested start.
    chapters
        .iter()
        .rposition(|chapter| chapter.start <= position + 0.05)
}
/// Start of the neighboring chapter. Going back returns to the current chapter's start first
/// when more than three seconds into it.
pub fn chapter_target(chapters: &[Chapter], position: f64, forward: bool) -> Option<f64> {
    let current = current_chapter(chapters, position);
    let index = if forward {
        current.map_or(0, |index| index + 1)
    } else {
        let index = current?;
        if position - chapters[index].start > 3.0 {
            index
        } else {
            index.checked_sub(1)?
        }
    };
    chapters.get(index).map(|chapter| chapter.start)
}

pub const SUBTITLE_SCALES: &[f64] = &[0.5, 0.75, 1.0, 1.25, 1.5, 2.0];
pub const SUBTITLE_FONTS: &[&str] = &[
    "Arial",
    "Calibri",
    "Georgia",
    "Segoe UI",
    "Tahoma",
    "Times New Roman",
    "Trebuchet MS",
    "Verdana",
];
/// (setting, label, engine color)
pub const SUBTITLE_COLORS: &[(&str, &str, &str)] = &[
    ("white", "White", "#FFFFFFFF"),
    ("yellow", "Yellow", "#FFFFFF00"),
    ("cyan", "Cyan", "#FF00FFFF"),
    ("green", "Green", "#FF00FF00"),
    ("gray", "Gray", "#FFC0C0C0"),
];
/// (setting and engine name, label). Files that are valid UTF-8 are always read as UTF-8.
pub const SUBTITLE_ENCODINGS: &[(&str, &str)] = &[
    ("auto", "Detect automatically"),
    ("utf-8", "Unicode (UTF-8)"),
    ("cp1252", "Western European (Windows-1252)"),
    ("cp1250", "Central European (Windows-1250)"),
    ("cp1251", "Cyrillic (Windows-1251)"),
    ("cp1253", "Greek (Windows-1253)"),
    ("cp1254", "Turkish (Windows-1254)"),
    ("cp1255", "Hebrew (Windows-1255)"),
    ("cp1256", "Arabic (Windows-1256)"),
    ("cp1258", "Vietnamese (Windows-1258)"),
    ("cp874", "Thai (Windows-874)"),
    ("gb18030", "Chinese, simplified (GB18030)"),
    ("big5", "Chinese, traditional (Big5)"),
    ("shift_jis", "Japanese (Shift JIS)"),
    ("euc-kr", "Korean (EUC-KR)"),
];

/// How text subtitles look. Saved, and used for every file.
#[derive(Clone, Debug, PartialEq)]
pub struct SubtitleStyle {
    pub scale: f64,
    /// `None` uses the engine's default sans-serif font.
    pub font: Option<String>,
    pub color: &'static str,
    pub encoding: &'static str,
}
impl Default for SubtitleStyle {
    fn default() -> Self {
        Self {
            scale: 1.0,
            font: None,
            color: "white",
            encoding: "auto",
        }
    }
}
impl SubtitleStyle {
    pub fn engine_color(&self) -> &'static str {
        SUBTITLE_COLORS
            .iter()
            .find(|(name, ..)| *name == self.color)
            .map_or("#FFFFFFFF", |(_, _, color)| color)
    }
    pub fn parse_scale(value: f64) -> Option<f64> {
        SUBTITLE_SCALES.iter().copied().find(|s| *s == value)
    }
    pub fn parse_font(value: &str) -> Option<&'static str> {
        SUBTITLE_FONTS.iter().copied().find(|f| *f == value)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crops_are_centered_even_and_respect_pixel_shape() {
        assert_eq!(
            crop_rectangle(1920, 1080, 1.0, (4, 3)),
            Some((1440, 1080, 240, 0))
        );
        assert_eq!(
            crop_rectangle(1920, 1080, 1.0, (235, 100)),
            Some((1920, 818, 0, 130))
        );
        assert_eq!(crop_rectangle(1920, 1080, 1.0, (16, 9)), None);
        // Anamorphic 720x576 shown at 16:9 has pixels 64:45 wide.
        assert_eq!(crop_rectangle(720, 576, 64.0 / 45.0, (16, 9)), None);
        assert_eq!(
            crop_rectangle(720, 576, 64.0 / 45.0, (4, 3)),
            Some((540, 576, 90, 0))
        );
        for (w, h) in [(0, 0), (1, 1080), (3, 3), (4001, 17)] {
            if let Some((cw, ch, x, y)) = crop_rectangle(w, h, f64::NAN, (1, 1)) {
                assert!(cw + x <= w && ch + y <= h && cw > 0 && ch > 0);
            }
        }
    }

    #[test]
    fn picture_values_follow_what_is_seen_on_screen() {
        let video = Decoded {
            width: 1920,
            height: 1080,
            whole: (1920, 1080),
            origin: (0, 0),
            pixel_aspect: 1.0,
            rotation: 0,
        };
        let value = |picture: &Picture, video, name| {
            picture
                .engine(video)
                .into_iter()
                .find(|(key, _)| *key == name)
                .unwrap()
                .1
        };
        let mut picture = Picture {
            aspect: Some((4, 3)),
            turns: 1,
            flip_horizontal: true,
            ..Picture::default()
        };
        assert_eq!(value(&picture, video, "video-aspect-override"), "3:4");
        assert_eq!(value(&picture, video, "video-rotate"), "90");
        assert_eq!(value(&picture, video, "vf"), "lavfi=[vflip]");
        // A phone video that already stands upright: the engine adds its own rotation.
        let phone = Decoded {
            rotation: 270,
            ..video
        };
        assert_eq!(value(&picture, phone, "video-rotate"), "90");
        assert_eq!(value(&picture, phone, "vf"), "lavfi=[hflip]");
        picture.turns = 0;
        assert_eq!(value(&picture, phone, "video-rotate"), "0");
        assert_eq!(value(&picture, phone, "vf"), "lavfi=[vflip]");
        assert_eq!(value(&picture, phone, "video-aspect-override"), "3:4");
        // Rows that the decoder adds share the shape, so that the picture alone has 3:4.
        let padded = Decoded {
            whole: (1920, 1088),
            origin: (0, 2),
            ..video
        };
        picture.turns = 1;
        picture.crop = Some((1, 1));
        assert_eq!(value(&picture, padded, "video-aspect-override"), "0.744485");
        assert_eq!(value(&picture, padded, "video-crop"), "1920x810+0+136");
    }

    #[test]
    fn cycles_visit_every_choice_and_return_to_default() {
        let mut ratio = None;
        for _ in 0..RATIOS.len() {
            ratio = next_ratio(ratio);
            assert!(ratio.is_some());
        }
        assert_eq!(next_ratio(ratio), None);
        let mut zoom = 1.0;
        for _ in 0..ZOOMS.len() {
            zoom = next_zoom(zoom);
        }
        assert_eq!(zoom, 1.0);
        assert_eq!(ratio_label(Some((235, 100))), "2.35:1");
    }

    #[test]
    fn loop_key_sets_start_then_end_then_clears() {
        let a = LoopPoints::default().advance(5.0);
        assert_eq!((a.start, a.end), (Some(5.0), None));
        assert_eq!(
            a.advance(3.0).start,
            Some(3.0),
            "an earlier end moves the start"
        );
        let b = a.advance(9.0);
        assert_eq!((b.start, b.end), (Some(5.0), Some(9.0)));
        assert_eq!(b.advance(7.0), LoopPoints::default());
    }

    #[test]
    fn chapter_steps_stop_at_the_ends() {
        let chapters: Vec<_> = [0.0, 20.0, 40.0]
            .map(|start| Chapter { title: None, start })
            .into();
        assert_eq!(chapter_target(&chapters, 5.0, true), Some(20.0));
        assert_eq!(chapter_target(&chapters, 45.0, true), None);
        assert_eq!(chapter_target(&chapters, 21.0, false), Some(0.0));
        assert_eq!(chapter_target(&chapters, 30.0, false), Some(20.0));
        assert_eq!(chapter_target(&chapters, 1.0, false), None);
        assert_eq!(chapter_target(&[], 1.0, true), None);
        assert_eq!(current_chapter(&chapters, 19.97), Some(1));
    }

    #[test]
    fn audio_delay_is_bounded_and_rounds_to_hundredths() {
        assert_eq!(clamp_audio_delay(0.1 + 0.2), 0.3);
        assert_eq!(clamp_audio_delay(1e9), AUDIO_DELAY_LIMIT);
        assert_eq!(clamp_audio_delay(f64::NAN), 0.0);
        assert_eq!(audio_delay_label(-0.05), "-0.05 s");
        assert_eq!(audio_delay_label(-0.001), "0 s");
    }
}
